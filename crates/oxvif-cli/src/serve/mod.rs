//! HTTP/JSON service over registered cameras, or over a simulated fleet.
//!
//! This is an adapter like the command line: it uses the application layer
//! (`Application`, `device_read`, `device_failure`) and never parses command
//! output. Nothing here writes to a camera or to the registry.

mod api;
mod contract;
mod control;
mod device;
mod events;
mod fleet;
mod listener;

use std::{
    hash::{BuildHasher, Hasher, RandomState},
    net::{IpAddr, SocketAddr},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use axum::{
    extract::{MatchedPath, Request, State},
    http::{HeaderMap, HeaderValue, header, uri::Authority},
    middleware::{Next, from_fn_with_state},
    response::Response,
};
use oxvif::media_workflow::MediaSelection;
use serde::Serialize;
use subtle::ConstantTimeEq;
use tokio::{net::TcpListener, sync::oneshot, task::JoinHandle, time::timeout};

pub use api::OPENAPI;
use api::{Call, LIVENESS_PATH, Outcome};
use contract::Failure;
use device::Devices;
use events::Events;
use fleet::MockFleet;
use listener::Listener;

use crate::{AppError, Application, ExecutionOptions, SecretString, credential::read_secret_file};

const MIN_TOKEN_LENGTH: usize = 16;
/// Requests that are still running after this are dropped at shutdown.
const SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);

/// Receives one JSON line per finished request.
pub type LogSink = Arc<dyn Fn(&str) + Send + Sync>;

pub struct ServeOptions {
    /// Loopback address to listen on. Port 0 selects a free port.
    pub listen: SocketAddr,
    pub token: SecretString,
    pub max_per_device: usize,
    pub max_concurrent: usize,
    pub log: Option<LogSink>,
}

/// The cameras a server offers: the registered ones or a simulated fleet.
pub struct Cameras {
    application: Application,
    fleet: Option<MockFleet>,
}

impl Cameras {
    /// Registered cameras. `OXVIF_USERNAME` and `OXVIF_PASSWORD` are not used:
    /// they would go to every camera that has no login of its own.
    pub fn registered(application: Application) -> Self {
        Self {
            application: application.without_environment_credentials(),
            fleet: None,
        }
    }

    /// Start the simulated cameras of a manifest, with a temporary registry.
    /// The user's registry and credential store are not opened.
    pub async fn mock(manifest: &Path) -> Result<Self, AppError> {
        let (fleet, application) = MockFleet::start(manifest).await?;
        Ok(Self {
            application: application.without_environment_credentials(),
            fleet: Some(fleet),
        })
    }
}

/// Read the service token. A short one could be guessed by any local process.
pub fn load_token(path: &Path) -> Result<SecretString, AppError> {
    let token = read_secret_file(path).ok().flatten().ok_or_else(|| {
        AppError::invalid_argument("The token file is missing, unreadable, empty or too large.")
    })?;
    let value = token.expose_secret();
    if value.len() < MIN_TOKEN_LENGTH || !value.bytes().all(|byte| byte.is_ascii_graphic()) {
        return Err(AppError::invalid_argument(format!(
            "The service token needs at least {MIN_TOKEN_LENGTH} visible ASCII characters without spaces."
        )));
    }
    Ok(token)
}

/// State shared by all requests.
struct Service {
    devices: Arc<Devices>,
    events: Events,
    fleet: Option<Arc<MockFleet>>,
    token: SecretString,
    log: Option<LogSink>,
    /// Differs for every start, so that IDs of two runs cannot be confused.
    run: u64,
    calls: AtomicU64,
}

#[derive(Serialize)]
struct LogLine<'a> {
    unix_ms: u64,
    request_id: &'a str,
    method: &'a str,
    /// The route pattern. The path itself can hold a token the caller misplaced.
    endpoint: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    device_id: Option<String>,
    status: u16,
    elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<&'static str>,
}

impl Service {
    fn call(&self) -> Call {
        let number = self.calls.fetch_add(1, Ordering::Relaxed) + 1;
        Call::new(format!("{:016x}-{number}", self.run))
    }

    fn is_authorized(&self, headers: &HeaderMap) -> bool {
        let Some((scheme, token)) = single(headers, header::AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.split_once(' '))
        else {
            return false;
        };
        scheme.eq_ignore_ascii_case("bearer")
            && bool::from(
                token
                    .trim_start()
                    .as_bytes()
                    .ct_eq(self.token.expose_secret().as_bytes()),
            )
    }

    /// A web page can make a browser reach a loopback port under a domain name
    /// of its own, so only names of this machine are accepted.
    fn is_addressed(headers: &HeaderMap) -> bool {
        let Some(authority) = single(headers, header::HOST)
            .and_then(|value| Authority::try_from(value.as_bytes()).ok())
        else {
            return false;
        };
        let host = authority.host().trim_matches(['[', ']']);
        host.eq_ignore_ascii_case("localhost")
            || host.parse::<IpAddr>().is_ok_and(|ip| ip.is_loopback())
    }

