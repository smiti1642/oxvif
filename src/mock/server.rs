//! Bound-port HTTP mock server (`feature = "mock-server"`).
//!
//! Wraps the same dispatcher/state as [`MockTransport`](crate::mock::MockTransport)
//! in an axum server on a real TCP port — for when a test (or another process,
//! or a non-Rust client) needs an actual HTTP endpoint. The server runs on a
//! background task and shuts down gracefully when the [`MockServer`] is dropped.
//!
//! Beside it runs an RTSP server on a port of its own, which serves the video
//! of every profile at the address `GetStreamUri` gives: a test picture, or
//! the file given to [`MockServerBuilder::video_file`].

use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::{
    Router,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::{get, post},
};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::discovery::{DiscoveredDevice, new_uuid};
use crate::mock::discovery_responder::DiscoveryResponder;
use crate::mock::fault::{Code, Fault, MOCK_REQUEST_POLICY};
use crate::mock::fault_injection::{FaultInjector, PendingFault, subcode_problem};
use crate::mock::policy::{AckOnlyOperation, AckOnlyPolicy};
use crate::mock::request_log::{RecordedRequests, RequestLog};
use crate::mock::responder::{Chain, RequestCtx};
use crate::mock::snapshot;
use crate::mock::state::{ChangeHook, DeviceState, MockState, PendingIoEvent};
use crate::mock::video;

mod web;

const SOAP_CT: &str = "application/soap+xml; charset=utf-8";

/// Shared server context handed to every axum handler.
struct Ctx {
    base: String,
    state: MockState,
    /// The state at startup, for the settings page to return to.
    initial: DeviceState,
    started: std::time::Instant,
    faults: Arc<FaultInjector>,
    enforce_auth: bool,
    ack_only: AckOnlyPolicy,
    requests: Option<RequestLog>,
    /// The name of the file that plays in place of the test picture.
    video_file: Option<String>,
    /// A loaded camera clone to replay reads from (feature `metamorph`); `None`
    /// for a plain synthetic mock.
    #[cfg(feature = "metamorph")]
    replay: Option<ReplayHandle>,
}

impl Ctx {
    /// Take a digital input through `states`. False if the token is unknown.
    fn drive_digital_input(&self, token: &str, states: &[bool]) -> bool {
        self.state.modify_returning_if(
            |device| {
                let Some(input) = device
                    .digital_inputs
                    .iter_mut()
                    .find(|input| input.token == token)
                else {
                    return false;
                };
                for active in states {
                    let state = if *active { "active" } else { "inactive" };
                    input.logical_state = state.into();
                    device.pending_io_events.push(PendingIoEvent {
                        kind: "DigitalInput",
                        token: token.to_owned(),
                        logical_state: state.into(),
                    });
                }
                true
            },
            |found| *found,
        )
    }
}

/// Replay state for a cloned camera served over the bound port: the recorded
/// fixtures plus the shared copy-on-write invalidation set, so a `Set` still
/// retires that operation family's fixtures and `Set → Get` round-trips.
#[cfg(feature = "metamorph")]
struct ReplayHandle {
    store: Arc<crate::metamorph::FixtureStore>,
    invalidated: Arc<std::sync::Mutex<std::collections::HashSet<String>>>,
}

/// The video track of the file a mock camera plays. Reading it can take a
/// while, so it does not run on the task that starts the server.
async fn opened(path: std::path::PathBuf) -> std::io::Result<video::mp4::Movie> {
    let read = tokio::task::spawn_blocking(move || {
        video::mp4::Movie::open(&path).map_err(|error| {
            let message = format!("video file {}: {error}", path.display());
            std::io::Error::new(error.kind(), message)
        })
    });
    read.await.map_err(std::io::Error::other)?
}

/// Builder for [`MockServer`].
#[derive(Default)]
pub struct MockServerBuilder {
    port: u16,
    rtsp_port: u16,
    video_file: Option<std::path::PathBuf>,
    bind_ip: Option<Ipv4Addr>,
    advertise_ip: Option<Ipv4Addr>,
    initial_state: Option<DeviceState>,
    on_change: Option<ChangeHook>,
    enforce_auth: bool,
    ack_only: AckOnlyPolicy,
    record_requests: bool,
    discoverable: Option<Vec<String>>,
    #[cfg(feature = "metamorph")]
    replay: Option<crate::metamorph::FixtureStore>,
}

