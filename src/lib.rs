//! # oxvif
//!
//! An async Rust client library for the [ONVIF] IP camera protocol.
//!
//! ONVIF (Open Network Video Interface Forum) is the industry standard for
//! interoperability between IP-based security cameras. This library provides
//! a complete async client covering device management, media streaming,
//! PTZ control, imaging, on-screen display, events, recording, search, and
//! replay — all over SOAP/HTTP(S) with WS-Security and HTTP Digest
//! authentication.
//!
//! ## Quick navigation
//!
//! [`transport::HttpTransportOptions`] configures a ten-second default HTTP
//! deadline and 4 MiB SOAP body cap. Credentials and private CA setup preserve
//! those settings; oversized bodies return a typed resource refusal.
//! Production SOAP parsing additionally requires complete XML within 4 MiB,
//! depth 64 and 65,536 elements, including custom transport responses. Direct
//! [`soap::XmlNode::parse`] retains its legacy permissive behavior.
//! [`OnvifSessionBuilder::build_with_report`] and
//! `health::HealthCheck::run_with_session_report` provide separate safe
//! initialization metadata. Client trace logs metadata; explicit captures retain
//! wire evidence and require review before sharing.
//!
//! Since 0.17, [`VideoRateControl2::frame_rate_limit`] uses `f32`
//! to preserve fractional rates. Malformed present rate control returns an error;
//! negative/nonfinite rates fail before writing. Ordinary integer JSON remains
//! readable. Media1's public rate type is unchanged. See the
//! [migration guide](https://github.com/smiti1642/oxvif/blob/ddec9ecfc69d503c54c487c28feb64fdad32dca5/docs/media2-frame-rate.md).
//! Mock encoder writes validate complete scoped candidates atomically, share
//! limits with options, adapt bitrate and refuse unsupported streaming effects.
//! H265 remains Media2-only; synthetic capacity uses source configuration tokens.
//! Metadata now retains structured multicast and required session timeout. Migrate
//! old Rust/JSON fields explicitly; see the
//! [audio/metadata guide](https://github.com/smiti1642/oxvif/blob/ddec9ecfc69d503c54c487c28feb64fdad32dca5/docs/audio-metadata.md).
//! Audio options retain all repeated Items; mock audio/metadata writes validate
//! complete settings and readonly status without claiming actual RTP streaming.
//! Push events can include local TCP origin through [`notification_listener_with_peer`]
//! and [`ReceivedNotification`], without changing legacy event payloads or ONVIF XML.
//! Both push listeners bound active connections and request time, and reject
//! ambiguous HTTP framing; see [`notification_listener`] for the limits.
//! Media synchronization is available through [`OnvifClient::media_set_synchronization_point`]
//! and [`OnvifClient::set_synchronization_point_media2`] (and session wrappers).
//! Mock support is default-refused, opt-in acknowledgment only, not media generation.
//!
//! | Section | Purpose |
//! | --- | --- |
//! | [Profile coverage](#onvif-profile-coverage) | Supported ONVIF profiles and known gaps. |
//! | [Supported services](#supported-services) | Device, media, PTZ, imaging, events, and recording scope. |
//! | [Per-service capabilities](#per-service-capabilities) | Capability types and consistency checks. |
//! | [Optional features](#optional-features) | Serde, Mock, health, and Metamorph feature flags. |
//! | [Architecture](#architecture) | Relationship between sessions, clients, transport, and services. |
//! | [Quick start](#quick-start) | Minimal session, direct-client and synchronous-code examples. |
//! | [Testing without a camera](#testing-without-a-real-camera) | In-process mock and custom transport examples. |
//! | [Metamorph](#metamorph) | Clone/replay and adapter workflows. |
//! | [Health checks](#health--conformance-checks) | Diagnostic and parser-conformance surfaces. |
//!
//! ## ONVIF Profile coverage
//!
//! | Profile | Description | Coverage | Notes |
//! |---------|-------------|----------|-------|
//! | **Profile S** | Video streaming | ~95% | All core operations implemented |
//! | **Profile T** | Advanced streaming (H.265, focus, OSD, audio) | ~95% | HTTP Digest Auth, Media2 audio/metadata/analytics config, PTZ compat + preset tours, per-service capabilities; Analytics rule reads implemented but rule writes not yet, and DeviceIO only for `get_digital_inputs` |
//! | **Profile G** | Recording & playback | ~85% | Read/search/replay + full recording/job write management; live-source job binding not yet implemented |
//!
//! ## Supported services
//!
//! - **Device** — capabilities, scopes, device info, hostname, NTP, reboot,
//!   user management, network interfaces/protocols/DNS/gateway, relay outputs,
//!   storage configurations, system log/URIs, factory default, discovery mode,
//!   firmware upgrade / system restore (upload-URI flow),
//!   auxiliary commands (wiper/IR lamp)
//! - **DeviceIO** — digital inputs, and nothing else yet. A separate endpoint
//!   from device management: pass `capabilities().device_io.url` to
//!   `get_digital_inputs`, or let `OnvifSession` resolve it. The relay-output
//!   operations stay under **Device** above, because `deviceio.wsdl` types
//!   those messages with the device service's own elements
//! - **Media1 / Media2** — profiles, RTSP/snapshot URIs, video + audio config, OSD,
//!   metadata config, audio decoder/output config, video source modes,
//!   unified AddConfiguration/RemoveConfiguration
//! - **Analytics** — service capabilities, configured and supported rules and
//!   analytics modules (reads only), through the `analytics` module
//! - **PTZ** — absolute/relative/continuous move, presets, home position, status,
//!   configurations, nodes, compatible configurations, preset tours,
//!   per-profile auxiliary commands
//! - **Imaging** — brightness/contrast/exposure settings, focus move/stop/status
//! - **Events** — pull-point subscriptions, event polling, renew, unsubscribe,
//!   continuous `event_stream`, synchronization point
//! - **Recording** — list stored recordings; create/delete recordings, tracks, and recording jobs;
//!   export recorded data to device storage (`recording_exports`)
//! - **Search** — find recordings by scope, collect results, end search; recording
//!   summary, information, media attributes and event search (`recording_timeline`)
//! - **Replay** — get RTSP playback URI for a stored recording
//! - **WS-Discovery** — UDP multicast probe to find cameras on the local network,
//!   and unicast probes to addresses you list
//!
//! Ten of those services also answer their own `GetServiceCapabilities` — see
//! [Per-service capabilities](#per-service-capabilities). DeviceIO is not one
//! of them: only `GetDigitalInputs` is implemented there. WS-Discovery is a UDP
//! protocol, not a SOAP service, and has none.
//!
//! ## Per-service capabilities
//!
//! [`OnvifClient::get_capabilities`] answers *which services exist and at what
//! URL*. Each service separately answers *what it can do*, and all ten are
//! implemented: [`DeviceServiceCapabilities`], [`MediaServiceCapabilities`],
//! [`Media2ServiceCapabilities`], [`PtzServiceCapabilities`],
//! [`ImagingServiceCapabilities`], [`EventsServiceCapabilities`],
//! [`RecordingServiceCapabilities`], [`SearchServiceCapabilities`],
//! [`ReplayServiceCapabilities`] and [`analytics::AnalyticsSupport`]. The last
//! comes from [`analytics::AnalyticsService::capabilities`], not an
//! `OnvifClient` method.
//!
//! ```no_run
//! # use oxvif::{OnvifClient, OnvifError};
//! # async fn run() -> Result<(), OnvifError> {
//! let client = OnvifClient::new("http://192.168.1.1/onvif/device_service");
//! let caps = client.device_get_service_capabilities().await?;
//!
//! assert_eq!(caps.security.tls1_2, Some(true));
//! // What `ptz_send_auxiliary_command` will accept on this camera:
//! let commands = caps.misc.map(|m| m.auxiliary_commands).unwrap_or_default();
//! # Ok(()) }
//! ```
//!
//! **Every flag on these types is `Option<bool>`, not `bool`.** `None` means
//! the device did not mention the attribute; `Some(false)` means it said no.
//! Those are different answers, and collapsing them would defeat the reason for
//! asking. [`Capabilities`], from the device-level `GetCapabilities`, uses bare
//! `bool` and cannot make that distinction — which is why the two families are
//! separate types rather than one shared set.
//!
//! List-valued attributes are the deliberate exception: `Vec<_>`, empty when
//! absent, because for a list "absent" and "present but empty" both mean *no
//! items*.
//!
//! ## Optional features
//!
//! - **`health`** — `health::HealthCheck`, a fast read-only conformance check
//!   that returns a `health::HealthReport` (per-check Pass/Warn/Fail/Skip plus
//!   a Profile S/T/G assessment). Pure library code over [`OnvifSession`].
//!   Reports serialise to JSON (`to_json` / `to_json_pretty`) and a
//!   later report can diff against an earlier one via
//!   `HealthReport::diff` — see
//!   `examples/healthcheck.rs --baseline <file.json>`.
//! - **`mock`** / **`mock-server`** — a built-in mock ONVIF device for
//!   unit-testing client code without a camera (see the `mock` module).
//!   `mock-server` serves it over HTTP, with a settings page for a browser and
//!   video over RTSP.
//!   The `mock` feature also exposes `fixtures::CapturingTransport` /
//!   `fixtures::FixtureTransport` for recording real-camera exchanges
//!   into `tests/fixtures/<vendor>-<model>/` and replaying them in tests
//!   without the device (see `examples/record_fixtures.rs`). Captures are
//!   redacted as they are written — the WS-Security `Password` / `Nonce`, the
//!   plaintext account password in a `CreateUsers` / `SetUser` body, and
//!   literal `user:pass@` in returned URLs. Other secrets/PII can remain;
//!   review captures before sharing and keep raw device captures outside checkout.
//! - **`metamorph`** / **`metamorph-server`** — clone a real camera into a
//!   replayable fixture set, ask whether oxvif can parse a given device, and
//!   diff a device's response shapes against oxvif's own reference mock. See
//!   [Metamorph](#metamorph) below and the `metamorph` module.
//! - **`serde`** — `Serialize` / `Deserialize` on every public response type in
//!   [`types`], plus the WS-Discovery result types, so a result can go straight
//!   to a REST layer or on disk without a hand-cloned parallel struct. Pulls no
//!   new dependency and costs nothing unless enabled.
//! - **`stream-probe`** — the `stream_probe` module: bounded RTSP/RTP
//!   diagnostics for a stream URI a camera returned. It reads the SDP and the
//!   advertised video codec, and can wait for one interleaved video RTP packet.
//!   No decoder is involved. The `health` feature enables it.
//! - **`recording-replay`** — `recording::replay`: start ONVIF Replay at an
//!   absolute UTC position with `OnvifSession::start_recording_replay` and seek
//!   within the same RTSP/TCP session. One H.264 video track. Enables
//!   `stream-probe`.
//! - **`talkback`** — `stream_probe::talkback`: a half-duplex RTSP backchannel
//!   that sends one PCMU audio track. Enables `stream-probe`.
//! - **`recording-download`** — `recording::download`: bounded transfer of an
//!   explicitly supplied recording-export URL to a local file, without
//!   replacing an existing destination.
//!
//! ## Architecture
//!
//! ```text
//! ┌──────────────────────────────────────────────────────┐
//! │                  OnvifSession                        │
//! │     caches service URLs — delegates every call       │
//! ├──────────────────────────────────────────────────────┤
//! │                   OnvifClient                        │
//! │     stateless — you supply service URLs per call     │
//! ├──────────────────────────────────────────────────────┤
//! │    soap::SoapEnvelope  │  soap::WsSecurityToken      │  ← SOAP layer
//! ├──────────────────────────────────────────────────────┤
//! │                  Transport trait                     │  ← HTTP abstraction
//! │          (HttpTransport / mock in tests)             │
//! └──────────────────────────────────────────────────────┘
//! ```
//!
//! ## Quick start
//!
//! Two ways to use oxvif — pick whichever suits your workflow.
//! Pass literal argument strings, not pre-escaped XML. Shared serialization uses
//! character references for CR/LF/tab data to preserve their values across XML
//! normalization; individual fields still have their own validity constraints.
//!
//! ### `OnvifSession` — URL caching handled for you
//!
//! [`OnvifSession`] calls `GetCapabilities` once at construction and caches all
//! service URLs. No URL parameters needed for individual methods.
//! `media_catalogue` reads profiles from Media2 when the device advertises it and
//! falls back to Media1 otherwise; its error converts into [`OnvifError`] with `?`.
//!
//! ```no_run
//! use oxvif::media_workflow::{MediaSelection, StreamRequest};
//! use oxvif::{OnvifError, OnvifSession};
//!
//! async fn run() -> Result<(), OnvifError> {
//!     let session = OnvifSession::builder(
//!         "http://192.168.1.100/onvif/device_service",
//!     )
//!     .with_credentials("admin", "password")
//!     .with_clock_sync()
//!     .build()
//!     .await?;
//!
//!     let catalogue = session.media_catalogue(MediaSelection::Auto).await?;
//!     // A multi-sensor camera lists every lens's profiles: the first profile
//!     // is one stream, not the whole device.
//!     let Some(profile) = catalogue.profiles.first() else {
//!         return Ok(()); // the device reports no media profile
//!     };
//!     let uri = session
//!         .media_stream_uri(&profile.handle(), StreamRequest::Rtsp)
//!         .await?;
//!     println!("RTSP: {}", uri.uri());
//!     Ok(())
//! }
//! ```
//!
//! ### `OnvifClient` — direct control, you manage service URLs
//!
//! [`OnvifClient`] is stateless and gives direct control over every call.
//! You fetch and forward service URLs yourself for full routing control.
//!
//! ```no_run
//! use oxvif::{OnvifClient, OnvifError};
//!
//! async fn run() -> Result<(), OnvifError> {
//!     let client = OnvifClient::new("http://192.168.1.100/onvif/device_service")
//!         .with_credentials("admin", "password");
//!
//!     let dt = client.get_system_date_and_time().await?;
//!     let client = client.with_utc_offset(dt.utc_offset_secs());
//!
//!     let caps = client.get_capabilities().await?;
//!     let media_url = caps.media.url.as_deref().unwrap();
//!
//!     let profiles = client.get_profiles(media_url).await?;
//!     let uri = client.get_stream_uri(media_url, &profiles[0].token).await?;
//!     println!("RTSP stream: {}", uri.uri);
//!     Ok(())
//! }
//! ```
//!
//! ### Calling from synchronous code
//!
//! oxvif has no blocking API. Build one Tokio runtime, keep it as long as the
//! session, and run each call with `block_on`. A multi-thread runtime keeps
//! background work, such as a managed event subscription's renewal, running
//! between calls.
//!
//! ```no_run
//! use oxvif::OnvifSession;
//!
//! fn main() -> Result<(), Box<dyn std::error::Error>> {
//!     // One runtime for the life of the session; every call runs on it.
//!     let runtime = tokio::runtime::Builder::new_multi_thread()
//!         .enable_all()
//!         .build()?;
//!     let session = runtime.block_on(
//!         OnvifSession::builder("http://192.168.1.100/onvif/device_service")
//!             .with_credentials("admin", "password")
//!             .build(),
//!     )?;
//!     let info = runtime.block_on(session.get_device_info())?;
//!     println!("{} {}", info.manufacturer, info.model);
//!     Ok(())
//! }
//! ```
//!
//! ## Testing without a real camera
//!
//! Enable the **`mock`** feature for a built-in, stateful mock ONVIF device and
//! drive an [`OnvifClient`] against it — no network, no real camera. The
//! **`mock-server`** feature additionally provides a bound-port `mock::MockServer`
//! for cross-process / non-Rust clients. See the `mock` module for details.
//! Opened in a browser, the address of a `MockServer` shows a settings page
//! like that of a camera, to look at the simulated device and change it by hand.
//! HTTP defaults to loopback. The command `oxvif serve --mock` of the `oxvif-cli`
//! crate adds TOML configuration for multiple devices, explicit LAN access and
//! optional shared, unscoped discovery.
//! A `MockServer` also has video: `GetStreamUri` gives each profile an RTSP
//! address on the mock, and a player that opens it gets H.264 with a test
//! picture that follows the encoder settings of the profile. With
//! `MockServerBuilder::video_file` it gets the video track of an MP4 or MOV
//! file instead, H.264 or H.265, sent as it is stored. RTP goes over the RTSP
//! connection or over UDP, as the player asks, and a mock that enforces
//! authentication asks for a Digest login over RTSP too.
//! Synthetic requests share bounded XML and operation-identity checks; full
//! field fidelity remains separate from that validation. HTTP checks SOAP
//! Content-Type/UTF-8 representation before dispatch and maps recognized SOAP
//! Sender/other standard fault codes to 400/500; broader binding remains partial.
//! Empty synthetic profile identities are refused with `mock:RequestPolicy`;
//! omit the Create token for allocation and explicitly repair empty snapshot
//! tokens. The mock does not silently rename persisted entries.
//! Profile creation enforces the advertised capacity. Media2 profile assembly
//! applies initial bindings, rename and All selection atomically, updating touched
//! reference counts; full physical configuration compatibility remains unmodeled.
//! Source configuration validates complete scoped settings atomically, preserves
//! read-only counts and clamps positive crops to the selected sensor. Source
//! options remain sensor-based after cropping; nonzero origins/unmodeled settings
//! refuse explicitly. Public client/session signatures are unchanged.
//! OSD, PTZ node/configuration and recording-job state reads use direct qualified
//! selectors and reject duplicates/nested scalars. Stored strings are escaped;
//! unknown-token legacy faults and broader service fidelity remain unchanged.
//! Media1 OSD writes validate modeled fields and source bindings, enforce
//! per-source quotas atomically, and notify persistence/replay only on commit.
//! Unsupported background color and temporary text refuse explicitly; image
//! URIs are stored without fetching or decoding. Client OSD round trips preserve
//! custom coordinates, color attributes and the advertised quota attributes.
//!
//! Opt-in mock authentication uses scoped Header/UsernameToken fields and explicit
//! PasswordDigest Type, bounded freshness and nonce replay protection. User
//! permissions remain unmodeled. Pull points have independent bounded lifecycle state.
//! Classified reset, auxiliary, reboot/maintenance, push-subscription and search-ending
//! stubs now refuse by default, including Events synchronization.
//! Select individual `mock::AckOnlyOperation` values with `with_acknowledgment_only`
//! only for receipt-only workflows; no corresponding device effects are modeled.
//!
//! ```ignore
//! // Cargo.toml:  oxvif = { version = "0.20", features = ["mock"] }
//! use std::sync::Arc;
//! use oxvif::{OnvifClient, mock::MockTransport};
//!
//! let client = OnvifClient::new("http://mock")
//!     .with_transport(Arc::new(MockTransport::new()));
//! // exercise client commands — Set persists, Get reflects it.
//! ```
//!
//! For full control you can instead implement [`transport::Transport`] yourself
//! to inject any fixture:
//!
//! ```no_run
//! use oxvif::transport::{Transport, TransportError};
//! use async_trait::async_trait;
//! use std::sync::Arc;
//!
//! struct FixtureTransport { xml: String }
//!
//! #[async_trait]
//! impl Transport for FixtureTransport {
//!     async fn soap_post(&self, _url: &str, _action: &str, _body: String)
//!         -> Result<String, TransportError>
//!     {
//!         Ok(self.xml.clone())
//!     }
//! }
//!
//! # async fn example() {
//! let client = oxvif::OnvifClient::new("http://ignored")
//!     .with_transport(Arc::new(FixtureTransport { xml: "<s:Envelope/>".into() }));
//! # }
//! ```
//!
//! ## Metamorph
//!
//! The **`metamorph`** feature turns that mock into a shape-shifter, for the
//! work you cannot do against a synthetic device: answering *what does this
//! particular camera actually send, and can oxvif read it?*
//!
//! - **Clone and replay** — `metamorph::record_surface` drives a chosen set of
//!   read operations against a real camera once and returns a
//!   `metamorph::FixtureStore`: the recorded exchanges, keyed by
//!   `(SOAP action, canonical request)` so two services that canonicalise
//!   identically stay distinct. Save it, replay it in-process, or serve it from
//!   a real bound port with **`metamorph-server`** — the camera can then be
//!   unplugged. Supported WS-Security fields and literal URL credential pairs are
//!   redacted as it records; canonical keys also strip decoded URL pairs. Loading
//!   legacy keys cleans them in memory, not on disk. Inspect captures and older
//!   copies before sharing; this is not a general secret detector.
//!   Distinct requests sharing a legacy canonical key are retained separately.
//!   Replay uses request-aware selection; key-only fixture lookup refuses an
//!   ambiguous bucket. Older readers can collapse these records on downgrade.
//! - **Inspect the clone** — `metamorph::FixtureStore::summary` counts stored
//!   exchanges by exact Action, Fault-shaped/unreadable responses and collision
//!   buckets without network access. It is an inventory, not a conformance verdict.
//! - **Pick what to clone** — `metamorph::SurfaceSelection` selects whole
//!   service zones (`SurfaceGroup`) or individual operations (`SurfaceOp`).
//!   Prerequisites are expanded for you, so selecting `GetStreamUri` still
//!   yields a replayable clone. Every sweep returns a `metamorph::SweepReport`
//!   saying per operation whether it was recorded, failed, or skipped — and
//!   *why* it was skipped, which separates "this device has no such path" from
//!   "the command broke".
//! - **Will oxvif parse this device?** — `FixtureStore::verify_parsing` runs
//!   oxvif's own typed parser over each recorded response and returns a
//!   `metamorph::ParseReport`. This catches value and type quirks that a
//!   structural diff cannot see. A device that answers with a SOAP `Fault` is
//!   reported as declined rather than unparseable — it is behaving correctly.
//! - **What is unusual about it?** — `FixtureStore::diff_against_synthetic`
//!   compares each recorded response against oxvif's reference mock and returns
//!   a `metamorph::QuirkReport`. `QuirkReport::diff` compares that against an
//!   earlier saved report, so you can answer "did this firmware update change
//!   the device?" without reading two reports side by side.
//! - **Put an ONVIF skin on something else** — implement
//!   `metamorph::DeviceAdapter` to answer ONVIF operations from a non-ONVIF
//!   source.
//!   Typed adapter hooks now check full Action/operation identity and preserve
//!   decoded profile tokens. Requests the typed API cannot represent fall back
//!   to the original raw hook; this is not full request or device-effect validation.
//!
//! Long recording, parse-verification, structural-diff and comparison passes report
//! determinate progress, so a UI can show a real bar rather than freezing for
//! the length of a 52-operation sweep.
//!
//! Frozen parser regression uses `FixtureCorpus`, `CorpusManifest` and
//! `verify_corpus`: bounded ordinal-preserving inputs, exact parameter identities
//! and reviewed typed-field expectations. `record_surface_with_evidence` keeps
//! transport failures separate from stored SOAP Faults. Raw captures remain
//! private evidence; these local checks do not establish device conformance.
//! `compare_corpora` adds a separate bounded offline reference comparison for
//! 16 exact Actions. It pairs proven requests, retains ambiguity and compares
//! declared namespace-checked projections with explicit masks/unexamined fields.
//! Equal is selected-value evidence, not complete response or device conformance.
//!
//! ## Managed events, media reads and PTZ
//!
//! [events] exposes qualified endpoint references and notifications with an
//! owned pull-point lifecycle. Await async close to attempt Unsubscribe and
//! join the worker. [media_workflow] selects a Media1 or Media2 endpoint and
//! carries the service identity with each profile token. [ptz_motion] provides
//! optional axis groups, reported coordinate-space validation and explicit Stop.
//! Select SOAP authentication with [client::AuthenticationMode] and request
//! deadlines with [transport::SoapRequestOptions].
//!
//! ## Bounded recording search
//!
//! [`OnvifClient::recording_search`] and [`OnvifSession::recording_search`]
//! construct a single-use [`RecordingSearch`] without network I/O. Its options
//! bound elapsed time, pages, retained items and accounted bytes. `run` succeeds
//! only on Completed, retains partial results in [`RecordingSearchFailure`], and
//! reports the separate bounded EndSearch outcome in [`RecordingSearchCleanup`].
//! Use the cancellation handle for cooperative cancellation. After externally
//! dropping `run`, explicitly call `cancel_and_close` on the retained owner;
//! Drop only signals local cancellation and never spawns a cleanup task. A lost
//! Find reply leaves no known token and relies on the device's remote lease.
//! The legacy Vec helper preserves original RPC errors and returns the named
//! [`OnvifError::RecordingSearchIncomplete`] for non-completed searches.
//!
//! ## Health & conformance checks
//!
//! Enable the **`health`** feature for `health::HealthCheck` — a fast,
//! read-only conformance check that reports Pass/Warn/Fail/Skip per ONVIF
//! service plus a Profile S/T/G verdict. It includes a **parse-coverage**
//! dimension that flags when a parser silently drops list data (a wrong element
//! name returning an empty result with no error). To validate the parsers
//! against real hardware, the `conformance` example dumps each device's raw
//! responses next to the parsed summary so silent-parse gaps stand out.
//!
//! Since 0.15 it also asks every advertised service its own
//! `GetServiceCapabilities`, and cross-checks the twenty-four facts a device
//! states **twice** — once in the device-level `GetCapabilities`, again in a
//! service's. Only `GetCapabilities` saying yes where the service says no is
//! reported: the device-level type uses bare `bool` and cannot tell "said no"
//! from "did not say", so the other direction is counted rather than warned
//! about. See `LIBRARY_GUIDE.md` for the detailed table.
//!
//! Snapshot liveness probes and the CLI share the bounded `health::snapshot`
//! downloader: same-host HTTP(S), no redirects/proxy/HTTPS downgrade, 16 MiB
//! maximum and a total deadline. Digest failure never falls back to Basic.
//! HTTP/1.1 title-case headers improve firmware interoperability without changing
//! standard Digest values. Signature recognition is not full image decoding.
//!
//! [ONVIF]: https://www.onvif.org

