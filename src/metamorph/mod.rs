//! Clone a real camera and replay it offline, or put an ONVIF skin on a device
//! that does not speak ONVIF.
//!
//! # Borrow a camera once, keep it forever
//!
//! ```no_run
//! use std::sync::Arc;
//! use oxvif::OnvifClient;
//! use oxvif::metamorph::{FixtureStore, MetamorphTransport, record_standard_surface};
//!
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! // The only step that needs the camera.
//! let clone = record_standard_surface(
//!     "http://192.168.1.100/onvif/device_service",
//!     Some(("admin", "password")),   // None for an open device
//!     "hikvision-ds2cd",
//! ).await?;
//! clone.save("clones/hikvision-ds2cd")?;
//!
//! // Later, anywhere, with no camera on the network:
//! let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
//! let client = OnvifClient::new("http://replay")
//!     .with_transport(Arc::new(MetamorphTransport::new(store)));
//!
//! let info = client.get_device_info().await?;   // the real camera's answer
//! # Ok(()) }
//! ```
//!
//! Recordings scrub supported WS-Security `Password`/`Nonce` fields, the body
//! `tt:Password` of `CreateUsers` / `SetUser`, and literal
//! URL `user:pass@` pairs. Canonical keys also strip decoded URL pairs. Loading
//! legacy keys cleans them in memory, not on disk. Inspect captures and older
//! copies before sharing: targeted redaction is not a general secret detector.
//! Storage retains distinct requests in legacy-key collision buckets. Replay
//! selects a unique scoped XML identity; absent matches fall through to synthetic,
//! while exact raw recordings remain supported. Key-only lookup refuses ambiguity.
//! The JSON shape is unchanged, but older readers can collapse entries on downgrade.
//! Recordings overwritten by older versions cannot be recovered.
//!
//! [`FixtureStore::summary`] gives offline totals and sorted per-Action counts,
//! including Fault-shaped responses, unreadable bodies and collision buckets.
//! It omits raw payloads and does not infer transport failures or conformance;
//! see [`FixtureSummary`] for the counting and privacy contract.
//!
//! # Will oxvif parse this device correctly?
//!
//! ```no_run
//! # use oxvif::metamorph::FixtureStore;
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! let store = FixtureStore::load("clones/hikvision-ds2cd")?;
//!
//! // Value/type level: run oxvif's own parsers over every recorded response.
//! for v in store.verify_parsing().await.failures() {
//!     println!("cannot parse {}: {}", v.action, v.error.as_deref().unwrap_or(""));
//! }
//!
//! // Shape level: how the device's element paths differ from the reference mock.
//! for q in &store.diff_against_synthetic().quirks {
//!     println!("{}: +{:?} -{:?}", q.action, q.only_in_clone, q.only_in_synthetic);
//! }
//! # Ok(()) }
//! ```
//!
//! `failures()` excludes operations the device *declined* with a SOAP Fault —
//! that is correct device behaviour, not an oxvif problem. Use `faulted()` for
//! those; it matters when sweeping with a restricted account.
//!
//! # Make a non-ONVIF device look like ONVIF
//!
//! Only two methods are required — enough for an NVR or Frigate to ingest an
//! RTSP-only camera as ONVIF. Everything else falls through to the synthetic mock.
//!
//! ```no_run
//! use std::sync::Arc;
//! use oxvif::OnvifClient;
//! use oxvif::metamorph::{AdapterTransport, DeviceAdapter, DeviceIdentity};
//!
//! struct RtspCam { rtsp: String }
//!
//! #[async_trait::async_trait]
//! impl DeviceAdapter for RtspCam {
//!     fn identity(&self) -> DeviceIdentity {
//!         DeviceIdentity {
//!             manufacturer: "Acme".into(),
//!             model: "RTSP-Skin".into(),
//!             firmware_version: "1.0".into(),
//!             serial_number: "SN-0001".into(),
//!             hardware_id: "HW-0001".into(),
//!         }
//!     }
//!     fn stream_uri(&self, _profile: &str) -> Option<String> {
//!         Some(self.rtsp.clone())
//!     }
//! }
//!
//! # async fn run() -> Result<(), Box<dyn std::error::Error>> {
//! let adapter = Arc::new(RtspCam { rtsp: "rtsp://192.168.1.77:554/ch1".into() });
//! let client  = OnvifClient::new("http://adapter")
//!     .with_transport(Arc::new(AdapterTransport::new(adapter)));
//!
//! let info = client.get_device_info().await?;   // identity from the adapter
//! # Ok(()) }
//! ```
//!
//! Runnable versions of all three: `examples/metamorph_record.rs`,
//! `metamorph_serve.rs`, `metamorph_adapter.rs`.
//!
//! # How it works
//!
//! Metamorph personas built on the public mock responder
//! [`Chain`](crate::mock::Chain) — each slots a responder ahead of the synthetic
//! terminal, so anything a persona doesn't answer falls through to the mock:
//!
//! - **Persona B — replay / clone (M2)**: [`ReplayResponder`] answers reads from
//!   a recorded [`FixtureStore`]; writes fall through to synthetic `DeviceState`
//!   and invalidate that operation family (coarse copy-on-write, so
//!   `Set → Get` round-trips). Driven by [`MetamorphTransport`].
//!   Built-in clones use committed effects for Media1/Media2 profile creation,
//!   deletion and modeled binding: refusals preserve recordings, while commits
//!   retire profile views and dependent configuration reads/reference counts.
//!   Source configuration writes likewise retire dependent source/profile/options
//!   recordings only after successful synthetic commits.
//!   Encoder writes similarly retire dependent encoder/profile recordings only
//!   after commit; rejected rate values preserve recordings.
//!   Other mutations and standalone responder
//!   construction retain the legacy policy during migration.
//! - **Persona C — adapter / skin (M5)**: [`AdapterResponder`] answers from a
//!   [`DeviceAdapter`] you implement for a non-ONVIF device; unimplemented
//!   operations fall through to synthetic. Driven by [`AdapterTransport`].
//!   Typed hooks require full Action/operation identity and preserve decoded
//!   profile whitespace. Unsupported or unrepresentable typed requests are
//!   offered unchanged to the raw hook before synthetic fallback; see
//!   [`DeviceAdapter::continuous_move`] for the bounded velocity projection.
//!
//! Persona B's two halves:
//!
//! - **Record**: wrap a live transport in [`RecordingTransport`], drive a normal
//!   `OnvifSession` against the camera, then [`FixtureStore::save`] the set. See
//!   `examples/metamorph_record.rs`.
//! - **Replay**: [`FixtureStore::load`] a set into a [`MetamorphTransport`] and
//!   point an `OnvifClient` at it — no camera required.
//!
//! The fixture key is the SOAP action paired with the canonical,
//! ephemera-masked request (`Masking::Key`), so `GetProfile(token=A)` and
//! `(token=B)` never collide while volatile fields (MessageID, nonce,
//! timestamps) don't fragment the key. The action is part of the key because
//! the canonical request alone does not separate services: Media1's
//! `<trt:GetProfiles/>` and Media2's `<tr2:GetProfiles/>` canonicalise to the
//! same string once prefixes and the endpoint URL are removed.
//!
//! ## Serving the clone + finding quirks
//!
//! - **Container**: with the `metamorph-server` feature, serve a clone from a
//!   real bound port via
//!   [`MockServerBuilder::replay`](crate::mock::MockServer::builder) — any HTTP
//!   ONVIF client (oxdm, Frigate, ODM) can then drive the cloned camera.
//! - **Structural quirk diff**: [`FixtureStore::diff_against_synthetic`] compares
//!   the clone against oxvif's synthetic reference mock (its own well-formed
//!   response, not the ONVIF WSDL/XSD), per operation, reporting where the
//!   response *shape* deviates ([`QuirkReport`]). Structural **only** — which
//!   element paths exist, not their values; a different `Manufacturer` string is
//!   expected, not a quirk. [`FixtureStore::diff_details`] renders the same
//!   comparison as aligned XML for a git-style side-by-side view.
//! - **Parse verification**: [`FixtureStore::verify_parsing`] runs oxvif's own
//!   typed parser over each recorded response and reports whether it parses plus
//!   the value extracted ([`ParseReport`]) — the value / type-level half. It
//!   answers "will oxvif choke on this device", catching quirks the structural
//!   diff is blind to (e.g. a non-integer where an int is expected). A response
//!   the device *declined* with a SOAP Fault is classified
//!   [`ParseStatus::Faulted`], kept out of [`ParseReport::failures`] — a
//!   restricted account gets "the device said no", not "oxvif cannot parse this".
//!   The reports share a non-unique `(action, key_canon)` grouping key. For
//!   colliding requests, align complete per-fixture output by insertion ordinal
//!   from the same frozen store; never join filtered rows by that pair alone.
//! - **Progress**: surface, typed verification, structural diff and comparison take an
//!   `Fn(..) + Send + Sync` callback — [`drive_surface_with_progress`],
//!   [`record_surface_with_progress`], [`FixtureStore::verify_parsing_with_progress`]
//!   [`FixtureStore::diff_against_synthetic_with_progress`] and
//!   [`compare_corpora_with_progress`] — so a UI can
//!   drive a determinate progress bar instead of one opaque await. The sweep's
//!   unit is a [`SurfaceOp`] ([`SweepProgress`]); the two fixture passes count
//!   recorded exchanges ([`FixtureProgress`]); comparison counts request groups
//!   ([`ComparisonProgress`]). The plain forms delegate to these
//!   with a no-op callback.
//!
//! Gated on the `metamorph` feature (a superset of `mock`).