impl MockServerBuilder {
    /// Bind HTTP to this IPv4 address (default: loopback).
    /// Non-loopback binding explicitly exposes a test server, including mock
    /// control endpoints; this is not a production authentication boundary.
    pub fn bind_ip(mut self, ip: Ipv4Addr) -> Self {
        self.bind_ip = Some(ip);
        self
    }

    /// Concrete local IPv4 address used in advertised HTTP service URLs.
    /// Required for wildcard binding; otherwise must equal the bound address.
    /// This does not configure host networking or enable discovery.
    pub fn advertise_ip(mut self, ip: Ipv4Addr) -> Self {
        self.advertise_ip = Some(ip);
        self
    }

    pub(crate) fn network(&self) -> std::io::Result<(Ipv4Addr, Ipv4Addr)> {
        let bind = self.bind_ip.unwrap_or(Ipv4Addr::LOCALHOST);
        let advertise = self.advertise_ip.unwrap_or(bind);
        if advertise.is_unspecified()
            || advertise.is_multicast()
            || advertise.is_broadcast()
            || bind.is_multicast()
            || bind.is_broadcast()
            || (!bind.is_unspecified() && bind != advertise)
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "mock HTTP requires a unicast bind and matching concrete advertise IP (explicit advertise IP for wildcard bind)",
            ));
        }
        if !if_addrs::get_if_addrs()?
            .iter()
            .any(|nic| nic.ip() == std::net::IpAddr::V4(advertise))
        {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "mock advertise IP is not assigned to this host",
            ));
        }
        Ok((bind, advertise))
    }

    pub(crate) fn has_discovery(&self) -> bool {
        self.discoverable.is_some()
    }

    /// TCP port to bind. `0` (the default) picks an ephemeral free port.
    pub fn port(mut self, port: u16) -> Self {
        self.port = port;
        self
    }

    /// TCP port of the RTSP server, which serves the video `GetStreamUri`
    /// points at. `0` (the default) picks an ephemeral free port. It binds the
    /// same address as HTTP and is advertised the same way. A player that
    /// asks for the video over UDP gets it from two more ports, which the
    /// system picks for each stream.
    pub fn rtsp_port(mut self, port: u16) -> Self {
        self.rtsp_port = port;
        self
    }

    /// Play the video track of an MP4 or MOV file in place of the test
    /// picture, on every profile that has a stream. The track must be H.264
    /// or H.265 and is sent as it is stored: nothing is decoded or encoded, so
    /// size, rate and encoding are those of the file whatever the video
    /// encoder configurations say. Each viewer gets the file from its start,
    /// and again from its start when it ends.
    ///
    /// The file is read when the server starts and whenever a picture is
    /// sent. [`start`](Self::start) fails if it cannot be played.
    pub fn video_file(mut self, path: impl Into<std::path::PathBuf>) -> Self {
        self.video_file = Some(path.into());
        self
    }

    /// Seed the device with a caller-supplied state (e.g. loaded from disk).
    pub fn initial_state(mut self, state: DeviceState) -> Self {
        self.initial_state = Some(state);
        self
    }

    /// Persistence hook fired after every mutation — the seam for the caller to
    /// write state to disk. The server itself never touches the filesystem.
    /// Hooks receive the mutation snapshot without a state lock held; see
    /// [`ChangeHook`] for reentrancy and concurrent-ordering constraints.
    pub fn on_change(mut self, hook: ChangeHook) -> Self {
        self.on_change = Some(hook);
        self
    }

    /// Enforce WS-Security `PasswordDigest` (default `false`). With it off, a
    /// credential-less client works out of the box. With it on, the RTSP
    /// server asks for a login too: Digest, with the name and password of any
    /// user of the camera, on every request but `OPTIONS`.
    /// Credentials must be unique direct fields in the qualified SOAP Header
    /// UsernameToken, with explicit PasswordDigest Type and a nonempty base64
    /// nonce. Timestamp freshness and nonce replay protection use a 300-second
    /// past / 60-second future window and at most 4096 nonces of 256 decoded bytes.
    /// User-level permissions are not enforced; this is a test harness.
    pub fn enforce_auth(mut self, yes: bool) -> Self {
        self.enforce_auth = yes;
        self
    }

    /// Permit an acknowledgment-only response for one classified unmodeled operation.
    /// Repeated calls accumulate selections; all default off. No state, change hook
    /// or modeled effect is produced. See [`AckOnlyOperation`] for limitations.
    pub fn with_acknowledgment_only(mut self, operation: AckOnlyOperation) -> Self {
        self.ack_only.enable(operation);
        self
    }

    /// Keep the SOAP requests that arrive, for tests that check what a client sent
    /// (default `false`). Read them with [`MockServer::requests`]. The latest 1000
    /// are kept, up to 8 MiB. Requests that the HTTP adapter refuses are not
    /// recorded; requests that fail authentication or get an injected fault are.
    pub fn record_requests(mut self, yes: bool) -> Self {
        self.record_requests = yes;
        self
    }

    /// Answer WS-Discovery `Probe`s with the given ONVIF `scopes`
    /// (e.g. `onvif://www.onvif.org/name/MockCam`). Off by default.
    /// HTTP and XAddr default to loopback; explicit [`Self::bind_ip`] and
    /// [`Self::advertise_ip`] control reachability from another host.
    ///
    /// Best-effort: this binds the shared UDP port `3702` and joins the ONVIF
    /// multicast group — if the bind fails (port already in use, sandboxed CI)
    /// the HTTP server still starts, just undiscoverable. This implementation
    /// does not share its listener across multiple discoverable mock servers.
    pub fn discoverable(mut self, scopes: Vec<String>) -> Self {
        self.discoverable = Some(scopes);
        self
    }

    /// Serve a recorded camera clone (the "container"): reads replay the
    /// recorded responses — quirks and all — from `store`, while writes and
    /// unrecorded operations fall to synthetic `DeviceState` with coarse
    /// copy-on-write, so `Set → Get` still round-trips. Any HTTP ONVIF client
    /// (oxdm, Frigate, ODM) can then drive the clone at [`device_url`].
    /// Profile creation/deletion, Media1 video binding and Media2 generic binding
    /// instead retire profile reads only after a successful synthetic commit;
    /// refusals preserve recordings. Idempotent binding commits also retire reads.
    /// Other write/dependency families retain the legacy policy during migration.
    ///
    /// Requires the `metamorph` feature (this method exists under
    /// `metamorph-server` = `metamorph` + `mock-server`).
    ///
    /// [`device_url`]: MockServer::device_url
    #[cfg(feature = "metamorph")]
    pub fn replay(mut self, store: crate::metamorph::FixtureStore) -> Self {
        self.replay = Some(store);
        self
    }

    /// Bind the HTTP port and the RTSP port, and spawn both servers on
    /// background tasks.
    ///
    /// # Errors
    /// Returns an I/O error for invalid/nonlocal network settings, when
    /// either port cannot be bound, or when the file given to
    /// [`video_file`](Self::video_file) cannot be played. The message of the
    /// last names the file and says why.
    pub async fn start(self) -> std::io::Result<MockServer> {
        let (bind, advertise) = self.network()?;
        let movie = match self.video_file.clone() {
            Some(path) => Some(Arc::new(opened(path).await?)),
            None => None,
        };
        let listener = TcpListener::bind(SocketAddr::from((bind, self.port))).await?;
        let local = listener.local_addr()?;
        let base = format!("http://{}", SocketAddr::from((advertise, local.port())));
        let rtsp_listener = TcpListener::bind(SocketAddr::from((bind, self.rtsp_port))).await?;
        let rtsp_port = rtsp_listener.local_addr()?.port();

        let initial = self.initial_state.unwrap_or_default();
        let mut state = MockState::with_state(initial.clone());
        state.stream_base = format!("rtsp://{}", SocketAddr::from((advertise, rtsp_port)));
        if let Some(hook) = self.on_change {
            state.set_on_change(hook);
        }

        let ctx = Arc::new(Ctx {
            base: base.clone(),
            state,
            initial,
            started: std::time::Instant::now(),
            faults: Arc::new(FaultInjector::new()),
            enforce_auth: self.enforce_auth,
            ack_only: self.ack_only,
            requests: self.record_requests.then(RequestLog::default),
            video_file: self
                .video_file
                .as_deref()
                .and_then(std::path::Path::file_name)
                .map(|name| name.to_string_lossy().into_owned()),
            #[cfg(feature = "metamorph")]
            replay: self.replay.map(|store| ReplayHandle {
                store: Arc::new(store),
                invalidated: Arc::new(std::sync::Mutex::new(std::collections::HashSet::new())),
            }),
        });

        let app = Router::new()
            .route("/mock/snapshot.jpg", get(handle_snapshot))
            .route(
                "/mock/digital-input/{token}/pulse",
                post(handle_digital_input_pulse),
            )
            .route(
                "/mock/digital-input/{token}/set",
                post(handle_digital_input_set),
            )
            .route("/admin/inject_fault", post(handle_inject_fault))
            .route("/admin/clear_faults", post(handle_clear_faults))
            .merge(web::routes())
            // Covers the hooks above, not ONVIF below.
            .layer(axum::middleware::from_fn(web::refuse_cross_site))
            .route("/{*path}", post(handle_soap))
            .with_state(ctx.clone());

        let (tx, rx) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            let _ = axum::serve(listener, app)
                .with_graceful_shutdown(async move {
                    let _ = rx.await;
                })
                .await;
        });

        let streams = ctx.clone();
        let logins = self.enforce_auth.then(|| {
            let users = ctx.clone();
            let password = move |name: &str| {
                let state = users.state.read();
                let user = state.users.iter().find(|user| user.username == name);
                user.map(|user| user.password.clone())
            };
            Arc::new(password) as video::rtsp::Logins
        });
        let rtsp = video::rtsp::Server::spawn(
            rtsp_listener,
            Arc::new(move |token: &str| {
                video::source(&streams.state.read(), token, movie.as_ref())
            }),
            logins,
        );

        let device_url = format!("{base}/onvif/device");

        // Opt-in WS-Discovery. Best-effort: a failed :3702 bind must not sink
        // the HTTP server, so log and carry on undiscoverable.
        let discovery = match self.discoverable {
            Some(scopes) => {
                let dev = DiscoveredDevice {
                    endpoint: format!("urn:uuid:{}", new_uuid()),
                    types: vec![
                        "dn:NetworkVideoTransmitter".to_string(),
                        "tds:Device".to_string(),
                    ],
                    scopes,
                    xaddrs: vec![device_url.clone()],
                };
                match DiscoveryResponder::spawn("0.0.0.0:3702", true, dev).await {
                    Ok(r) => Some(r),
                    Err(e) => {
                        tracing::warn!("mock discovery responder failed to bind :3702: {e}");
                        None
                    }
                }
            }
            None => None,
        };

        Ok(MockServer {
            device_url,
            base,
            port: local.port(),
            rtsp_port,
            ctx,
            shutdown: Some(tx),
            task: Some(task),
            rtsp: Some(rtsp),
            _discovery: discovery,
        })
    }
}