pub mod analytics;
pub mod audio_configuration;
pub mod client;
pub mod configuration_write;
pub mod discovery;
pub mod error;
pub mod events;
#[cfg(feature = "mock")]
pub mod fixtures;
#[cfg(feature = "health")]
pub mod health;
pub mod media_workflow;
#[cfg(feature = "metamorph")]
pub mod metamorph;
#[cfg(feature = "mock")]
pub mod mock;
pub mod overlays;
pub mod ptz_motion;
pub mod recording;
#[cfg(any(feature = "mock", feature = "health"))]
pub(crate) mod redact;
#[cfg(feature = "stream-probe")]
mod rtsp;
mod scoped_rpc;
pub mod session;
pub mod soap;
#[cfg(feature = "stream-probe")]
pub mod stream_probe;
pub mod transport;
// `types` is the module API users read most — every response struct they get
// back lands here — so its public surface is held to full documentation. A
// warning, not a deny: it should block a lazy field, not a build.
#[warn(missing_docs)]
pub mod types;

/// Helpers shared by the `#[path]`-attached unit-test modules.
#[cfg(test)]
mod tests;

// Compile the public migration guide's code blocks, in both languages, so an
// API change that breaks an "after upgrade" example fails `cargo test --doc`.
#[cfg(doctest)]
#[doc = include_str!("../docs/migration.md")]
pub struct MigrationGuideDoctests;