//! Frozen corpus regression uses [`FixtureCorpus`] and [`CorpusManifest`] with
//! [`verify_corpus`] to check reviewed typed values per exact request ordinal.
//! [`record_surface_with_evidence`] retains bounded transport failures separately;
//! Faulted/Failed/Unverified remain explicit and cannot satisfy strict regression.
//! This is not independent namespace/schema/device conformance evidence.
//!
//! [`compare_corpora`] is separate selected reference comparison: exact full
//! Action plus proven bounded request identity, explicit duplicate ambiguity,
//! namespace-guarded response projections and caller-recorded field masks.
//! Equal covers only the declared projection; unexamined fields remain listed.
//! Reports never copy request/response bodies or arbitrary Fault text. Review
//! Action/path metadata before sharing. Existing replay keys and raw escape
//! hatches retain their behavior; malformed replay alone cannot prove identity.

mod adapter;
mod compare;
mod event_window;

pub use event_window::{
    EventWindow, EventWindowComparison, EventWindowDifference, EventWindowError,
    compare_event_windows,
};
mod corpus;
mod fixture;
mod parse;
mod projection;
mod quirk;
mod record;
mod regression;
mod replay;
mod surface;

pub use adapter::{
    AdapterResponder, AdapterResult, AdapterTransport, DeviceAdapter, DeviceIdentity, PtzVector,
    soap_body,
};
pub use compare::{
    ComparisonError, ComparisonLimits, ComparisonMask, ComparisonOptions, ComparisonOutcome,
    ComparisonProgress, ComparisonProjection, ComparisonReason, ComparisonReport, ComparisonRow,
    compare_corpora, compare_corpora_with_progress,
};
pub use corpus::{CorpusError, CorpusLimits, FixtureCorpus};
pub use fixture::{Fixture, FixtureActionSummary, FixtureProgress, FixtureStore, FixtureSummary};
pub use parse::{ParseReport, ParseStatus, ParseVerdict};
pub use quirk::{ChangedQuirk, OperationDiff, OperationQuirk, QuirkDiff, QuirkReport};
pub use record::{
    RecordedTransportFailure, RecordingEvidence, RecordingTransport, record_standard_surface,
    record_surface, record_surface_with_evidence, record_surface_with_progress,
};
pub use regression::{
    CorpusIdentity, CorpusManifest, ExpectedExchange, RegressionOutcome, RegressionReport,
    RegressionRow, SweepObservation, verify_corpus,
};
pub use replay::{MetamorphTransport, ReplayResponder};
pub use surface::{
    OpOutcome, SurfaceGroup, SurfaceOp, SurfaceSelection, SweepProgress, SweepReport,
    drive_standard_surface, drive_surface, drive_surface_with_progress,
};