/// A bound-port mock ONVIF server. Shuts down on drop.
///
/// Requires one `application/soap+xml` Content-Type (at most 8192 bytes), with
/// optional UTF-8 charset and optional absolute action URI. Header syntax errors
/// return 400; unsupported media, charset or content coding returns 415, before
/// fault injection or auth. Missing action has no Body/WS-Addressing fallback.
/// Recognized SOAP Sender faults use HTTP 400; other standard SOAP fault codes
/// use 500. Nonstandard legacy codes and malformed raw fixtures retain 200.
/// Status inspection also falls back to 200 above 2 MiB, depth 64 or 16,384
/// elements; these bounds do not truncate or rewrite the response body.
/// Response bodies are preserved, including their SOAP Content-Type.
///
/// SOAP request bodies must be valid UTF-8. Invalid bytes receive HTTP 400 with
/// `s:Sender` / `mock:RequestPolicy` before fault injection, authentication,
/// replay or mutation. Bytes are never repaired with replacement characters.
/// The framework buffers bodies before these adapter checks; bodies above its
/// 2 MiB limit receive 413 even when representation headers are unsupported.
/// This is a mock transport policy, not full HTTP/charset conformance.
///
/// ```no_run
/// # async fn run() -> Result<(), Box<dyn std::error::Error>> {
/// let server = oxvif::mock::MockServer::start().await?;
/// let client = oxvif::OnvifClient::new(server.device_url());
/// let info = client.get_device_info().await?;
/// assert_eq!(info.manufacturer, "oxvif-mock");
/// # Ok(()) }
/// ```
pub struct MockServer {
    device_url: String,
    base: String,
    port: u16,
    rtsp_port: u16,
    ctx: Arc<Ctx>,
    shutdown: Option<oneshot::Sender<()>>,
    task: Option<tokio::task::JoinHandle<()>>,
    /// The RTSP server. It stops when this is dropped.
    rtsp: Option<video::rtsp::Server>,
    /// Kept alive so the WS-Discovery responder (if any) shuts down with the
    /// server. `None` unless [`MockServerBuilder::discoverable`] was set.
    _discovery: Option<DiscoveryResponder>,
}