#[cfg(doctest)]
#[doc = include_str!("../docs/migration_zh.md")]
pub struct MigrationGuideZhDoctests;

// Compile the Rust blocks of the README, the library guide and the other public
// guides the same way. Most of them are fragments, so `tests/doc_examples.rs`
// wraps each one into `tests/doc_examples.md` and fails when that file is out of
// date; regenerate it with
// `OXVIF_BLESS_DOC_EXAMPLES=1 cargo test --all-features --test doc_examples`.
#[cfg(all(
    doctest,
    feature = "metamorph-server",
    feature = "health",
    feature = "serde"
))]
#[doc = include_str!("../tests/doc_examples.md")]
pub struct DocExampleDoctests;

pub use client::{OnvifClient, notification_listener, notification_listener_with_peer};
pub use discovery::{
    DiscoveredDevice, DiscoveryEvent, DiscoveryInterface, UnicastProbeMatch, UnicastProbeOptions,
    UnicastProbeReport, discovery_interfaces, probe_result, probe_result_on, probe_unicast,
    probe_unicast_result, probe_unicast_targets,
};
pub use error::OnvifError;
#[cfg(feature = "mock")]
pub use fixtures::{CapturingTransport, FixtureTransport};
#[cfg(feature = "health")]
pub use health::{CapturedExchange, HealthCheck, HealthReport};
#[cfg(feature = "metamorph")]
pub use metamorph::{
    AdapterResponder, AdapterResult, AdapterTransport, DeviceAdapter, DeviceIdentity, Fixture,
    FixtureActionSummary, FixtureStore, FixtureSummary, MetamorphTransport, PtzVector,
    RecordingTransport, ReplayResponder,
};
pub use recording::{
    RecordingSearch, RecordingSearchCancellation, RecordingSearchCleanup, RecordingSearchFailure,
    RecordingSearchOptions, RecordingSearchReport, RecordingSearchStopReason,
};
pub use session::{OnvifSession, OnvifSessionBuilder, SessionBuildFailure, SessionBuildReport};
pub use types::{
    AnalyticsCapabilities, AudioDecoderConfiguration, AudioEncoderConfiguration,
    AudioEncoderConfigurationOptions, AudioEncoderOptions, AudioEncoding, AudioOutputConfiguration,
    AudioSource, AudioSourceConfiguration, BoundsRange, Capabilities, DeviceCapabilities,
    DeviceInfo, DeviceIoCapabilities, DeviceMiscCapabilities, DeviceNetworkCapabilities,
    DeviceSecurityCapabilities, DeviceServiceCapabilities, DeviceSystemCapabilities, DigitalInput,
    DnsInformation, EncoderInstanceInfo, EventProperties, EventsCapabilities,
    EventsServiceCapabilities, FindRecordingResults, FirmwareUpgradeStart, FloatRange, FocusMove,
    H264Configuration, H264Options, H265Configuration, H265Options, Hostname, ImagingCapabilities,
    ImagingMoveOptions, ImagingOptions, ImagingServiceCapabilities, ImagingSettings, ImagingStatus,
    IntRange, IoCapabilities, IpStackConfig, JpegOptions, ManualAddress, Media2Capabilities,
    Media2ProfileCapabilities, Media2ServiceCapabilities, Media2StreamingCapabilities,
    MediaCapabilities, MediaProfile, MediaProfile2, MediaProfileCapabilities,
    MediaServiceCapabilities, MediaStreamingCapabilities, MetadataConfiguration,
    MetadataConfigurationOptions, MulticastConfiguration, NetworkCapabilities, NetworkGateway,
    NetworkInterface, NetworkInterfaceConfig, NetworkProtocol, NotificationMessage, NtpInfo,
    OnvifService, OsdColor, OsdConfiguration, OsdOptions, OsdPosition, OsdTextString,
    PtzCapabilities, PtzConfiguration, PtzConfigurationOptions, PtzNode, PtzPreset, PtzPresetTour,
    PtzPresetTourDirection, PtzPresetTourOperation, PtzPresetTourOptions,
    PtzPresetTourPresetDetail, PtzPresetTourPresetDetailOptions, PtzPresetTourSpot,
    PtzPresetTourSpotOptions, PtzPresetTourStartingCondition,
    PtzPresetTourStartingConditionOptions, PtzPresetTourState, PtzPresetTourStatus,
    PtzServiceCapabilities, PtzSpaceRange, PtzSpeed, PtzStatus, PullPointSubscription,
    PushSubscription, ReceivedNotification, RecordingCapabilities, RecordingConfiguration,
    RecordingInformation, RecordingItem, RecordingJob, RecordingJobConfiguration,
    RecordingJobState, RecordingServiceCapabilities, RecordingSourceInformation, RecordingTrack,
    RelayOutput, ReplayCapabilities, ReplayServiceCapabilities, Resolution, SearchCapabilities,
    SearchServiceCapabilities, SecurityCapabilities, SetDateTimeRequest, SnapshotUri, SourceBounds,
    StorageConfiguration, StreamUri, StreamingCapabilities, SystemCapabilities, SystemDateTime,
    SystemLog, SystemRestoreStart, SystemUris, User, UtcDateTime, VideoEncoderConfiguration,
    VideoEncoderConfiguration2, VideoEncoderConfigurationOptions,
    VideoEncoderConfigurationOptions2, VideoEncoderInstances, VideoEncoderOptions2, VideoEncoding,
    VideoRateControl, VideoRateControl2, VideoSource, VideoSourceConfiguration,
    VideoSourceConfigurationOptions, VideoSourceMode,
};