    fn log(&self, line: &LogLine<'_>) {
        if let Some(log) = &self.log
            && let Ok(line) = serde_json::to_string(line)
        {
            log(&line);
        }
    }
}

fn single(headers: &HeaderMap, name: header::HeaderName) -> Option<&HeaderValue> {
    let mut values = headers.get_all(name).iter();
    values.next().filter(|_| values.next().is_none())
}

/// Check, run and log every request, including unknown paths.
async fn admit(State(service): State<Arc<Service>>, mut request: Request, next: Next) -> Response {
    let call = service.call();
    let method = request.method().clone();
    let endpoint = request
        .extensions()
        .get::<MatchedPath>()
        .map_or("unknown", MatchedPath::as_str)
        .to_owned();
    let refusal = if !Service::is_addressed(request.headers()) {
        Some(Failure::HostNotAllowed)
    } else if endpoint != LIVENESS_PATH && !service.is_authorized(request.headers()) {
        Some(Failure::Unauthorized)
    } else {
        None
    };
    let mut response = match refusal {
        Some(failure) => call.clone().fail(failure),
        None => {
            request.extensions_mut().insert(call.clone());
            next.run(request).await
        }
    };
    response
        .headers_mut()
        .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    let outcome = response
        .extensions_mut()
        .remove::<Outcome>()
        .unwrap_or_default();
    service.log(&LogLine {
        unix_ms: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| {
                u64::try_from(time.as_millis()).unwrap_or(u64::MAX)
            }),
        request_id: &call.request_id,
        method: method.as_str(),
        endpoint: &endpoint,
        device_id: outcome.device_id,
        status: response.status().as_u16(),
        elapsed_ms: call.elapsed_ms(),
        reason: outcome.reason,
    });
    response
}

/// A running service.
pub struct Server {
    address: SocketAddr,
    stop: oneshot::Sender<()>,
    task: JoinHandle<()>,
    service: Arc<Service>,
}

impl Server {
    pub async fn start(
        cameras: Cameras,
        mut execution: ExecutionOptions,
        options: ServeOptions,
    ) -> Result<Self, AppError> {
        if !options.listen.ip().is_loopback() {
            return Err(AppError::invalid_argument(
                "The service listens on loopback only, for example 127.0.0.1:8787.",
            ));
        }
        execution.media_service.get_or_insert(MediaSelection::Auto);
        let listener = TcpListener::bind(options.listen).await.map_err(|error| {
            AppError::invalid_argument(format!("Cannot listen on {}: {error}", options.listen))
        })?;
        let address = listener
            .local_addr()
            .map_err(|error| AppError::internal(format!("No listening address: {error}")))?;
        let devices = Arc::new(Devices::new(
            Arc::new(cameras.application),
            execution,
            options.max_per_device,
            options.max_concurrent,
        ));
        let run = RandomState::new().build_hasher().finish();
        let service = Arc::new(Service {
            events: Events::new(devices.clone(), run),
            devices,
            fleet: cameras.fleet.map(Arc::new),
            token: options.token,
            log: options.log,
            run,
            calls: AtomicU64::new(0),
        });
        let router = api::router(service.fleet.is_some())
            .layer(from_fn_with_state(service.clone(), admit))
            .with_state(service.clone());
        let (stop, stopped) = oneshot::channel::<()>();
        let task = tokio::spawn(async move {
            // `serve` never returns an error; it retries failed accepts.
            let _ = axum::serve(Listener(listener), router)
                .with_graceful_shutdown(async move {
                    let _ = stopped.await;
                })
                .await;
        });
        Ok(Self {
            address,
            stop,
            task,
            service,
        })
    }

    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// One JSON line for a parent process that waits for the service.
    pub fn ready_line(&self) -> String {
        serde_json::json!({
            "event": "ready",
            "url": self.url(),
            "mode": if self.service.fleet.is_some() { "mock" } else { "gateway" },
            "version": env!("CARGO_PKG_VERSION"),
        })
        .to_string()
    }

    /// Whether simulated cameras, which accept any login, are reachable from
    /// other machines.
    pub fn exposes_mock_cameras(&self) -> bool {
        let fleet = self.service.fleet.as_ref();
        fleet.is_some_and(|fleet| fleet.is_exposed())
    }

    /// Refuse new requests, end the event streams, let running requests finish
    /// within a limit, and stop the simulated cameras.
    pub async fn shutdown(self) -> Result<(), AppError> {
        let _ = self.stop.send(());
        self.service.events.close().await;
        let mut task = self.task;
        if timeout(SHUTDOWN_TIMEOUT, &mut task).await.is_err() {
            task.abort();
            let _ = task.await;
        }
        match &self.service.fleet {
            Some(fleet) => fleet.shutdown().await,
            None => Ok(()),
        }
    }
}