impl MockServer {
    /// Stop accepting connections and wait for owned serving work to finish.
    /// Dropping a server requests shutdown without waiting; this method is for
    /// deterministic fleet cleanup and port reuse. Stalled shutdown is aborted
    /// after five seconds and reported as an error.
    pub async fn shutdown(mut self) -> std::io::Result<()> {
        if let Some(discovery) = self._discovery.take() {
            discovery.shutdown().await;
        }
        if let Some(rtsp) = self.rtsp.take() {
            rtsp.shutdown().await;
        }
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
        if let Some(mut task) = self.task.take() {
            match tokio::time::timeout(std::time::Duration::from_secs(5), &mut task).await {
                Ok(result) => result.map_err(std::io::Error::other)?,
                Err(_) => {
                    task.abort();
                    let _ = task.await;
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::TimedOut,
                        "mock HTTP shutdown timed out",
                    ));
                }
            }
        }
        Ok(())
    }

    /// Start a server on an ephemeral port with defaults (no auth, no persistence).
    pub async fn start() -> std::io::Result<Self> {
        MockServerBuilder::default().start().await
    }

    /// Configure a server before starting it.
    pub fn builder() -> MockServerBuilder {
        MockServerBuilder::default()
    }

    /// Device service URL — pass to [`OnvifClient::new`](crate::OnvifClient::new).
    pub fn device_url(&self) -> &str {
        &self.device_url
    }

    /// Base URL (`http://<advertised-ip>:<port>`; loopback by default).
    pub fn base_url(&self) -> &str {
        &self.base
    }

    /// The bound port.
    pub fn port(&self) -> u16 {
        self.port
    }

    /// The bound port of the RTSP server. `GetStreamUri` gives the address of
    /// each profile's video on it.
    pub fn rtsp_port(&self) -> u16 {
        self.rtsp_port
    }

    /// Access the shared device state (seed / assert).
    pub fn device(&self) -> &MockState {
        &self.ctx.state
    }

    /// Arm a single-shot SOAP Fault for the next matching action.
    pub fn inject_fault(
        &self,
        action_suffix: impl Into<String>,
        code: impl Into<String>,
        reason: impl Into<String>,
    ) {
        self.ctx.faults.inject(PendingFault {
            action_suffix: action_suffix.into(),
            code: code.into(),
            subcode: None,
            reason: reason.into(),
        });
    }

    /// Drop every queued fault.
    pub fn clear_faults(&self) {
        self.ctx.faults.clear_all();
    }

    /// The recorded requests, oldest first. Empty unless the server was built
    /// with `MockServer::builder().record_requests(true)`.
    pub fn requests(&self) -> RecordedRequests {
        self.ctx
            .requests
            .as_ref()
            .map(RequestLog::snapshot)
            .unwrap_or_default()
    }

    /// Forget the recorded requests.
    pub fn clear_requests(&self) {
        if let Some(requests) = &self.ctx.requests {
            requests.clear();
        }
    }

    /// Set a digital input and queue one `Device/Trigger/DigitalInput` event.
    /// Returns `false` if the device has no input with this token.
    pub fn set_digital_input(&self, token: &str, active: bool) -> bool {
        self.ctx.drive_digital_input(token, &[active])
    }

    /// Set a digital input to active and back to inactive, with an event for each.
    /// Returns `false` if the device has no input with this token.
    pub fn pulse_digital_input(&self, token: &str) -> bool {
        self.ctx.drive_digital_input(token, &[true, false])
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

async fn handle_soap(
    State(ctx): State<Arc<Ctx>>,
    uri: axum::http::Uri,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> impl IntoResponse {
    let action = match super::http_binding::action(&headers) {
        Ok(action) => action,
        Err(status) => {
            let message = if status == StatusCode::UNSUPPORTED_MEDIA_TYPE {
                "Unsupported mock SOAP HTTP representation.\n"
            } else {
                "Invalid mock SOAP HTTP headers.\n"
            };
            return (
                status,
                [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
                message.to_owned(),
            );
        }
    };
    let body_str = match std::str::from_utf8(&body) {
        Ok(body) => body,
        Err(_) => {
            return (
                StatusCode::BAD_REQUEST,
                [(header::CONTENT_TYPE, SOAP_CT)],
                Fault::new(
                    Code::Sender,
                    &[MOCK_REQUEST_POLICY],
                    "Mock HTTP request body must be valid UTF-8.",
                )
                .to_xml(),
            );
        }
    };

    if let Some(requests) = &ctx.requests {
        requests.record(&action, uri.path(), body_str);
    }

    // Default pipeline: armed fault → auth gate → synthetic dispatch. With a
    // replay clone loaded, the replay responder is spliced in just ahead of the
    // synthetic terminal, so recorded reads win and writes still land in state.
    #[cfg(feature = "metamorph")]
    let chain = match &ctx.replay {
        Some(rp) => {
            let replay =
                crate::metamorph::ReplayResponder::new(rp.store.clone(), rp.invalidated.clone())
                    .with_commit_tracking();
            let observer = replay.effect_observer();
            Chain::mock_with_observer(
                ctx.faults.clone(),
                ctx.enforce_auth,
                vec![Box::new(replay)],
                Some(observer),
                ctx.ack_only.clone(),
            )
        }
        None => Chain::default_mock(ctx.faults.clone(), ctx.enforce_auth, ctx.ack_only.clone()),
    };
    #[cfg(not(feature = "metamorph"))]
    let chain = Chain::default_mock(ctx.faults.clone(), ctx.enforce_auth, ctx.ack_only.clone());
    let rctx = RequestCtx {
        action: &action,
        base: &ctx.base,
        body: body_str,
        state: &ctx.state,
    };
    let endpoint = format!("{}{}", ctx.base, uri);
    let xml = chain.respond_at(&rctx, Some(&endpoint)).await;
    (
        super::http_binding::response_status(&xml),
        [(header::CONTENT_TYPE, SOAP_CT)],
        xml,
    )
}

async fn handle_snapshot(State(ctx): State<Arc<Ctx>>) -> impl IntoResponse {
    let bmp = snapshot::generate_test_bmp(&ctx.state);
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "image/bmp"),
            (header::CACHE_CONTROL, "no-cache, no-store"),
        ],
        bmp,
    )
}

/// `POST /admin/inject_fault?action=<suffix>&code=<faultcode>&reason=<text>` —
/// test-only helper for non-Rust harnesses (Rust callers use
/// [`MockServer::inject_fault`]). No auth: the server binds to 127.0.0.1.
/// With `&subcode=ter:<Name>` and the code `env:Sender` or `env:Receiver`, the
/// Fault has the ONVIF error under the SOAP code, as a camera sends it.
async fn handle_inject_fault(
    State(ctx): State<Arc<Ctx>>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let action_suffix = params.get("action").cloned().unwrap_or_default();
    if action_suffix.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            "missing required 'action' query parameter\n".to_string(),
        );
    }
    let code = params
        .get("code")
        .cloned()
        .unwrap_or_else(|| "s:Receiver".to_string());
    let subcode = params.get("subcode").cloned();
    if let Some(problem) = subcode
        .as_deref()
        .and_then(|subcode| subcode_problem(&code, subcode))
    {
        return (StatusCode::BAD_REQUEST, format!("{problem}\n"));
    }
    let reason = params
        .get("reason")
        .cloned()
        .unwrap_or_else(|| "Injected fault".to_string());
    ctx.faults.inject(PendingFault {
        action_suffix,
        code,
        subcode,
        reason,
    });
    (StatusCode::OK, "fault injected\n".to_string())
}

/// `POST /admin/clear_faults` — drop every queued fault.
async fn handle_clear_faults(State(ctx): State<Arc<Ctx>>) -> impl IntoResponse {
    ctx.faults.clear_all();
    (StatusCode::OK, "faults cleared\n".to_string())
}

/// `POST /mock/digital-input/:token/pulse` — flip the input to `active`
/// (queueing a Trigger/DigitalInput event), then immediately flip it back
/// to `inactive` (queueing the trailing event). The two events surface
/// on the next two `PullMessages` calls. 404 on unknown token.
///
/// Synchronous (no sleep) so tests can poll deterministically.
async fn handle_digital_input_pulse(
    State(ctx): State<Arc<Ctx>>,
    Path(token): Path<String>,
) -> impl IntoResponse {
    if !ctx.drive_digital_input(&token, &[true, false]) {
        return (
            StatusCode::NOT_FOUND,
            format!("unknown digital input: {token}\n"),
        );
    }
    (StatusCode::OK, "pulsed\n".to_string())
}

/// `POST /mock/digital-input/:token/set?state=active|inactive` — set
/// the logical state explicitly (no auto-revert) and queue a single
/// Trigger/DigitalInput event. 400 on missing/invalid state, 404 on
/// unknown token.
async fn handle_digital_input_set(
    State(ctx): State<Arc<Ctx>>,
    Path(token): Path<String>,
    Query(params): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let state_param = params.get("state").cloned().unwrap_or_default();
    if state_param != "active" && state_param != "inactive" {
        return (
            StatusCode::BAD_REQUEST,
            "expected ?state=active or ?state=inactive\n".to_string(),
        );
    }
    if !ctx.drive_digital_input(&token, &[state_param == "active"]) {
        return (
            StatusCode::NOT_FOUND,
            format!("unknown digital input: {token}\n"),
        );
    }
    (StatusCode::OK, format!("set {state_param}\n"))
}

#[cfg(test)]
mod tests {
    use crate::OnvifClient;
    use crate::mock::MockServer;

    #[tokio::test]
    async fn bound_server_roundtrips_via_real_http() {
        let server = MockServer::start().await.unwrap();
        let client = OnvifClient::new(server.device_url());
        let info = client.get_device_info().await.unwrap();
        assert_eq!(info.manufacturer, "oxvif-mock");
    }

    #[tokio::test]
    async fn bound_server_set_then_get_roundtrips() {
        let server = MockServer::start().await.unwrap();
        let client = OnvifClient::new(server.device_url());
        client.set_hostname("bound-cam").await.unwrap();
        let h = client.get_hostname().await.unwrap();
        assert_eq!(h.name.as_deref(), Some("bound-cam"));
        // Server-side state reflects it too.
        assert_eq!(server.device().read().hostname, "bound-cam");
    }

    #[tokio::test]
    async fn bound_server_start_firmware_upgrade_returns_upload_uri() {
        let server = MockServer::builder()
            .with_acknowledgment_only(crate::mock::AckOnlyOperation::DeviceFirmwareUpgrade)
            .start()
            .await
            .unwrap();
        let client = OnvifClient::new(server.device_url());
        let start = client.start_firmware_upgrade().await.unwrap();
        assert_eq!(
            start.upload_uri,
            format!("{}/upload/firmware", server.base_url())
        );
        assert_eq!(start.upload_delay, "PT0S");
        assert_eq!(start.expected_down_time, "PT30S");
    }

    #[tokio::test]
    async fn bound_server_start_system_restore_returns_upload_uri() {
        let server = MockServer::builder()
            .with_acknowledgment_only(crate::mock::AckOnlyOperation::DeviceSystemRestore)
            .start()
            .await
            .unwrap();
        let client = OnvifClient::new(server.device_url());
        let start = client.start_system_restore().await.unwrap();
        assert_eq!(
            start.upload_uri,
            format!("{}/upload/restore", server.base_url())
        );
        assert_eq!(start.expected_down_time, "PT30S");
    }

    #[tokio::test]
    async fn bound_server_system_uris_includes_backup() {
        let server = MockServer::start().await.unwrap();
        let client = OnvifClient::new(server.device_url());
        let uris = client.get_system_uris().await.unwrap();
        assert!(uris.system_backup_uri.is_some());
    }

    /// The bound-port replay "container": record a camera, serve the clone from
    /// a real HTTP `MockServer`, and drive it with a client over the network —
    /// reads replay the recorded device and `Set → Get` still round-trips via
    /// synthetic copy-on-write.
    #[cfg(feature = "metamorph")]
    #[tokio::test]
    async fn bound_replay_server_serves_clone_and_cow_roundtrips() {
        use crate::metamorph::{FixtureStore, RecordingTransport};
        use std::sync::{Arc, Mutex};

        // 1. "Real camera": a synthetic mock with a distinctive hostname.
        let real = crate::mock::MockTransport::new();
        real.device()
            .modify(|s| s.hostname = "real-camera-host".to_string());

        // 2. Record its standard reads into a FixtureStore.
        let store = Arc::new(Mutex::new(FixtureStore::new("mock-real")));
        let rec = RecordingTransport::new(Arc::new(real), store.clone());
        let rc = OnvifClient::new("http://real").with_transport(Arc::new(rec));
        rc.get_device_info().await.unwrap();
        rc.get_hostname().await.unwrap();
        let recorded = store.lock().unwrap().clone();

        // 3. Serve the clone from a bound MockServer, drive it over real HTTP.
        let server = MockServer::builder()
            .replay(recorded)
            .start()
            .await
            .unwrap();
        let client = OnvifClient::new(server.device_url());

        // Reads replay the recorded camera verbatim.
        let host = client.get_hostname().await.unwrap();
        assert_eq!(
            host.name.as_deref(),
            Some("real-camera-host"),
            "bound replay must serve the recorded hostname, not the synthetic default"
        );

        // Copy-on-write: after a Set, the family falls to live synthetic state.
        client.set_hostname("changed-host").await.unwrap();
        let host2 = client.get_hostname().await.unwrap();
        assert_eq!(
            host2.name.as_deref(),
            Some("changed-host"),
            "Set then Get must reflect the new value via synthetic COW"
        );
    }

    #[tokio::test]
    async fn requests_are_recorded_on_demand_with_the_login_masked() {
        let silent = MockServer::start().await.unwrap();
        let client = |server: &MockServer| {
            OnvifClient::new(server.device_url()).with_credentials("operator-41", "secret-42")
        };
        client(&silent).get_hostname().await.unwrap();
        assert_eq!(silent.requests(), Default::default());

        let server = MockServer::builder()
            .record_requests(true)
            .enforce_auth(true)
            .start()
            .await
            .unwrap();
        client(&server).get_hostname().await.unwrap_err();
        client(&server)
            .set_hostname("recorded-43")
            .await
            .unwrap_err();
        let recorded = server.requests();
        assert_eq!((recorded.requests.len(), recorded.dropped), (2, 0));
        let last = &recorded.requests[1];
        assert_eq!(
            last.action,
            "http://www.onvif.org/ver10/device/wsdl/SetHostname"
        );
        assert_eq!(last.path, "/onvif/device");
        assert!(last.body.contains("recorded-43") && last.body.contains("operator-41"));
        assert_eq!(last.body.matches("[masked]").count(), 2);
        server.clear_requests();
        assert_eq!(server.requests(), Default::default());
    }

    #[tokio::test]
    async fn a_replaced_state_ends_subscriptions_and_forgets_their_events() {
        let server = MockServer::start().await.unwrap();
        let client = OnvifClient::new(server.device_url());
        let events = format!("{}/onvif/events", server.base_url());
        let subscribe = || client.create_pull_point_subscription(&events, None, Some("PT60S"));
        let old = subscribe().await.unwrap().reference_url;
        assert!(server.set_digital_input("DigitalInput_2", true));
        assert!(!server.set_digital_input("DigitalInput_3", true));
        assert_eq!(server.device().read().pending_io_events.len(), 1);

        let state = crate::mock::DeviceState {
            hostname: "replaced-44".into(),
            ..Default::default()
        };
        server.device().replace(state);
        let hostname = client.get_hostname().await.unwrap().name;
        assert_eq!(hostname.as_deref(), Some("replaced-44"));
        assert_eq!(
            server.device().read().digital_inputs[1].logical_state,
            "inactive"
        );
        let new = subscribe().await.unwrap().reference_url;
        assert_ne!(new, old);
        client.pull_messages(&old, "PT0S", 1).await.unwrap_err();
        assert!(server.pulse_digital_input("DigitalInput_2"));
        let values: Vec<_> = client
            .pull_messages(&new, "PT0S", 8)
            .await
            .unwrap()
            .into_iter()
            .map(|event| event.data["LogicalState"].clone())
            .collect();
        assert_eq!(values, ["true", "false"]);
    }
}
