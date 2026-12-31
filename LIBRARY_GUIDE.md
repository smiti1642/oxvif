# oxvif library and feature guide

**English** | [繁體中文](LIBRARY_GUIDE_zh.md)

This is the detailed guide to the oxvif Rust library, its ONVIF service
surface, health checks, mock device, and Metamorph tooling. For installation
and the shortest path to a working client, start with the
[project README](README.md).

## Quick navigation

| Section | What you will find |
| --- | --- |
| [Architecture](#architecture-at-a-glance) | How discovery, sessions, clients, and service families fit together. |
| [Quick start](#quick-start) | Minimal `OnvifSession`, direct-client, and mock examples. |
| [Installation](#installation) | Library dependency and feature guidance. |
| [Calling from synchronous code](#calling-from-synchronous-code) | One runtime and `block_on`; why there is no blocking API. |
| [Command-line interface](#command-line-interface) | CLI overview and links to the complete CLI manuals. |
| [Serde support](#serde-support-serde-feature) | JSON serialization for response and discovery types. |
| [`OnvifSession`](#onvifsession) / [`OnvifClient`](#onvifclient) | Session caching, builders, constructors, and accessors. |
| [WS-Discovery](#ws-discovery) | Multicast and unicast discovery and interface-aware APIs. |
| [Device and media](#device-service-methods) | Device, Media1, Media2, and audio operations. |
| [PTZ, imaging, and OSD](#ptz-methods) | Camera movement and image/overlay configuration APIs. |
| [Events and recording](#events-service-methods) | Pull events, monitoring that recovers after interruptions, recording, search, and replay. |
| [Health checks](#health-check-health-feature) | Diagnostic behavior, options, and report interpretation. |
| [Error handling](#error-handling) | Typed failures and handling patterns. |
| [HTTP response limits](#http-response-limits) | Deadlines, bounded bodies, and custom transports. |
| [Logging and privacy](#logging-and-privacy) | What oxvif logs, what 0.9.4–0.17.1 logged, and how to look at the wire. |
| [Testing without a camera](#testing-without-a-real-camera) | Mock transport, mock server, and fault injection. |
| [Metamorph](#metamorph-metamorph--metamorph-server-features) | Clone, replay, compare, and adapt device behavior. |
| [Examples](#running-the-built-in-examples) | Commands for the repository's runnable examples. |
| [Implemented operations](#implemented-onvif-operations) | Link to the per-service coverage tables. |

---

## Architecture at a glance

oxvif is an async [ONVIF](https://www.onvif.org/) client for IP cameras
(Profiles S/T/G), covering discovery, device, media, PTZ, imaging, events, and
recording workflows.

```
UDP multicast ──► discovery::probe() ──► Vec<DiscoveredDevice>
                                                  │
                                                  ▼ XAddr
                      OnvifSession ─── caches service URLs, delegates every call
                           │
SOAP/HTTP ──────►  OnvifClient ──► Device    (capabilities, hostname, NTP, reboot)
                               ──► Media1    (profiles, RTSP/snapshot URIs, video + audio configs)
                               ──► Media2    (H.265, metadata, audio, video source modes)
                               ──► PTZ       (move, stop, presets, home, status, configurations, nodes)
                               ──► Imaging   (brightness, contrast, exposure, IR cut, focus move/stop)
                               ──► OSD       (create, read, update, delete on-screen display elements)
                               ──► Events    (subscribe, pull, renew, unsubscribe, continuous stream)
                               ──► Recording (list, create/delete recordings and recording jobs)
                               ──► Search    (find recordings by time/scope)
                               ──► Replay    (RTSP URI for playback)
```

- Async-first (`tokio` + `reqwest`)
- WS-Security `UsernameToken` with `PasswordDigest` (ONVIF Profile S §5.12)
- HTTP Digest Authentication (RFC 7616, ONVIF Profile T §7.1)
- WS-Discovery via UDP multicast (`239.255.255.250:3702`), or unicast to addresses you list
- Mockable transport, plus a built-in mock ONVIF device (`mock` / `mock-server` features) — unit-test client code without a real camera
- Metamorph (`metamorph` / `metamorph-server` features) — clone a real camera and replay it verbatim offline, serve the clone from a bound port, diff its response shapes, or skin a non-ONVIF device as ONVIF
- No unsafe code; pure Rust XML parsing via `quick-xml`
- Optional, scriptable device health check with parse-coverage detection (`health` feature), plus a `conformance` example that validates the parsers against real cameras
- Hundreds of unit + doc tests, including the in-process mock device, the health checks, and scrubbed real-camera regression captures

---

## Quick start

Two ways to use oxvif — pick whichever suits your workflow.

### `OnvifSession` — URL caching handled for you

`media_catalogue(MediaSelection::Auto)` reads profiles from Media2 when the
device advertises it and falls back to Media1 otherwise. Its error converts into
`OnvifError` with `?`; match it first when you need the per-service `attempts`.

```rust
use oxvif::media_workflow::{MediaSelection, StreamRequest};
use oxvif::{OnvifSession, OnvifError};

#[tokio::main]
async fn main() -> Result<(), OnvifError> {
    let session = OnvifSession::builder("http://192.168.1.100/onvif/device_service")
        .with_credentials("admin", "password")
        .with_clock_sync()   // syncs WS-Security timestamp with device clock
        .build()
        .await?;

    let catalogue = session.media_catalogue(MediaSelection::Auto).await?;
    // A multi-sensor camera lists every lens's profiles: the first profile
    // is one stream, not the whole device.
    let Some(profile) = catalogue.profiles.first() else {
        return Ok(()); // the device reports no media profile
    };
    let uri = session
        .media_stream_uri(&profile.handle(), StreamRequest::Rtsp)
        .await?;
    println!("RTSP: {}", uri.uri());
    Ok(())
}
```

### `OnvifClient` — direct control, you manage service URLs

```rust
use oxvif::{OnvifClient, OnvifError};

#[tokio::main]
async fn main() -> Result<(), OnvifError> {
    let client = OnvifClient::new("http://192.168.1.100/onvif/device_service")
        .with_credentials("admin", "password");

    let caps = client.get_capabilities().await?;
    let media_url = caps.media.url.unwrap();

    let profiles = client.get_profiles(&media_url).await?;
    let uri = client.get_stream_uri(&media_url, &profiles[0].token).await?;
    println!("RTSP: {}", uri.uri);
    Ok(())
}
```

`OnvifSession` calls `GetCapabilities` once on `build()` and caches all service URLs — no URL arguments needed for individual methods. `OnvifClient` is stateless; you forward the URL yourself for full routing control.

### Testing — drive a mock device, no camera needed

Enable the `mock` feature and point a client at a built-in, stateful mock ONVIF
device — no network, no hardware. Ideal for unit tests.

```toml
[dev-dependencies]
oxvif = { version = "0.19", features = ["mock"] }
```

```rust
use std::sync::Arc;
use oxvif::{OnvifClient, mock::MockTransport};

#[tokio::test]
async fn talks_to_a_mock_camera() {
    let client = OnvifClient::new("http://mock")
        .with_transport(Arc::new(MockTransport::new()));

    client.set_hostname("lab-cam").await.unwrap();
    let h = client.get_hostname().await.unwrap();   // Set → Get round-trips
    assert_eq!(h.name.as_deref(), Some("lab-cam"));
}
```

Need a real bound port instead? The `mock-server` feature adds `MockServer::start()`.
See [Testing without a real camera](#testing-without-a-real-camera) for details.

---

## Installation

```toml
[dependencies]
oxvif = "0.19"
tokio = { version = "1", features = ["rt-multi-thread", "macros"] }
```

---

## Calling from synchronous code

oxvif is async only. From synchronous code, build one Tokio runtime and run
each call with `block_on`:

```rust
use oxvif::OnvifSession;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // One runtime for the life of the session; every call runs on it.
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let session = runtime.block_on(
        OnvifSession::builder("http://192.168.1.100/onvif/device_service")
            .with_credentials("admin", "password")
            .build(),
    )?;
    let info = runtime.block_on(session.get_device_info())?;
    println!("{} {}", info.manufacturer, info.model);
    Ok(())
}
```

- Keep the runtime as long as the session, and run every call of that session
  on it. The session's HTTP connections belong to the runtime they were opened
  on; using them from another runtime, or after it is dropped, can fail or
  stall.
- Use a multi-thread runtime when anything must keep running between calls.
  On a current-thread runtime, background work such as a managed event
  subscription's renewal runs only while `block_on` is running.
- Do not call `block_on` from inside async code; Tokio panics.

There is no blocking API because it would still need a runtime inside, and a
second copy of every method to keep correct and tested. `block_on` keeps your
code on the one implementation. The same example is a compiled doctest on the
crate front page.

---

## Command-line interface

The workspace contains the separately publishable `oxvif-cli` package, which
installs an executable named `oxvif`. It is a read-only ONVIF diagnostics and
fleet tool for both terminal users and Agents: named devices, discovery
snapshots, Groups and Views, native OS credential storage, deterministic
JSON/JSONL, typed errors, and stable exit codes all use the same command
surface.

Start with the **[complete CLI guide](docs/oxvif-cli.md)** for installation,
commands, security behavior, automation contracts, and exit codes.

Install the CLI from crates.io:

```sh
cargo install oxvif-cli --locked
oxvif --version
```

Repository contributors can install the current checkout instead:

```sh
cargo install --path crates/oxvif-cli --locked
oxvif --help
oxvif agent guide --output json
oxvif setup front-door 192.168.1.100 --name "Front Door" --tag entrance
oxvif --device front-door device info --output json --non-interactive
oxvif --group taipei-f1 --jobs 16 health check --output jsonl --non-interactive
```

Passwords are never stored in the registry. Native persistence uses Windows
Credential Manager, macOS Keychain, or Linux Secret Service over D-Bus;
automation can use `--password-stdin` or trusted process-environment injection
without persistence. Private HTTPS devices can add repeatable
`--ca-certificate <FILE>` PEM bundles without disabling certificate-chain or
hostname verification.

APT and Homebrew packages are distributed only through channels explicitly
listed in the project README after independent installation verification. Use
crates.io or the checksum-verified portable artifacts attached to the matching GitHub
Release until a native package channel is listed. See the
[0.17.0 verification and limitations](docs/releases/0.17.0-changelog.md#verification-and-limitations).

---

## Serde support (`serde` feature)

Enable the `serde` feature to derive `Serialize` + `Deserialize` on every
response type in `oxvif::types`, plus the WS-Discovery result types
(`DiscoveredDevice`, `DiscoveryEvent`) returned by `discovery::probe` and friends.
This lets you expose them directly over a REST API (or persist them as JSON)
without hand-cloning parallel structs.

```toml
[dependencies]
oxvif = { version = "0.19", features = ["serde"] }
```

```rust
// Any response type, straight to JSON — no shadow structs.
let profiles = session.get_profiles().await?;
println!("{}", serde_json::to_string_pretty(&profiles)?);

// …and back again, so they work as request bodies too.
let round_tripped: Vec<oxvif::MediaProfile> = serde_json::from_str(&json)?;
```

In a web handler that means the response type *is* the API type:

```rust
use std::sync::Arc;
use axum::{Json, extract::State, http::StatusCode};

async fn presets(
    State(session): State<Arc<oxvif::OnvifSession>>,
) -> Result<Json<Vec<oxvif::PtzPreset>>, StatusCode> {
    session.ptz_get_presets("Profile_1").await
        .map(Json)
        .map_err(|_| StatusCode::BAD_GATEWAY)
}
```

Field names are the Rust-native `snake_case` identifiers (no `rename_all`), and
`Deserialize` is derived too, so the types also work as request bodies. The
feature is opt-in: it pulls no new dependency and costs nothing when disabled.

---

## `OnvifSession`

`OnvifSession` calls `GetCapabilities` once at construction, caches all service
URLs internally, and exposes every operation as a one-liner — no URL parameters
needed anywhere.

### Building a session

```rust
use oxvif::{OnvifSession, OnvifError};

#[tokio::main]
async fn main() -> Result<(), OnvifError> {
    let session = OnvifSession::builder("http://192.168.1.100/onvif/device_service")
        .with_credentials("admin", "password")
        .with_clock_sync()   // syncs WS-Security timestamp with device clock
        .build()
        .await?;

    // Capabilities are already cached — no extra round-trip
    let caps = session.capabilities();

    let profiles = session.get_profiles().await?;
    let uri      = session.get_stream_uri(&profiles[0].token).await?;
    println!("RTSP: {}", uri.uri);

    let status = session.ptz_get_status(&profiles[0].token).await?;
    println!("Pan: {:?}  Tilt: {:?}", status.pan, status.tilt);

    Ok(())
}
```

### Builder methods

| Method | Description |
|--------|-------------|
| `OnvifSession::builder(device_url)` | Start building a session |
| `.with_credentials(username, password)` | Enable WS-Security `UsernameToken` authentication |
| `.with_clock_sync()` | Call `GetSystemDateAndTime` first and apply UTC offset — prevents auth failures on devices with clock skew |
| `.with_transport(transport)` | Replace HTTP transport (for unit testing) |
| `.build().await` | Connect, sync clock (if set), call `GetCapabilities`, return `OnvifSession` |
| `.build_with_report().await` | Same initialization; return `(OnvifSession, SessionBuildReport)` or a boxed `SessionBuildFailure` with the original error and report |

`build_with_report` records `clock_read`, `capabilities` and `services_fallback`
in order, with elapsed milliseconds, controlled error classes, available clock
offset, and service URL sources (`configured`, `capabilities`, `services_fallback`,
`missing`). Reports omit URL/body/Fault text. Successful String transport results
have unknown HTTP status; known HTTP error statuses can be reported. Clock and
capability failures still abort; optional GetServices failure appears in the report
while initialization succeeds. Existing URLs are never overwritten.

```rust,no_run
# use oxvif::OnvifSession;
# async fn example() {
match OnvifSession::builder("http://camera/onvif/device_service")
    .with_clock_sync().build_with_report().await
{
    Ok((session, report)) => { println!("{:?}", report); let _ = session; }
    Err(failure) => println!("{:?}", failure.report),
}
# }
```

The separate report serializes with the `serde` feature. Inspect `failure.error`
explicitly for the original typed cause; it can contain sensitive wire information.
`HealthCheck::run_with_session_report` similarly returns `(HealthReport,
SessionBuildReport)` without extra traffic or changing the existing HealthReport
shape. HealthReport/captures retain their original diagnostic detail.

Client trace now emits only fixed operation Action, elapsed time, serialized
request/returned text byte counts and a controlled transport error class. Receiving
a String does not establish SOAP success or a particular HTTP status; these are
SOAP exchanges, not Digest HTTP request counts. Explicit capture APIs still retain
wire evidence. Selected credential redaction is not a general secret/PII sanitizer;
review captures before sharing and keep raw device captures outside the checkout.

### Session accessors

| Method | Description |
|--------|-------------|
| `session.capabilities()` | Returns the cached `&Capabilities` — no network call |
| `session.client()` | Access the underlying `&OnvifClient` directly (e.g. for custom transport or fine-grained URL routing) |

`OnvifSession` delegates every `OnvifClient` method — the full method list is in the
sections below (Device, Media, PTZ, Imaging, OSD, Events, Recording, Search, Replay).

---

## `OnvifClient`

Stateless and cheaply cloneable — safe to wrap in `Arc` and share across threads.
You manage the service URLs (obtained from `get_capabilities()` or `get_services()`),
which gives you full control over per-call routing.

Pass literal strings, not pre-escaped XML. Shared serialization escapes markup
and represents CR, LF and tab data with character references, preserving those
characters across XML text/attribute normalization. Field-specific validity and
device checks still apply. Existing bytewise fixtures containing these data
characters need the new reference spelling; public signatures and ordinary
values are unchanged. This does not repair mock paths that still bypass the
shared serializer or use legacy token extraction.

### Constructors and builder methods

| Method | Description |
|--------|-------------|
| `OnvifClient::new(device_url)` | Connect to device at `device_url` (e.g. `http://192.168.1.100/onvif/device_service`) |
| `.with_credentials(username, password)` | Enable WS-Security `UsernameToken` authentication |
| `.with_utc_offset(offset_secs: i64)` | Adjust WS-Security timestamp if device clock differs from local UTC |
| `.with_transport(Arc<dyn Transport>)` | Replace the default HTTP transport (used for unit testing) |

```rust
// Sync device clock before sending authenticated requests
let client = OnvifClient::new("http://192.168.1.100/onvif/device_service");
let dt = client.get_system_date_and_time().await?;
let client = client
    .with_credentials("admin", "secret")
    .with_utc_offset(dt.utc_offset_secs());
```

---

## WS-Discovery

Find ONVIF cameras on your local network without knowing their IP addresses.

```rust
use std::time::Duration;
use oxvif::discovery;

let devices = discovery::probe(Duration::from_secs(3)).await;

for d in &devices {
    println!("Found: {}", d.endpoint);
    for addr in &d.xaddrs {
        println!("  XAddr: {addr}");          // use this as device_url
    }
    for scope in &d.scopes {
        println!("  Scope: {scope}");         // e.g. "onvif://www.onvif.org/name/Camera1"
    }
}
```

**`DiscoveredDevice` fields:**

| Field | Type | Description |
|-------|------|-------------|
| `endpoint` | `String` | Unique endpoint URN (e.g. `uuid:...`) |
| `types` | `Vec<String>` | WS-Discovery types (e.g. `NetworkVideoTransmitter`) |
| `scopes` | `Vec<String>` | ONVIF scopes (name, location, hardware, etc.) |
| `xaddrs` | `Vec<String>` | Device service URLs — pass the first to `OnvifClient::new` |

`probe` returns an empty `Vec` on I/O errors; it never panics.

### Unicast probes

Multicast does not cross routers. When you already know the addresses, probe
them directly:

```rust
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;
use oxvif::discovery::{self, UnicastProbeOptions};

// One address. `probe_unicast` returns an empty Vec on I/O errors;
// `probe_unicast_result` returns them.
let ip: IpAddr = "192.168.1.100".parse()?;
let devices = discovery::probe_unicast_result(ip, Duration::from_secs(2)).await?;

// A list of addresses, at a bounded rate and with a total deadline.
// Defaults: one address per 20 ms, 2 s for the last replies, 30 s in total.
let targets = (1..=254).map(|host| IpAddr::V4(Ipv4Addr::new(192, 168, 1, host)));
let options = UnicastProbeOptions::default().with_deadline(Duration::from_secs(15));
let report = discovery::probe_unicast_targets(targets, &options).await?;
for found in &report.devices {
    println!("{} answered from {:?}", found.device.endpoint, found.responders);
}
```

`probe_unicast_targets` probes only the addresses you list; it never derives a
subnet from the local interfaces. It binds one socket per address family,
merges replies by endpoint as `probe` does, and records where each reply came
from in `responders`. Addresses the deadline cut off are in
`report.not_probed`. An address the system refuses to send to, such as a
broadcast address, is in `report.send_failures`, and the scan carries on. A
socket that cannot be bound, or a receive failure, returns `Err`.

### When multicast discovery finds nothing

An empty result from `probe` or `probe_rounds`, or `Ok` with an empty list from
`probe_result`, does not prove that no camera answered. Two cases were measured
on Ubuntu 20.04 under WSL2, the first against a stand-in camera (oxvif's mock
discovery responder) in a separate network namespace:

- **A host firewall that denies new inbound traffic.** With ufw active and its
  default `deny incoming`, `probe_result` returned `Ok` with no devices. The
  stand-in did answer: its reply reached the host, and the kernel logged a
  `UFW BLOCK` line for it with source port 3702. A reply to a multicast probe
  comes from the camera's own address, and connection tracking does not match
  it to a send addressed to the multicast group, so the firewall treats it as
  new inbound traffic. Admitting UDP from source port 3702 on the camera
  subnet fixed it. As root, with `10.77.0.0/24` replaced by your camera
  subnet:

  ```sh
  ufw allow proto udp from 10.77.0.0/24 port 3702
  ```

  Without that rule, `probe_unicast_targets` (above) still found the stand-in,
  because a reply to a unicast probe comes from the address the probe was sent
  to, and connection tracking matches it.
- **WSL2 in its default NAT mode.** `probe_result` inside WSL returned `Ok`
  with no devices, while the same call on the Windows host, on the same LAN,
  found 181. Run discovery on the Windows host. Whether unicast probes get
  through the WSL2 NAT was not measured.

Docker networks, firewalld and hand-written nftables rules were not measured.

---

## Device Service methods

### `get_capabilities() -> Result<Capabilities, OnvifError>`

Retrieves all service endpoint URLs and feature flags. **Always call this first.**

```rust
let caps = client.get_capabilities().await?;

let _ = caps.device.url;        // Device management service
let _ = caps.media.url;         // Media service (profiles / stream URIs)
let _ = caps.ptz.url;           // PTZ service
let _ = caps.events.url;        // Events service
let _ = caps.imaging.url;       // Imaging service
let _ = caps.analytics.url;     // Analytics service
let _ = caps.media2.url;        // Media2 service (None on many cameras — use GetServices)

let _ = caps.device.system.firmware_upgrade;
let _ = caps.device.security.tls_1_2;
let _ = caps.device.security.dot1x;          // from Security/Extension/Extension
let _ = caps.media.streaming.rtp_rtsp_tcp;
let _ = caps.events.ws_pull_point;
```

`SecurityCapabilities` models all twelve members `tt:SecurityCapabilities`
declares across its three levels. `username_token` is **not** among them and
was removed in 0.15.0 — ONVIF declares that name only on the *service*-level
type, so read it from `device_get_service_capabilities().security`.

### Per-service capabilities — `*_get_service_capabilities()`

`get_capabilities()` answers **which services exist and at what URL**. Each
service has its own `GetServiceCapabilities` answering **what that service can
do**, and all ten are implemented:

| Method | Returns |
|--------|---------|
| `device_get_service_capabilities()` | `DeviceServiceCapabilities` |
| `media_get_service_capabilities(media_url)` | `MediaServiceCapabilities` |
| `media2_get_service_capabilities(media2_url)` | `Media2ServiceCapabilities` |
| `ptz_get_service_capabilities(ptz_url)` | `PtzServiceCapabilities` |
| `imaging_get_service_capabilities(imaging_url)` | `ImagingServiceCapabilities` |
| `events_get_service_capabilities(events_url)` | `EventsServiceCapabilities` |
| `recording_get_service_capabilities(recording_url)` | `RecordingServiceCapabilities` |
| `search_get_service_capabilities(search_url)` | `SearchServiceCapabilities` |
| `replay_get_service_capabilities(replay_url)` | `ReplayServiceCapabilities` |
| `analytics(analytics_url)?.capabilities()` | `analytics::AnalyticsSupport` |

Analytics is reached through the `analytics` module rather than an
`OnvifClient` `*_get_service_capabilities` method: `OnvifClient::analytics(url)`
or `OnvifSession::analytics().await` returns an `analytics::AnalyticsService`,
whose `capabilities()` sends `GetServiceCapabilities`.

```rust
let caps = client.device_get_service_capabilities().await?;

let _ = caps.security.tls1_2;                 // Option<bool>
let _ = caps.security.max_users;              // Option<u32>
let _ = caps.system.user_config_not_supported;
let _ = caps.misc.map(|m| m.auxiliary_commands);  // what SendAuxiliaryCommand accepts
```

**Every flag is `Option<bool>`, not `bool`.** `None` means the device did not
mention the attribute; `Some(false)` means it said no. The two are different
answers, and collapsing them would defeat the reason for asking — a feature the
firmware never described is not the same as one it declined. The device-level
`Capabilities` from `get_capabilities()` uses bare `bool` and cannot make that
distinction, which is why the two families are separate types.

List-valued attributes are the deliberate exception: they are `Vec<_>`, empty
when absent, because for a list "absent" and "present but empty" both mean *no
items*.

A few field types read wrong and are right:

- `RecordingServiceCapabilities::max_recordings` is `f32` — `xs:float` in the
  schema, despite reading like a count.
- `Media2ServiceCapabilities::webrtc` is `Option<u32>`, a **session count**.
  `Some(0)` means WebRTC was described and no concurrent session is offered.
- `RecordingServiceCapabilities::onboard_storage` has a schema default of
  `true` which oxvif does **not** apply. Read
  `onboard_storage.unwrap_or(true)` if you want the schema's behaviour rather
  than the device's silence.

### `get_services() -> Result<Vec<OnvifService>, OnvifError>`

Use as a fallback when `caps.media2.url` is `None`:

```rust
let caps = client.get_capabilities().await?;
let media2_url = match caps.media2.url.clone() {
    Some(url) => Some(url),
    None => client
        .get_services()
        .await?
        .into_iter()
        .find(|s| s.is_media2())
        .map(|s| s.url),
};
```

> **`OnvifSession` does this for you for Profile G.** Some cameras advertise the
> recording / search / replay services only via `GetServices`, not the
> `GetCapabilities` extension. `OnvifSession::build` fills any missing one from
> `GetServices` automatically, so `get_recordings` / `search_recordings` /
> `get_replay_uri` work on those devices without a manual fallback.

### `get_system_date_and_time() -> Result<SystemDateTime, OnvifError>`

Retrieves the device clock. Compute the offset to keep WS-Security timestamps in sync.

```rust
let dt = client.get_system_date_and_time().await?;
let offset = dt.utc_offset_secs();   // device_utc − local_utc
```

### `get_device_info() -> Result<DeviceInfo, OnvifError>`

```rust
let info = client.get_device_info().await?;
// info.manufacturer, info.model, info.firmware_version, info.serial_number
```

### Hostname methods

| Method | Description |
|--------|-------------|
| `get_hostname()` | Returns `Hostname { from_dhcp: bool, name: Option<String> }` |
| `set_hostname(name: &str)` | Set a static hostname |

### NTP methods

| Method | Description |
|--------|-------------|
| `get_ntp()` | Returns `NtpInfo { from_dhcp: bool, servers: Vec<String> }` |
| `set_ntp(from_dhcp: bool, servers: &[&str])` | Configure NTP servers |

### `system_reboot() -> Result<String, OnvifError>`

Initiates a device reboot. Returns the device's informational message.

### `get_scopes() -> Result<Vec<String>, OnvifError>`

Returns the device's scope URIs — strings that describe the device's name,
location, hardware model, and capabilities
(e.g. `"onvif://www.onvif.org/name/Camera1"`). Completes Profile S coverage.

```rust
let scopes = client.get_scopes().await?;
for s in &scopes {
    println!("{s}");
}
```

### `set_scopes(scopes) -> Result<(), OnvifError>`

Replaces the device's *configurable* scopes with `scopes: &[&str]`. Fixed scopes
the device reports as non-configurable are untouched.

### `set_system_date_and_time(req) -> Result<(), OnvifError>`

Sets the clock — manual or NTP, with timezone and DST. Takes a
`SetDateTimeRequest`; pair it with `get_system_date_and_time()`.

### User management

| Method | Description |
|--------|-------------|
| `get_users()` | List all configured user accounts (usernames + access levels) |
| `create_users(users)` | Create accounts — `users` is `&[(&str, &str, &str)]` (username, password, level) |
| `delete_users(usernames)` | Delete accounts by username |
| `set_user(username, password, level)` | Modify an existing account; `password = None` leaves it unchanged |

### Network configuration

| Method | Description |
|--------|-------------|
| `get_network_interfaces()` | List interfaces with IP/MAC/MTU info → `Vec<NetworkInterface>` |
| `set_network_interfaces(token, config)` | Update IPv4 and/or IPv6 config from `&NetworkInterfaceConfig`; returns `bool` (reboot needed) |
| `get_network_protocols()` | List enabled protocols (HTTP/HTTPS/RTSP, ports) → `Vec<NetworkProtocol>` |
| `set_network_protocols(protocols)` | Enable/disable protocols — `protocols` is `&[(&str, bool, &[u32])]` |
| `get_dns()` | DNS servers + DHCP flag → `DnsInformation` |
| `set_dns(from_dhcp, servers)` | Set DNS servers |
| `get_network_default_gateway()` | Default gateway addresses → `NetworkGateway` |
| `set_network_default_gateway(ipv4_addresses)` | Replace the IPv4 default gateway list |
| `get_discovery_mode()` | Current WS-Discovery mode (`"Discoverable"` / `"NonDiscoverable"`) |
| `set_discovery_mode(mode)` | Change WS-Discovery mode |

### System & I/O

| Method | Description |
|--------|-------------|
| `get_system_log(log_type)` | Retrieve device log (`"System"` or `"Access"`) → `SystemLog` |
| `get_system_uris()` | Syslog / support-info / system-backup download URIs → `SystemUris` |
| `set_system_factory_default(default_type)` | Factory reset — `"Hard"` (full) or `"Soft"` (keep network) |
| `start_firmware_upgrade()` | Begin firmware upgrade (upload-URI flow) → `FirmwareUpgradeStart` (upload URI + timing) |
| `start_system_restore()` | Begin system restore (upload-URI flow) → `SystemRestoreStart` |
| `get_relay_outputs()` | List relay output ports → `Vec<RelayOutput>` |
| `set_relay_output_state(token, state)` | Set relay electrical state (`"active"` / `"inactive"`) |
| `set_relay_output_settings(token, mode, delay, idle)` | Configure relay mode/delay/idle-state |
| `get_digital_inputs(deviceio_url)` | List digital input ports → `Vec<DigitalInput>` — **DeviceIO endpoint**, see below |
| `get_storage_configurations()` | List SD/NAS storage locations → `Vec<StorageConfiguration>` |
| `set_storage_configuration(token, ...)` | Create or update a storage configuration entry |

`get_digital_inputs` is the one method in this table that does **not** go to the
device service. Digital inputs live on DeviceIO, so it takes that endpoint:

```rust
let caps = client.get_capabilities().await?;
let deviceio = caps.device_io.url.as_deref().unwrap();
for input in client.get_digital_inputs(deviceio).await? {
    println!("{} idle={}", input.token, input.idle_state);
}
```

A device that advertises no DeviceIO endpoint does not implement the operation.
If `caps.device_io.url` is `None`, fall back to `get_services()` and look for
`OnvifService::is_device_io()` — some firmware lists DeviceIO there and not in
`GetCapabilities`. `OnvifSession::get_digital_inputs()` does both for you.

The three relay-output methods above genuinely are device-service operations,
even though DeviceIO offers them too: `deviceio.wsdl` types those messages with
the device service's own elements.

---

## Media Service (Media1) methods

`media_set_synchronization_point(url, profile_token)` (also on `OnvifSession`)
requests synchronization of the selected profile's associated streams. See the
[Media synchronization guide](docs/media-synchronization.md) for service selection,
mock receipt-only policy and real-stream verification limits.

All Media1 methods use `media_url` from `caps.media.url`.

### Profile management

| Method | Returns | Description |
|--------|---------|-------------|
| `get_profiles(media_url)` | `Vec<MediaProfile>` | List all profiles |
| `get_profile(media_url, token)` | `MediaProfile` | Get a single profile |
| `create_profile(media_url, name, token)` | `MediaProfile` | Create a new empty profile |
| `delete_profile(media_url, token)` | `()` | Delete a non-fixed profile |
| `add_video_encoder_configuration(media_url, profile_token, config_token)` | `()` | Bind encoder config to profile |
| `remove_video_encoder_configuration(media_url, profile_token)` | `()` | Unbind encoder config |
| `add_video_source_configuration(media_url, profile_token, config_token)` | `()` | Bind video source to profile |
| `remove_video_source_configuration(media_url, profile_token)` | `()` | Unbind video source |

### Streaming

```rust
let profiles = client.get_profiles(&media_url).await?;

let rtsp = client.get_stream_uri(&media_url, &profiles[0].token).await?;
println!("RTSP: {}", rtsp.uri);

let snap = client.get_snapshot_uri(&media_url, &profiles[0].token).await?;
println!("Snapshot: {}", snap.uri);
```

### Video source and encoder configurations

| Method | Description |
|--------|-------------|
| `get_video_sources(media_url)` | Physical video inputs |
| `get_video_source_configurations(media_url)` | Crop/position window configs |
| `get_video_source_configuration(media_url, token)` | Single VSC by token |
| `set_video_source_configuration(media_url, config)` | Write VSC back to device |
| `get_video_source_configuration_options(media_url, token)` | Valid bounds ranges |
| `get_video_encoder_configurations(media_url)` | Codec / resolution / bitrate configs |
| `get_video_encoder_configuration(media_url, token)` | Single VEC by token |
| `set_video_encoder_configuration(media_url, config)` | Write VEC back to device |
| `get_video_encoder_configuration_options(media_url, token)` | Valid resolution/bitrate/fps ranges |

```rust
let mut enc = client.get_video_encoder_configuration(media_url, &token).await?;
if let Some(rc) = enc.rate_control.as_mut() {
    rc.bitrate_limit = 2048;   // 2 Mbps
}
client.set_video_encoder_configuration(media_url, &enc).await?;
```

---

## Media2 methods

`set_synchronization_point_media2(url, profile_token)` provides the corresponding
Media2 request, with a session wrapper and separate mock opt-in. It is not the
Events subscription synchronization operation; see the
[Media synchronization guide](docs/media-synchronization.md).

Media2 (`ver20/media/wsdl`) is the successor to Media1, with native H.265 support and a simplified encoder config structure. All Media2 methods use `media2_url`.

Since 0.17: Media2 frame-rate limits now use `f32`; fractional values are preserved,
and malformed present rate control returns an error. See the
[Rust/JSON migration and Media1 mock policy](docs/media2-frame-rate.md).
The mock now validates complete encoder writes atomically and shares options/write
limits. Capacity selects a source configuration; see the
[encoder contract](docs/mock-server.md#622-encoder-configuration-contract).

### Media1 vs Media2 key differences

| Feature | Media1 | Media2 |
|---------|--------|--------|
| H.265 | Read as `VideoEncoding::H265`; `set_video_encoder_configuration` refuses it | Native `VideoEncoding::H265` |
| Encoder config | Nested `H264`/`H265` sub-struct | Flat — `gov_length` and `profile` are top-level fields, and XML **attributes** on the wire |
| `GetStreamUri` response | `<MediaUri>` wrapper | Just `<Uri>` string |
| Write operations | Require `<ForcePersistence>true` | No `ForcePersistence` |

### Media2 method reference

| Method | Returns | Description |
|--------|---------|-------------|
| `get_profiles_media2(url)` | `Vec<MediaProfile2>` | List profiles with associated configurations (`Type=All`) |
| `get_stream_uri_media2(url, token)` | `String` | RTSP URI |
| `get_snapshot_uri_media2(url, token)` | `String` | HTTP snapshot URI |
| `get_video_source_configurations_media2(url)` | `Vec<VideoSourceConfiguration>` | |
| `set_video_source_configuration_media2(url, config)` | `()` | |
| `get_video_source_configuration_options_media2(url, token)` | `VideoSourceConfigurationOptions` | |
| `get_video_encoder_configurations_media2(url)` | `Vec<VideoEncoderConfiguration2>` | Flat H.265-capable config |
| `get_video_encoder_configuration_media2(url, token)` | `VideoEncoderConfiguration2` | |
| `set_video_encoder_configuration_media2(url, config)` | `()` | |
| `get_video_encoder_configuration_options_media2(url, token)` | `VideoEncoderConfigurationOptions2` | |
| `get_video_encoder_instances_media2(url, config_token)` | `VideoEncoderInstances` | Encoder capacity |
| `create_profile_media2(url, name)` | `String` | Create profile, returns new token |
| `delete_profile_media2(url, token)` | `()` | |
| `add_configuration_media2(url, profile, kind, token)` | `()` | Bind a configuration to a profile |
| `remove_configuration_media2(url, profile, kind, token)` | `()` | Unbind it |
| `get_metadata_configurations_media2(url, config_token, profile_token)` | `Vec<MetadataConfiguration>` | |
| `set_metadata_configuration_media2(url, config)` | `()` | |
| `get_metadata_configuration_options_media2(url, config_token, profile_token)` | `MetadataConfigurationOptions` | |
| `get_audio_source_configurations_media2(url)` | `Vec<AudioSourceConfiguration>` | |
| `get_audio_encoder_configurations_media2(url)` | `Vec<AudioEncoderConfiguration>` | |
| `get_audio_encoder_configuration_options_media2(url, config_token)` | `AudioEncoderConfigurationOptions` | |
| `set_audio_encoder_configuration_media2(url, config)` | `()` | |
| `get_audio_output_configurations_media2(url)` | `Vec<AudioOutputConfiguration>` | |
| `get_audio_decoder_configurations_media2(url)` | `Vec<AudioDecoderConfiguration>` | |
| `get_video_source_modes_media2(url, video_source_token)` | `Vec<VideoSourceMode>` | Sensor modes |
| `set_video_source_mode_media2(url, source_token, mode_token)` | `bool` | `true` if the device needs a reboot |

---

### Service-qualified media reads

Use `OnvifSession::media_catalogue` with `MediaSelection::Media1`, `Media2`
or `Auto`. Auto tries an advertised Media2 endpoint first. It tries Media1
after an absent endpoint or a qualified unsupported-action Fault. The catalogue
reports each attempt and where the selected URL came from. Authentication,
transport, endpoint policy and malformed response errors stop selection.

```rust
use oxvif::media_workflow::{MediaSelection, StreamRequest};

let catalogue = session.media_catalogue(MediaSelection::Auto).await?;
let profile = catalogue.select(Some(profile_token))?;
let stream = session.media_stream_uri(&profile, StreamRequest::Rtsp).await?;
let snapshot = session.media_snapshot_uri(&profile).await?;
let encoders = session.media_compatible_video_encoders(&profile).await?;
```

The profile handle carries the selected service and opaque token. Native
profile and encoder types retain source and configuration identities.
`profiles_for_source` filters by the underlying source token. Selection without
a token requires exactly one profile. URI requests support RTSP interleaving,
UDP unicast, UDP multicast and HTTP tunneling. Use
`media_stream_uri_with_capabilities` to reject explicitly unavailable
transports using the selected service's reported capabilities. URI retrieval
establishes the device's response to the request. Playback requires its own
observation.

Service-qualified reads use the configured device origin. Use
`OnvifSessionBuilder::with_endpoint_policy` with explicit trusted origins for
a device whose media service listens at another origin.

## PTZ methods

All PTZ methods use `ptz_url` from `caps.ptz.url`. Coordinates use the ONVIF normalised range: pan/tilt `[-1.0, 1.0]`, zoom `[0.0, 1.0]`.

| Method | Description |
|--------|-------------|
| `ptz_absolute_move(ptz_url, profile_token, pan, tilt, zoom)` | Move to an absolute position |
| `ptz_relative_move(ptz_url, profile_token, pan, tilt, zoom)` | Move by an offset |
| `ptz_continuous_move(ptz_url, profile_token, pan, tilt, zoom)` | Start continuous movement |
| `ptz_stop(ptz_url, profile_token)` | Stop all movement |
| `ptz_get_presets(ptz_url, profile_token)` | List all saved preset positions |
| `ptz_goto_preset(ptz_url, profile_token, preset_token)` | Move to a saved preset |
| `ptz_set_preset(ptz_url, profile_token, name, token)` | Save current position as preset |
| `ptz_remove_preset(ptz_url, profile_token, preset_token)` | Delete a preset |
| `ptz_get_status(ptz_url, profile_token)` | Current pan/tilt/zoom position and move state |
| `ptz_get_configurations(ptz_url)` | List all PTZ configurations |
| `ptz_get_configuration(ptz_url, token)` | Single PTZ configuration by token |
| `ptz_set_configuration(ptz_url, config, force_persist)` | Write PTZ configuration back to device |
| `ptz_get_configuration_options(ptz_url, token)` | Valid timeout ranges for a PTZ configuration |
| `ptz_get_nodes(ptz_url)` | List PTZ nodes (capabilities, preset count, home support) |
| `ptz_get_compatible_configurations(ptz_url, profile_token)` | Configurations the device will accept for this profile |
| `ptz_goto_home_position(ptz_url, profile_token, speed)` | Move to the configured home position |
| `ptz_set_home_position(ptz_url, profile_token)` | Save current position as home |
| `ptz_get_service_capabilities(ptz_url)` | What the PTZ service supports |
| `ptz_get_preset_tours(ptz_url, profile_token)` | List stored guard tours |
| `ptz_get_preset_tour(ptz_url, profile_token, tour_token)` | Single tour by token |
| `ptz_get_preset_tour_options(ptz_url, profile_token, tour_token)` | What tours the device accepts |
| `ptz_create_preset_tour(ptz_url, profile_token)` | Create an empty tour, returns its token |
| `ptz_modify_preset_tour(ptz_url, profile_token, tour)` | Write a tour back to the device |
| `ptz_operate_preset_tour(ptz_url, profile_token, tour_token, op)` | Start / stop / pause a tour |
| `ptz_remove_preset_tour(ptz_url, profile_token, tour_token)` | Delete a tour |
| `ptz_send_auxiliary_command(ptz_url, profile_token, data)` | Wiper / washer / IR lamp, per profile |

```rust
// Save current position
let token = client.ptz_set_preset(ptz_url, &profile, Some("Entrance"), None).await?;

// Query position
let status = client.ptz_get_status(ptz_url, &profile).await?;
println!("pan={:?} tilt={:?} zoom={:?} state={}",
    status.pan, status.tilt, status.zoom, status.pan_tilt_status);
```

**`PtzStatus` fields:** `pan`, `tilt`, `zoom` (`Option<f32>`), `pan_tilt_status`, `zoom_status` (`String` — `"IDLE"` or `"MOVING"`), `utc_time` (`Option<String>`), `error` (`Option<String>` — device fault description if any).

### Audio configuration and talkback

`session.audio_configurations(service)` selects a Media binding. Read source,
output and decoder configurations and options before submitting an explicit
replacement. Configuration, profile and hardware tokens are separate. Output
levels use the signed range returned by the device. Decoder codec options
describe the formats the device can receive. They do not select a codec in a
SOAP decoder configuration. Writes preserve the observed use count and return
an independent read-back result.

With the optional `talkback` feature, `stream_probe::talkback::Talkback::channel`
creates an owner and a 16-frame input queue. Supply 20 ms mono PCM frames at
8 kHz. The owner selects a PCMU send track and emits one paced RTP packet
per frame after PLAY succeeds. It uses one verified RTSP(S) connection, up to
1,500 frames or 30 seconds by default, and a separate one-second TEARDOWN
budget. The first delivery is push-to-talk with a single outgoing track.

### Analytics and recorded media

`session.analytics().await` exposes capabilities and installed or supported
rules/modules. QName type identities and parameter ordering are preserved.
Schema locations are returned as data. `analytics::MetadataDocument::parse`
accepts a complete, bounded MetadataStream document and retains rich events.

`session.recording_timeline()` provides summary, recording information,
attributes at a time and owned event searches. Use timezone-qualified
`RecordingTimestamp` values. Event search reuses the recording search budgets
and EndSearch cleanup, including partial results and explicit cancellation.

`session.recording_exports()` starts an export to an existing device storage
configuration and owns its operation token. Progress and cancellation are
separate calls. The optional `recording-download` feature accepts a separately
trusted HTTP(S) file URL, bounds transfer bytes and time, and publishes the
file only if the caller's local destination is available. File names in SOAP
are remote data. They are never used as a local path or a download URL.

### Media2 overlays

`session.media2_overlays(video_source_configuration_token)` binds OSD and
mask operations to a resolved Media2 endpoint and one video-source
configuration. Read `capabilities`, `osd_options` or `mask_options` before
offering edits. Text OSD supports the standard plain/date/time fields. Images
can be read and removed. Mask settings use normalized polygons and the
reported effect and color options.

Create, set and delete preflight the selected configuration and return the
device's acknowledgement with an independent read-back result. A lost or
invalid reply returns `OutcomeUnknown`. Reconcile by reading the configuration
before attempting another write. Profiles sharing a source configuration
can show the same overlay. On a device reporting `SingleColorOnly`, setting
a mask color can update other masks sharing the video source.

### Typed PTZ motion

Use `ptz_motion_capabilities` to read configuration defaults and the operation
spaces and timeout limits reported for that configuration. Pass the returned
evidence for the selected profile to `ptz_move`. `PtzMotion` supports absolute,
relative and continuous motion and per-axis stop. `PtzVector` contains optional
pan/tilt and zoom groups. Only supplied groups are serialized. A caller can
specify a coordinate space, speed override or continuous timeout.

The client checks finite values and reported limits before sending a request.
Missing limits remain unknown. The device validates coordinates in an
unreported space. Explicit Stop and the device's operation timeout control
physical movement.

### Preset tours

A preset tour is a stored guard tour: a named sequence of stops the camera
walks unattended. Create an empty tour, fill it in, then start it.

```rust
use oxvif::{
    PtzPresetTour, PtzPresetTourDirection, PtzPresetTourOperation,
    PtzPresetTourPresetDetail, PtzPresetTourSpot, PtzPresetTourStartingCondition,
    PtzPresetTourState, PtzPresetTourStatus,
};

// What this device will accept — a stop outside these bounds comes back as a
// fault rather than being clamped.
let opts = client.ptz_get_preset_tour_options(ptz_url, &profile, None).await?;
println!("directions: {:?}", opts.starting_condition.directions);
println!("stay time:  {:?}", opts.tour_spot.stay_time);

let token = client.ptz_create_preset_tour(ptz_url, &profile).await?;

let tour = PtzPresetTour {
    token: Some(token.clone()),
    name: Some("Night sweep".into()),
    status: PtzPresetTourStatus {
        state: PtzPresetTourState::Idle,
        current_tour_spot: None,
    },
    auto_start: true,
    starting_condition: PtzPresetTourStartingCondition {
        random_preset_order: Some(false),
        recurring_time: Some(2),
        recurring_duration: None,
        direction: Some(PtzPresetTourDirection::Forward),
    },
    tour_spots: vec![PtzPresetTourSpot {
        preset_detail: PtzPresetTourPresetDetail::PresetToken("Preset_1".into()),
        speed: None,
        stay_time: Some("PT15S".into()),
    }],
};
client.ptz_modify_preset_tour(ptz_url, &profile, &tour).await?;

client
    .ptz_operate_preset_tour(ptz_url, &profile, &token, PtzPresetTourOperation::Start)
    .await?;
```

Two things about the types are worth knowing before you build one:

- **`PtzPresetTour::token` is `Option<String>`.** `@token` is optional on
  `tt:PresetTour` in the schema, unlike `tt:PTZPreset/@token`, so a device may
  return a tour without one and oxvif does not treat that as an error. You
  still need a token on the way *in* to every operation that names an existing
  tour.
- **`PtzPresetTourPresetDetail` is an enum, not a struct.** The schema member
  is an `xs:choice` — `PresetToken`, `Home` or an explicit `Position`, exactly
  one. Three `Option` fields would let you send two at once and get an
  unhelpful fault back.

`PtzPresetTourState` and `PtzPresetTourDirection` both carry an
`Unknown(String)` variant. Both schema types end in `Extended`, so vendors do
extend them, and an unrecognised value is carried rather than turning
`ptz_get_preset_tours` into an `Err`.

### Auxiliary commands — there are two of them

`ptz_send_auxiliary_command(ptz_url, profile_token, data)` and
`send_auxiliary_command(command)` are **different ONVIF operations** that
happen to share a name. The first is the PTZ service's, is scoped to a media
profile, and returns the device's answer; the second is the Device service's
and is not. Cameras that implement a wiper generally implement the PTZ one, so
try that first.

The values a given camera accepts are vendor-namespaced, so oxvif does not
model them as an enum — they are **discoverable** instead:

```rust
let advertised = client
    .device_get_service_capabilities()
    .await?
    .misc
    .map(|m| m.auxiliary_commands)
    .unwrap_or_default();
// e.g. ["tt:Wiper|On", "tt:Wiper|Off", "tt:IRLamp|On", "tt:IRLamp|Off", "tt:IRLamp|Auto"]

let answer = client
    .ptz_send_auxiliary_command(ptz_url, &profile, "tt:Wiper|On")
    .await?;
```

`tt:AuxiliaryData` has a schema `maxLength` of 128, which oxvif does not
enforce: the device rejects an over-long value with a fault, and a client-side
check would be a second source of truth that drifts from the firmware.


---

## Audio Service methods

All audio methods use `media_url` from `caps.media.url`.

| Method | Returns | Description |
|--------|---------|-------------|
| `get_audio_sources(media_url)` | `Vec<AudioSource>` | Physical audio inputs (microphones) |
| `get_audio_source_configurations(media_url)` | `Vec<AudioSourceConfiguration>` | Audio source configs |
| `get_audio_encoder_configurations(media_url)` | `Vec<AudioEncoderConfiguration>` | Codec / bitrate / sample rate configs |
| `get_audio_encoder_configuration(media_url, token)` | `AudioEncoderConfiguration` | Single config by token |
| `set_audio_encoder_configuration(media_url, config)` | `()` | Write config back to device |
| `get_audio_encoder_configuration_options(media_url, token)` | `AudioEncoderConfigurationOptions` | Valid encoding / bitrate / sample rate options |

```rust
let sources = client.get_audio_sources(&media_url).await?;
println!("Audio inputs: {}", sources.len());

let mut enc = client.get_audio_encoder_configuration(&media_url, &token).await?;
enc.bitrate = 128;
client.set_audio_encoder_configuration(&media_url, &enc).await?;
```

**`AudioEncoderConfiguration` fields:** `token`, `name`, `use_count`, `encoding` (`AudioEncoding`), `bitrate` (kbps), `sample_rate` (kHz), `multicast` (`Option<MulticastConfiguration>`), `session_timeout` (`Option<String>`), `channels` (`Option<u32>`).

**`AudioEncoding` variants:** `G711`, `G726`, `Aac`, `Other(String)`.

Since 0.17: query codec options from the target Media service; strings are not
interchangeable. Audio options retain all repeated Items. Metadata now uses
structured multicast plus required session timeout; old Rust/JSON fields need
explicit migration. See [audio/metadata migration](docs/audio-metadata.md).

---

## Imaging Service methods

All imaging methods use `imaging_url` from `caps.imaging.url` and require a `video_source_token`.

| Method | Description |
|--------|-------------|
| `get_imaging_settings(imaging_url, source_token)` | Current brightness, contrast, IR cut, white balance, exposure |
| `set_imaging_settings(imaging_url, source_token, settings)` | Write modified settings back |
| `get_imaging_options(imaging_url, source_token)` | Valid ranges for each setting |
| `imaging_get_status(imaging_url, source_token)` | Current focus position and move state |
| `imaging_get_move_options(imaging_url, source_token)` | Valid focus movement ranges |
| `imaging_move(imaging_url, source_token, focus)` | Move focus: `FocusMove::Absolute`, `Relative`, or `Continuous` |
| `imaging_stop(imaging_url, source_token)` | Stop ongoing focus movement |

```rust
let mut s = client.get_imaging_settings(&imaging_url, &source_token).await?;
s.brightness = Some(70.0);
s.ir_cut_filter = Some("AUTO".into());
client.set_imaging_settings(&imaging_url, &source_token, &s).await?;
```

**`ImagingSettings` fields:** `brightness`, `color_saturation`, `contrast`, `sharpness`, `wb_cr_gain`, `wb_cb_gain`, `exposure_time`, `exposure_gain`, `exposure_iris`, `focus_default_speed`, `focus_near_limit`, `focus_far_limit`, `wide_dynamic_range_level` (`Option<f32>`); `ir_cut_filter`, `white_balance_mode`, `exposure_mode`, `exposure_priority`, `backlight_compensation`, `focus_mode`, `wide_dynamic_range_mode`, `image_stabilization_mode`, `tone_compensation_mode` (`Option<String>`).

```rust
// Move focus to an absolute position
client.imaging_move(&imaging_url, &source_token,
    &FocusMove::Absolute { position: 0.5, speed: None }).await?;

// Start continuous autofocus sweep
client.imaging_move(&imaging_url, &source_token,
    &FocusMove::Continuous { speed: 0.3 }).await?;
client.imaging_stop(&imaging_url, &source_token).await?;

// Query focus state
let status = client.imaging_get_status(&imaging_url, &source_token).await?;
println!("focus={:?}  state={}", status.focus_position, status.focus_move_status);
```

---

## OSD Service methods

On-screen display (OSD) elements overlay text or images on the video stream. All OSD methods use `media_url` from `caps.media.url`.

| Method | Returns | Description |
|--------|---------|-------------|
| `get_osds(media_url, config_token)` | `Vec<OsdConfiguration>` | List all OSD elements (pass `None` for all) |
| `get_osd(media_url, osd_token)` | `OsdConfiguration` | Get a single OSD by token |
| `set_osd(media_url, osd)` | `()` | Update an existing OSD |
| `create_osd(media_url, osd)` | `String` | Create a new OSD, returns its token |
| `delete_osd(media_url, osd_token)` | `()` | Delete an OSD element |
| `get_osd_options(media_url, config_token)` | `OsdOptions` | Valid OSD types and position options |

```rust
use oxvif::{OsdConfiguration, OsdPosition, OsdTextString};

// Create a date/time overlay in the upper-left corner
let osd = OsdConfiguration {
    token: String::new(),                           // empty = device assigns token
    video_source_config_token: vsc_token.clone(),
    type_: "Text".into(),
    position: OsdPosition { type_: "UpperLeft".into(), x: None, y: None },
    text_string: Some(OsdTextString {
        type_: "DateAndTime".into(),
        date_format: Some("MM/DD/YYYY".into()),
        time_format: Some("HH:mm:ss".into()),
        plain_text: None,
        font_size: Some(28),
        font_color: None,
        background_color: None,
        is_persistent_text: None,
    }),
    image_path: None,
};
let token = client.create_osd(&media_url, &osd).await?;
println!("Created OSD token: {token}");

// List all OSDs
let osds = client.get_osds(&media_url, None).await?;
for o in &osds {
    println!("[{}] type={} position={}", o.token, o.type_, o.position.type_);
}
```

**`OsdConfiguration` fields:** `token`, `video_source_config_token`, `type_` (`"Text"` or `"Image"`), `position` (`OsdPosition`), `text_string` (`Option<OsdTextString>`), `image_path` (`Option<String>`).

OSD serialization uses ordered text members and color/persistence attributes; custom position coordinates survive readback. Standard total/per-type quota attributes are available directly through `OnvifClient`, as well as `OnvifSession`. Legacy child forms remain readable.

**`OsdTextString` fields:** `type_`, `plain_text`, `date_format`, `time_format` (`Option<String>`), `font_size` (`Option<u32>`), `font_color`, `background_color` (`Option<OsdColor>`), `is_persistent_text` (`Option<bool>`). `OsdColor` carries `x`/`y`/`z` channel values, optional `colorspace` URI, and `transparent` level.

**`OsdOptions` fields:** `max_osd` (`u32`), `max_per_text_type` (`HashMap<String, u32>`), `types` (`Vec<String>`), `position_types` (`Vec<String>`), `text_types` (`Vec<String>`), `date_formats` (`Vec<String>`), `time_formats` (`Vec<String>`), `font_size_range` (`Option<(u32, u32)>`).

---

## Events Service methods

### Push notification origin

Use `notification_listener_with_peer(bind_addr).await?` to bind before subscribing
and receive `ReceivedNotification { message, peer }`. Bind errors are returned;
`message` remains the ordinary `NotificationMessage`. The synchronous
`notification_listener` remains available with its original payload and signature.

```rust
use futures::StreamExt as _;
let mut notifications = oxvif::notification_listener_with_peer(
    "127.0.0.1:8080".parse()?
).await?;
while let Some(received) = notifications.next().await {
    println!("{}: {}", received.peer, received.message.topic);
}
```

The peer comes from the TCP socket, not ONVIF XML or proxy headers. Its port is
the connection's source port, not the camera service port. NAT/proxies can hide
the original device; this is not authenticated camera identity. The wrapper does
not derive serde, leaving address export explicit and existing event JSON intact.
Dropping the stream cancels owned connections; unsubscribe on the device separately.
Both listeners allow 32 active connections and a 10-second request-read/HTTP-ack
deadline, with 128 KiB headers and a 1 MiB UTF-8 body. HTTP/1.0 and HTTP/1.1 POST
require one decimal `Content-Length`; duplicate lengths and `Transfer-Encoding`
are rejected. Invalid framing gets a best-effort HTTP 400 without events; overload
or deadline expiry closes the socket. Queue backpressure retains connection slots
until events are consumed; delivery is outside the request deadline.
The minimal listener does not provide TLS/authentication or full HTTP-server hardening.

### Pull-point subscriptions

ONVIF Events use a pull-point subscription model. All operations start with `events_url` from `caps.events.url`.

```rust
// 1. Discover available topics
let props = client.get_event_properties(&events_url).await?;
for topic in &props.topics {
    println!("Topic: {topic}");    // e.g. "VideoSource/MotionAlarm"
}

// 2. Subscribe
let sub = client.create_pull_point_subscription(
    &events_url,
    None,           // filter: None = all topics
    Some("PT60S"),  // expire after 60 seconds
).await?;
println!("Subscription URL: {}", sub.reference_url);

// 3. Poll for events
let msgs = client.pull_messages(&sub.reference_url, "PT5S", 50).await?;
for m in &msgs {
    println!("[{}] {} — data={:?}", m.utc_time, m.topic, m.data);
}

// 4. Extend subscription
let new_time = client.renew_subscription(&sub.reference_url, "PT60S").await?;

// 5. Cancel
client.unsubscribe(&sub.reference_url).await?;
```

`set_synchronization_point(subscription_url)` asks the device to re-send the
current state of every property topic on the subscription, so a client that
just connected does not have to wait for the next change to learn it.

### Continuous event stream

`event_stream` wraps the polling loop into an infinite async `Stream` — each item
is one `NotificationMessage`. Use `futures::StreamExt::take` or a `select!` block
to bound it, and call `unsubscribe` when done.

```rust
use futures::StreamExt as _;

let sub = client.create_pull_point_subscription(&events_url, None, Some("PT60S")).await?;
let mut stream = client.event_stream(&sub.reference_url, "PT5S", 10);

while let Some(Ok(msg)) = stream.next().await {
    println!("[{}] {} {:?}", msg.utc_time, msg.topic, msg.data);
}
```

**`PullPointSubscription` fields:**

| Field | Type | Description |
|-------|------|-------------|
| `reference_url` | `String` | Endpoint for `pull_messages`, `renew_subscription`, `unsubscribe` |
| `termination_time` | `String` | ISO-8601 timestamp when the subscription expires |

**`NotificationMessage` fields:**

| Field | Type | Description |
|-------|------|-------------|
| `topic` | `String` | Event topic path (e.g. `tns1:VideoSource/MotionAlarm`) |
| `utc_time` | `String` | Event timestamp from `Message/@UtcTime` |
| `property_operation` | `String` | `Message/@PropertyOperation` (e.g. `Initialized`, `Changed`, `Deleted`); empty when omitted |
| `source` | `HashMap<String, String>` | Source `SimpleItem` pairs (e.g. `VideoSourceToken = "VideoSource_1"`) |
| `data` | `HashMap<String, String>` | Data `SimpleItem` pairs (e.g. `IsMotion = "true"`) |

**`EventProperties` fields:**

| Field | Type | Description |
|-------|------|-------------|
| `topics` | `Vec<String>` | Flattened topic paths (e.g. `"VideoSource/MotionAlarm"`, `"RuleEngine/Cell/Motion"`) |

---

### Qualified pull points and managed subscriptions

`create_referenced_pull_point` returns an address, ordered reference parameters
and raw lease times. The referenced pull, renew and unsubscribe methods
serialize each parameter as a qualified SOAP header and send the operation's
WS-Addressing Action and MessageID. Qualified notifications retain topic
bindings and dialect, ordered Source, Key and Data, and XML-valued items.
`to_legacy` projects to the legacy structures with last-value semantics for
duplicate simple items. That projection discards reference parameters, keys
and XML items.

```rust
use oxvif::events::{ManagedEvent, ManagedEventOptions};

let mut subscription = session.managed_events(ManagedEventOptions::default()).await?;
if let Some(Ok(ManagedEvent::Notification(event))) = subscription.next().await {
    let message = event.to_legacy();
}
let outcome = subscription.close().await;
```

The worker polls and renews the lease concurrently. Creation requires usable
device clock and termination timestamps. The worker derives local monotonic
deadlines from the grant. Renew may omit CurrentTime and use the last paired
clock sample. A recovery emits a Gap because event continuity is uncertain.
Queue overflow returns a terminal error after buffered events. Explicit
`close().await` stops the worker and attempts bounded unsubscribe. Owner
Drop aborts local work and leaves the remote lease to expire.

Defaults are a 60-second requested lease, 15-second device pull wait, 20-second
exchange deadline, two-second cleanup, 100 ms poll interval, 32 notifications
per page, 128 queued entries, 1 MiB accounted queue bytes and two replacement
subscriptions with 12 seconds each. Reference parameters and event pages each
have a 256 KiB serialized retention cap. Namespace-expanded XML is parsed
within the production byte, depth and element limits. Queued bytes account for
serialized events. Parsed response and queue bookkeeping have separate costs.
`EndpointPolicy` allows the device origin and any explicitly trusted origins.
The built-in addressed HTTP path sends directly to the validated URL.
Custom transports control their HTTP routing and authentication.

### Event monitoring that survives interruptions

`managed_events` renews its lease and replaces a lost subscription, but does
not try to get back what happened in between. `managed_events_recovering` does,
as far as the device allows. Both return a `ManagedEventSubscription`.

| | `managed_events` | `managed_events_recovering` |
|---|---|---|
| Replaces the subscription after | a timeout, HTTP 408, 429, 502, 503 or 504, or a `ResourceUnknown` fault | the same, and connection failures such as a camera reboot |
| Marks the interruption with | `Gap` | `RecoveryGap { since }`, then `RecoveryResumed { through }` |
| Events missed meanwhile | not recovered | `Recovered` events if the device keeps a notification history and accepts `Seek`; otherwise `Snapshot` events with the current state of each property |
| When the queue is full | stops with `QueueFull` | stops pulling until the consumer catches up, and keeps renewing |
| Filter | one exact topic, through `managed_events_with_policy` | an ONVIF ConcreteSet expression |

```rust
use oxvif::OnvifSession;
use oxvif::events::{ManagedEvent, ManagedEventOptions, ManagedEventStop};

async fn monitor(session: &OnvifSession) -> Result<(), Box<dyn std::error::Error>> {
    let mut events = session
        .managed_events_recovering(
            ManagedEventOptions::default(),
            Some("tns1:VideoSource/MotionAlarm"),
        )
        .await?;
    while let Some(item) = events.next().await {
        match item {
            Ok(ManagedEvent::Notification(event) | ManagedEvent::Recovered(event)) => {
                let message = event.to_legacy();
                println!("{} {}", message.utc_time, message.topic);
            }
            Ok(ManagedEvent::Snapshot(event)) => {
                // The present state of a property, such as whether motion is active.
                let message = event.to_legacy();
                println!("state of {}: {:?}", message.topic, message.data);
            }
            Ok(ManagedEvent::RecoveryGap { since }) => {
                // Events after `since` may be missing or repeated. Treat state
                // derived from earlier events as stale.
                println!("gap since {since}");
            }
            Ok(_) => {}      // RecoveryResumed, and variants added later
            Err(_) => break, // terminal; the report says why
        }
    }
    let report = events.close().await;
    if report.stop == ManagedEventStop::RecoveryExhausted {
        // Start a new subscription after a back-off, and treat it as another gap.
    }
    if let Some(error) = &report.cleanup_error {
        println!("unsubscribe failed, the lease expires on its own: {error}");
    }
    Ok(())
}
```

**What a gap means.** A recovery always delivers `RecoveryGap` first, even when
history is recovered afterwards. `since` is the device time of the last
completed pull, or of the original subscription. `RecoveryResumed` follows once
a replacement exists; `through` is its device time, or `None` when the device
did not report a time later than `since`.

- `Recovered` events come from the device's retained history after `since`.
  Some may be missing or repeated; nothing guarantees the interval is complete.
- If the device keeps no history, oxvif asks it for the current state instead,
  delivered as `Snapshot` events. Property events, such as motion or a digital
  input, then show their present value. Momentary events in the gap are lost.

**Stopping.** `close().await` stops the worker, unsubscribes and returns a
`ManagedEventReport`: `stop`, `cause`, `cleanup_error`, `recoveries` and
`recovery_cleanup_failures`. Call it even after `next()` returned an error;
repeated calls return the same report. `cancellation()` gives a handle that
stops the subscription from another task while one task waits in `next()`.
Dropping the subscription without `close` stops only the local work: the device
keeps the subscription until its lease expires, 60 seconds by default, and many
cameras allow only a few at once.

**Long-running monitoring.** `max_recoveries` (default 2) counts every attempt
to create a replacement over the subscription's lifetime, successful or not,
and each recovery must succeed within `recovery_timeout` (default 12 seconds).
A camera reboot usually takes longer. When the report's `stop` is
`RecoveryExhausted`, start a new subscription after a back-off and treat the
restart as another gap. Raising the two limits defers this but does not remove
it.

The example is also a compiled doctest on
`OnvifSession::managed_events_recovering`.

## Recording Service methods

Access and manage recordings stored on the device (NVR/DVR). Obtain `recording_url`
from `get_services()` — namespace `http://www.onvif.org/ver10/recording/wsdl`.

### Read operations

| Method | Returns | Description |
|--------|---------|-------------|
| `get_recordings(recording_url)` | `Vec<RecordingItem>` | List all stored recordings |
| `get_recording_jobs(recording_url)` | `Vec<RecordingJob>` | List all recording jobs |
| `get_recording_job_state(recording_url, job_token)` | `RecordingJobState` | Current active state of a job |

### Write operations

| Method | Returns | Description |
|--------|---------|-------------|
| `create_recording(recording_url, config)` | `String` | Create a new recording entry (`config: &RecordingConfiguration`), returns token |
| `delete_recording(recording_url, recording_token)` | `()` | Delete a recording and all its tracks |
| `create_track(recording_url, recording_token, track_type, description)` | `String` | Add a track to a recording, returns track token |
| `delete_track(recording_url, recording_token, track_token)` | `()` | Remove a track from a recording |
| `create_recording_job(recording_url, config)` | `String` | Create a new recording job (`config: &RecordingJobConfiguration`), returns job token |
| `set_recording_job_mode(recording_url, job_token, mode)` | `()` | Set job mode (`"Active"` or `"Idle"`) |
| `delete_recording_job(recording_url, job_token)` | `()` | Delete a recording job |

```rust
// Create a recording and start a job
let config = RecordingConfiguration {
    source_name: "Camera1".into(),
    source_id: "src1".into(),
    location: "Front door".into(),
    description: "Front door camera".into(),
    content: String::new(),
    maximum_retention_time: "PT0S".into(),
};
let rec_token = client.create_recording(&recording_url, &config).await?;

let track_token = client.create_track(
    &recording_url, &rec_token, "Video", "Main stream"
).await?;

let job_config = RecordingJobConfiguration {
    recording_token: rec_token.clone(),
    mode: "Active".into(),
    priority: 1,
    source_token: "VideoSourceToken_0".into(),
};
let job_token = client.create_recording_job(&recording_url, &job_config).await?;
println!("Job token: {job_token}");

// Check job state
let state = client.get_recording_job_state(&recording_url, &job_token).await?;
println!("Active state: {}", state.active_state);
```

**`RecordingItem` fields:** `token`, `source` (`RecordingSourceInformation`), `content`, `tracks` (`Vec<RecordingTrack>`).

**`RecordingSourceInformation` fields:** `source_id`, `name`, `location`, `description` (`String`), `address` (`Option<String>` — network address of the source device).

**`RecordingTrack` fields:** `token`, `track_type` (`"Video"`, `"Audio"`, `"Metadata"`), `description` (`String`), `data_from`, `data_to` (`Option<String>` ISO-8601 — time bounds of recorded data in this track).

**`RecordingJob` fields:** `token`, `recording_token`, `mode`, `priority` (`u32`), `source_token`.

**`RecordingJobState` fields:** `recording_token`, `active_state` (`"Active"`, `"Idle"`, or device-specific string).

---

## Search Service methods

Search through stored recordings. Obtain `search_url` from `get_services()` —
namespace `http://www.onvif.org/ver10/search/wsdl`.

| Method | Returns | Description |
|--------|---------|-------------|
| `find_recordings(search_url, max_matches, keep_alive)` | `String` (search token) | Start an async recording search |
| `get_recording_search_results(search_url, token, max_results, wait_time)` | `FindRecordingResults` | Poll results (call until `search_state == "Completed"`) |
| `end_search(search_url, token)` | `()` | Release search session on device |
| `recording_search(search_url, options)` | `RecordingSearch` | Construct a single-use owner without I/O |
| `search_recordings_with_report(search_url, options)` | `RecordingSearchReport` | Bounded workflow; errors retain partial results and cleanup |
| `search_recordings(search_url, max_matches)` | `Vec<RecordingInformation>` | Default budgets; success requires Completed |

```rust
use oxvif::RecordingSearchOptions;

match client.search_recordings_with_report(search_url, RecordingSearchOptions::default()).await {
    Ok(report) => {
        assert_eq!(report.stop_reason(), oxvif::RecordingSearchStopReason::Completed);
        // Inspect report.cleanup() independently before consuming the records.
        let recordings = report.into_recordings();
    }
    Err(failure) => {
        // Safe controlled summary; report/cause can contain private device data.
        eprintln!("{failure}");
        let (partial_report, original_cause) = failure.into_parts();
    }
}
```

The same three helpers exist on `OnvifSession` without a URL argument. A report
counts parsed pages and accepted records separately. Unknown states and pages
that would exceed an item/byte limit fail without retaining that page; earlier
accepted pages stay available in `RecordingSearchFailure::report()`. Record order
and duplicate opaque recording tokens are preserved. Only Completed returns Ok;
cleanup failure/timeout remains separate even after completion. EndSearch's optional
`Endpoint` value is retained verbatim. No automatic RPC retries occur.

| Resource | Default / boundary |
| --- | --- |
| Find + polling | 120 seconds total; transport may have a shorter timeout |
| Parsed pages / retained items | 20 / 2,000; optional MaxMatches also caps items |
| Retained result bytes | 16 MiB, charged by record struct size + decoded UTF-8 field lengths |
| Poll request | 100 results, PT5S wait; 100 ms delay after each nonterminal reply |
| Remote lease / cleanup | PT60S requested keepalive / separate two-second EndSearch deadline |
| Concurrent work / retries | One RPC at a time per owner, no spawned task / zero retries |
| Response / outbound XML | Existing production 4 MiB/depth 64/65,536-element limits; outbound serialization uses the existing RPC contract and escaped token |

`RecordingSearchOptions` provides builders/getters for these workflow budgets;
invalid positive limits and xs:int ranges fail before I/O. Accounted retained
bytes exclude vector spare capacity, the search token and a currently decoded
response; they are not a peak-memory guarantee. Direct Find/Poll/End RPCs remain
available and their caller owns lifecycle and budgets.

For cooperative cancellation, keep the owner and clone `owner.cancellation()`
before awaiting `owner.run()`. Signalling that handle stops polling and runs one
bounded cleanup attempt. If a timeout/select/abort externally drops `run`, retain
the owner and call `owner.cancel_and_close().await`. `close` is idempotent and
attempts EndSearch at most once; dropping its pending future caches Interrupted,
because the remote outcome is unknown. Dropping the owner only cancels locally;
it performs no network I/O or task spawn. A lost Find reply leaves no known token
and relies on the device's lease expiry. Await a normal report return when both
partial results and cleanup evidence are required.

Compatibility: `search_recordings` keeps its signature, preserves original
Find/poll errors and still discards cleanup outcomes. It now rejects incomplete
results using `OnvifError::RecordingSearchIncomplete { reason }`. Add that arm to
downstream exhaustive matches and use the report API for partial results. The
new error variant is source-breaking for exhaustive consumers and was released
in 0.18.0. CLI structured envelope schema v3 is unchanged; maintenance error
classification uses SEARCH_INCOMPLETE without retrying or inventing a SOAP fault.

**`FindRecordingResults` fields:** `search_state` (`"Queued"`, `"Searching"`, `"Completed"`), `recording_information` (`Vec<RecordingInformation>`).

**`RecordingInformation` fields:** `recording_token`, `source_name`, `earliest_recording`, `latest_recording`, `content`, `recording_status`.

---

## Replay Service methods

Stream a stored recording over RTSP. Obtain `replay_url` from `get_services()` —
namespace `http://www.onvif.org/ver10/replay/wsdl`.

| Method | Returns | Description |
|--------|---------|-------------|
| `get_replay_uri(replay_url, recording_token, stream_type, protocol)` | `String` | RTSP URI for playback |

```rust
let uri = client.get_replay_uri(
    &replay_url,
    &rec.recording_token,
    "RTP-Unicast",
    "RTSP",
).await?;
println!("Playback: {uri}");
// Open in VLC: vlc "{uri}"
```

---

## Health check (`health` feature)

Point it at a camera, get a Pass/Warn/Fail/Skip report with a Profile S/T/G
verdict. A readable alternative to the official ONVIF Device Test Tool — pure
library code over `OnvifSession`. The feature adds the optional `serde`,
`serde_json` and `digest_auth` dependencies and enables `stream-probe`, which
brings its own RTSP, SDP and TLS dependencies.

### Try it now — no camera

```bash
cargo run --example healthcheck --features health,mock-server -- --mock
```

That starts a throwaway mock camera in-process and checks it. You get the real
report format, and you can try `--json` and `--baseline` the same way:

```text
ONVIF health check — http://127.0.0.1:27365/onvif/device
  31 pass · 0 warn · 0 fail · 1 skip   (20 ms total)

  [Connectivity]
    PASS connect                          5ms  GetCapabilities ok
    PASS get_device_info                  3ms  oxvif-mock MockCam-1080p fw 1.0.0

  [Time]
    PASS system_date_time                 3ms  skew 0s

  [Services]
    PASS get_services                     5ms  9 service(s)
    PASS service_caps_self_consistent     0ms  24 fact(s) cross-checked, no contradiction
    …
```

Then point it at your own camera:

```bash
cargo run --example healthcheck --features health -- \
    http://192.168.1.100/onvif/device_service admin password
```

### In your own code

```toml
[dependencies]
oxvif = { version = "0.19", features = ["health"] }
```

```rust
use oxvif::health::HealthCheck;

#[tokio::main]
async fn main() {
    let report = HealthCheck::new("http://192.168.1.100/onvif/device_service")
        .with_credentials("admin", "password")
        .run()
        .await;

    // Human-readable: per-check status, timings, profile verdict.
    println!("{report}");

    // Or inspect it programmatically.
    for c in &report.checks {
        println!("{:?} {} — {}", c.status, c.id, c.detail);
    }
    println!("Profile S: {:?}", report.profiles.profile_s.verdict);

    if !report.ok() {
        std::process::exit(1);   // something actually failed
    }
}
```

`HealthCheck::run()` never returns an error — an unreachable device is a failing
`connect` check with a structured `CheckError`, not an `Err`, so a batch run over a fleet cannot be derailed by
one bad camera. Checks run concurrently and are read-only unless you opt in
below.

### Common options

| Builder call | What it adds |
|---|---|
| `.with_credentials(user, pass)` | WS-Security + HTTP Digest |
| `.with_clock_sync(true)` | Sync to the device clock first — fixes spurious auth failures |
| `.with_liveness_probes(true)` | Actually fetch the snapshot / reach the RTSP port / exercise Profile G |
| `.with_write_checks(true)` | One non-destructive write round-trip |
| `.with_force_unsupported(true)` | Hunt for services the device failed to advertise |
| `.with_capture(true)` | Keep the raw SOAP of every *failing* call, credentials blanked |

`report.to_json()` / `to_json_pretty()` for CI; `report.diff(&previous)` for
"what changed since the last run".

> **Want this with a GUI?** [**OxDM**](https://github.com/smiti1642/oxdm) — the
> ONVIF device manager built on this crate — drives the same `HealthCheck` from
> a **Diagnostics** tab: per-service Pass/Warn/Fail/Skip, the Profile S/T/G
> verdict, "save as baseline" plus an automatic diff on the next run, and batch
> runs across a fleet exportable as JSON or JUnit XML for CI. Everything below
> is the library underneath it, so the two report the same thing.

[![A fleet health run in OxDM: one row per camera with pass/warn/fail/skip counts, Profile S/T/G badges, and live stream and recording probe results](https://raw.githubusercontent.com/smiti1642/oxdm/main/docs/health-check.png)](https://github.com/smiti1642/oxdm)

<sub>A batch run over a fleet — demonstrated in **[OxDM](https://github.com/smiti1642/oxdm)**, which drives this crate's `HealthCheck`. The `snapshot 291 KB` / `RTSP OK` / `replay URI OK` badges are the liveness probes below: real bytes fetched, not an advertised URL echoed back.</sub>

---

### Reference — what each option actually does

Everything from here down is detail. The block above is enough to use it.

**Active liveness probing (opt-in).** By default the check only confirms the
device *answered* each SOAP call. Enable `with_liveness_probes(true)` to also
verify the results actually work:

```rust
let report = HealthCheck::new(url)
    .with_credentials("admin", "password")
    .with_liveness_probes(true)   // RTSP description, snapshot and recording calls
    .run()
    .await;
```

With it on, the stream check reports OPTIONS, authenticated DESCRIBE and the
SDP video codec independently. Use `with_stream_options` to opt in to the
first-packet observation. The snapshot check fetches bounded bytes and checks
the image signature (not full decoding), and the `recording` / `search` / `replay` checks genuinely exercise
Profile G (recording search + replay-URI resolution) instead of reporting
advertised-only presence. Off by default because these open extra RTSP/HTTP
connections the read-only SOAP checks never touch.

Snapshots use the CLI's shared `health::snapshot` core: same device host,
no redirect/proxy/HTTPS downgrade, a 16 MiB limit and one total deadline.
Digest failure never falls back to Basic. HTTP/1.1 title-case field names address
firmware interoperability without changing standard Digest values. Configure
snapshot deadlines and additional certificate roots with `with_snapshot_options`;
SOAP transport configuration remains separate. PNG/BMP recognition is an extra
compatibility feature, not proof of ONVIF JPEG conformance or successful decoding.

**Force-verifying undeclared services (opt-in).** `with_force_unsupported(true)`
goes after the *opposite* problem — a device that under-declares. For each
profile-gating service the device doesn't advertise (Media2, recording / search /
replay), it tries a few conventional service URLs (and the device endpoint
itself) and calls the operation; one that answers is flagged as **under-declared**
rather than counted as unsupported. Best-effort — vendors use non-standard paths,
so a miss isn't proof of absence.

**Raw-SOAP capture (opt-in, 0.13+).** `with_capture(true)` records the raw
request/response of every SOAP call that **fails** (a transport error or a SOAP
Fault) into `HealthReport::captured` — the raw evidence for *why* a brand
rejected a call, to pair with the structured `CheckError`. Off by default;
successful (credential-bearing) requests are never stored, and stored requests
have their WS-Security `Password`/`Nonce` and any plaintext account password in
the body (`create_users`, `set_user`) blanked, so a capture carries no password
or credential-derivation material. Each `CapturedExchange` keys on the SOAP
action.

**Structured facts (0.11+).** For building a cross-brand conformance corpus, the
report carries machine-readable facts alongside the human-readable strings:

- `CheckResult::error` — an optional `CheckError` on a failing check with a
  `class` (`ErrorClass::SoapFault` / `Precondition` / `Parse` / `Http` /
  `InvalidArgument`), the ONVIF `subcode` (e.g. `ter:NotAuthorized`),
  `fault_code`, `reason`, and verbatim `detail`. This lets you group the *same*
  fault across vendors by subcode instead of re-parsing free-text reasons, and
  separate genuine device faults from client-side preconditions.
- `HealthReport::clock_skew_s` — the numeric device-vs-local clock skew, the
  usual cause of spurious WS-Security auth failures.
- `HealthReport::declared_profiles` — the profiles the device *self-declares*
  via its scopes (e.g. `["S", "T", "G"]`), read from `GetScopes`. Compare
  against the *assessed* `profiles` verdicts to flag "declares Profile G but
  replay/search fail".
- `ProfileAssessment::profile_{s,t,g}` — each a `ProfileState { verdict, missing,
  unverified }`. `verdict` is `conformant` / `partial` / `unsupported` /
  **`inconclusive`**; the last means required checks couldn't be tested (auth
  blocked / skipped) with nothing verified to fail — kept distinct from `partial`
  so "couldn't verify" is never read as "non-conformant". `missing` lists the
  ids that genuinely failed, `unverified` the ones that couldn't be tested.
  Profile T additionally requires `media2` (Media2 advertised) and
  `event_motion_topic` (a motion-alarm topic), so a Profile-S-only device is not
  read as near-T.
- **`Category::Security` / `auth_enforcement`** — when credentials are supplied, a
  credential-free `GetDeviceInformation` probe checks the device actually enforces
  authentication. Serving device info anonymously is a security `Warn`; a rejection
  is a `Pass`.

**Per-service capabilities, and the device against itself (0.15+).** Nine
`service_caps_*` checks ask each advertised service its own
`GetServiceCapabilities` — `Pass` when it answers, `Skip` when the service is not
advertised, `Fail` when it is advertised and refuses.

Then `service_caps_self_consistent` does the part no single call can:
**twenty-four attributes are stated twice by the device**, once in the
device-level `GetCapabilities` and again in a service's
`GetServiceCapabilities` (twenty on Device — four network, five system, eleven
security — three on Media streaming, one on Events). Everything else in a capability
report is a claim with nothing to contradict it; these can be *wrong* rather than
merely unknown, and a client trusting either source is guessing when they differ.

Only one direction is reported, and the asymmetry is the point:

| `GetCapabilities` | `GetServiceCapabilities` | verdict |
|---|---|---|
| `true` | `false` | **contradiction** — `Warn`, naming the attribute |
| `false` | `true` | counted, never warned |
| anything | absent | not compared |

The device-level `Capabilities` uses bare `bool` and so **cannot distinguish
"said no" from "did not say"** — an omitted `<tt:Network>` element, which is
legal and common, parses as four `false`s. `true` cannot come from absence, so
only the first row is a certainty. The second is counted and shown in the detail
(`N stated only by the service`) without a warning. Reading it as a finding would
flag every terse but conformant camera; oxvif's own mock tripped it six times
before its `GetCapabilities` was taught to state those blocks.

A contradiction is a `Warn`, not a `Fail`: the device works, and which source is
right is not knowable from here — but it has to be visible.

> **Note:** the `health` report shape changed in a **breaking** way in 0.12.0
> (profiles became an object, verdicts/`status.kind` lowercase, `elapsed_ms`
> nullable). 0.11 output was provisional. See the CHANGELOG.

**Parse coverage.** The report also includes a `Category::Coverage` dimension:
for a curated set of list operations it compares how many items the parser
returned against how many item elements the device actually sent, and warns when
the parser silently dropped data (the bug class where a wrong element name yields
an empty result with no error). It catches *list-emptying*; it does not catch
scalar *field-defaulting* — for that, validate against real hardware with the
**`conformance`** example (the mirror of `mock_server`):

```sh
cargo run --example conformance --features mock -- devices.txt
```

It points oxvif at a list of real cameras, dumps each raw SOAP response, and
prints a parsed summary so silent-parse mismatches stand out for review.

---

## HTTP response limits

`AuthenticationMode` selects `Combined`, `Digest` or `WsSecurity`. The default
combines HTTP Digest and a SOAP UsernameToken when credentials are supplied.
Set the mode on Client, Session builder or HealthCheck. A supplied Transport
controls HTTP authentication. Session's `with_auto_clock_sync` reads the clock
when UsernameToken credentials are in use.

`Transport::soap_post_with_options` accepts an explicit whole-exchange
deadline. The built-in implementation applies it across the Digest challenge,
retry and body read. It uses the configured trust roots and response cap.
Custom transports implementing only `soap_post` inherit an outer deadline and
retain their own shorter timeouts. Handle the new `TransportError::Deadline`
arm in exhaustive matches.

`HttpTransport::new()` uses a ten-second deadline per HTTP request (including
body reads) and a 4 MiB accumulated response-byte limit. Digest authentication
can issue multiple HTTP requests; an outer operation timeout can bound the whole
exchange. The cap covers HTTP 200/400/500 and other status bodies, including
chunked and unknown-length responses, before UTF-8 replacement decoding.

```rust,no_run
use oxvif::transport::{HttpTransport, HttpTransportOptions};
use std::time::Duration;

let transport = HttpTransport::from_options(HttpTransportOptions {
    timeout: Duration::from_secs(30),
    max_response_bytes: 8 * 1024 * 1024,
})?;
# Ok::<(), oxvif::transport::HttpTransportBuildError>(())
```

Both settings must be positive. `with_options`, credentials and private CA
bundles preserve each other's settings in either order. A cap refusal returns
`TransportError::ResponseTooLarge { limit }` without retaining the body and
should not be retried automatically. Downstream exhaustive matches on the public
error enums must handle the new resource and invalid-option variants. The cap
is a workload setting, not a measured device maximum or total-memory guarantee;
custom `Transport` implementations remain responsible for their own network reads.

Production SOAP parsing also checks complete input before constructing a DOM:
4 MiB UTF-8 text (including markup/attributes), depth 64 and 65,536 elements.
`parse_soap_body` enforces these limits even with a custom transport or a larger
HTTP byte cap. `SoapError::ResourceLimit { resource, limit }` identifies a local
refusal and is not retried; exhaustive error matches must include it.
Malformed/incomplete/multiple-root documents, DTDs and invalid attributes or
references now return `XmlParse`. XML declarations must specify version 1.0 and,
if present, UTF-8 encoding. These checks do not establish namespace/XSD conformance.
Legal Unicode, entity and CDATA contents and namespace-stripped typed parsing
remain supported. `XmlNode::parse_complete` exposes the same bounded entry point;
direct `XmlNode::parse` retains permissive legacy behavior without resource bounds,
including recursive consumer/destruction risks on deeply nested input.

## Logging and privacy

oxvif logs through the `tracing` crate and records nothing unless your
application installs a subscriber.

**What 0.18 and later log.** One `trace`-level event per SOAP exchange, with
target `oxvif::client` and the fields `action`, `request_bytes`,
`response_bytes`, `elapsed_ms` and `error_class`. No message body, header, URL,
credential or device answer is logged. Outside the mock, that is the only log
or print statement in the library. `tests/soap_trace_privacy.rs` checks both:
what the event carries, and that no other log or print statement exists. If
you turned oxvif's logging off because of what earlier versions wrote, you can
turn it back on.

**What 0.9.4 to 0.17.1 logged.** At `trace` level, target `oxvif::client`,
these versions wrote every SOAP request with its URL, and every response, in
full. Only an application that enabled `trace` for oxvif recorded them; the
`oxvif` CLI never did. Such logs can contain:

- the WS-Security header of every request: user name, nonce, creation time and
  password digest. A digest can be replayed for as long as the device accepts
  its timestamp.
- request bodies, including the plaintext password of every account created or
  changed with `create_users` or `set_user`.
- everything the device answered, such as stream URIs (some carry credentials),
  user names and network settings.

If you kept such logs, restrict or delete them. If others may have read them,
change the passwords of the accounts they cover.

**Looking at the wire.** For the content of messages, use an explicit capture
and review it before sharing it. `CapturingTransport` (`mock` feature) writes
each exchange to disk; `HealthCheck::with_capture` (`health` feature) keeps the
exchanges of failed checks. Both blank the WS-Security password and nonce,
and the plaintext password that `create_users` and `set_user` send in the
request body; 0.18.0 and earlier kept that body password. Neither removes
serial numbers, MAC addresses or host names.

The mock (`mock` and `mock-server` features) prints its own state changes to
stderr.

## Error handling

Stateless ONVIF RPCs return `Result<T, OnvifError>`; owned recording report APIs
return `Result<RecordingSearchReport, Box<RecordingSearchFailure>>`:

```rust
#[non_exhaustive]
pub enum OnvifError {
    Transport(TransportError),  // network / TLS / unexpected HTTP status
    Soap(SoapError),            // parse failure, missing field, or SOAP Fault
    InvalidArgument(String),   // rejected before network I/O
    RecordingSearchIncomplete { reason: oxvif::RecordingSearchStopReason },
}
```

```rust
use oxvif::error::OnvifError;
use oxvif::soap::SoapError;
use oxvif::transport::TransportError;

match client.get_capabilities().await {
    Ok(caps) => { /* use caps */ }
    Err(OnvifError::Transport(TransportError::Http(e))) => eprintln!("Network: {e}"),
    Err(OnvifError::Transport(TransportError::HttpStatus { status, body })) => {
        eprintln!("HTTP {status}: {body}");
    }
    Err(OnvifError::Soap(SoapError::Fault { code, reason, .. })) => {
        eprintln!("SOAP Fault [{code}]: {reason}");
    }
    Err(e) => eprintln!("Other: {e}"),
}
```

`OnvifError`, `SoapError`, `TransportError`, `HttpTransportBuildError` and
`health::ErrorClass` are `#[non_exhaustive]` from 0.19: a minor release may add
variants, so every `match` on them outside the crate needs a wildcard arm, as
the last arm above does.

> HTTP 500 is treated as `Ok` so the SOAP layer can parse the `<s:Fault>` detail.

---

## Testing without a real camera

A built-in mock ONVIF device routes 205 SOAP actions. Modeled
writes persist and corresponding getters reflect them; routing coverage does not
mean every effect is modeled. Classified reset, auxiliary, maintenance,
subscription/synchronization and search-ending stubs require individual
acknowledgment-only opt-ins for receipt-only workflows; see
[mock fidelity policy](docs/mock-server.md#135-explicit-acknowledgment-only-policy).

Profile creation obeys the advertised capacity. Media2 initial bindings, rename
and All selection commit atomically; touched reference counts and dependent replay
reads follow the commit. Imported fixtures are not truncated. See
[profile assembly and limits](docs/mock-server.md#63-profiles).

Source configuration writes validate the complete modeled value atomically; options
use sensor bounds rather than the current crop. Nonzero crop origins and unmodeled
extensions refuse explicitly. See [source settings and selectors](docs/mock-server.md#621-source-configuration-contract).

### Try it now — a test that needs nothing

```toml
[dev-dependencies]
oxvif = { version = "0.19", features = ["mock"] }
```

```rust
use std::sync::Arc;
use oxvif::{OnvifClient, mock::MockTransport};

#[tokio::test]
async fn my_code_handles_a_camera() {
    let client = OnvifClient::new("http://mock")
        .with_transport(Arc::new(MockTransport::new()));

    // A real Set → Get round-trip. No network, no sockets, no hardware.
    client.set_hostname("lab-cam").await.unwrap();
    assert_eq!(
        client.get_hostname().await.unwrap().name.as_deref(),
        Some("lab-cam"),
    );
}
```

`cargo test` — that's it. Nothing to start, nothing to clean up.

### Which one do I want?

|  | `MockTransport` (`mock`) | `MockServer` (`mock-server`) |
|---|---|---|
| Wiring | Injected into the client | A real bound port you connect to |
| Exercises | Your code + the parsers | …**plus** the HTTP transport and WS-Security |
| Needs | nothing | `axum`, an ephemeral port |
| Use for | unit tests | integration tests, and driving oxvif from *other* tools |

Start with `MockTransport`. Reach for `MockServer` when you want the real
transport in the loop, or when something outside your test — OxDM, Frigate, ONVIF
Device Manager — needs an ONVIF device to talk to.

```rust
use oxvif::{OnvifSession, mock::MockServer};

#[tokio::test]
async fn over_real_http() -> Result<(), oxvif::OnvifError> {
    let server = MockServer::start().await.unwrap();   // ephemeral 127.0.0.1 port

    // An ordinary session — nothing injected, the real HTTP stack runs.
    let session = OnvifSession::builder(server.device_url()).build().await?;
    assert_eq!(session.get_device_info().await?.manufacturer, "oxvif-mock");
    Ok(())
}   // the server shuts down when dropped
```

### Making it misbehave

The point of a mock is the cases a real camera won't reproduce on demand:

```rust
let mock = MockTransport::new();

// Seed the device into the state you need:
mock.device().modify(|s| s.hostname = "seeded-cam".into());

// Arm a single-shot fault for the next matching call:
mock.inject_fault("GetProfiles", "ter:NotAuthorized", "denied");

let client = OnvifClient::new("http://mock").with_transport(Arc::new(mock.clone()));
assert!(client.get_profiles("http://mock/media").await.is_err());  // consumes it

// Then assert what your code did to the device:
client.set_hostname("after").await.unwrap();
assert_eq!(mock.device().read().hostname, "after");
```

`MockTransport` is `Clone` and every clone shares one device state, so the handle
you keep and the one the client holds are the same device. `MockServer` has the
same three methods (`.device()`, `.inject_fault()`, `.clear_faults()`).

Both default to **no authentication** so tests stay frictionless — call
`.with_auth()` (`MockTransport`) or `.enforce_auth(true)`
(`MockServer::builder()`) to exercise WS-Security.

---

### Reference

Everything from here down is detail. The blocks above are enough to use it.

**1. `MockTransport` — embedded in the client** (in-process, no sockets, no axum):

```rust
use std::sync::Arc;
use oxvif::{OnvifClient, mock::MockTransport};

#[tokio::test]
async fn embedded_mock() {
    let client = OnvifClient::new("http://mock")
        .with_transport(Arc::new(MockTransport::new()));

    client.set_hostname("lab-cam").await.unwrap();
    let h = client.get_hostname().await.unwrap();   // Set → Get round-trips
    assert_eq!(h.name.as_deref(), Some("lab-cam"));
}
```

Or keep the `MockTransport` as its own named handle instead of constructing it
inline — then you can seed/inspect its state and arm faults directly on it. It's
`Clone`, and every clone shares one device state, so hand a clone to the client:

```rust
use std::sync::Arc;
use oxvif::OnvifClient;
use oxvif::mock::MockTransport;

#[tokio::test]
async fn standalone_transport_handle() {
    let mock = MockTransport::new();                 // an independent object

    // Drive the mock directly — no client needed:
    mock.device().modify(|s| s.hostname = "seeded-cam".into());      // seed state
    mock.inject_fault("GetProfiles", "ter:NotAuthorized", "denied"); // arm one error

    // Share it with a client (clone — both sides see the same state):
    let client = OnvifClient::new("http://mock").with_transport(Arc::new(mock.clone()));

    assert_eq!(
        client.get_hostname().await.unwrap().name.as_deref(),
        Some("seeded-cam"),
    );
    assert!(client.get_profiles("http://mock/media").await.is_err()); // consumes the fault

    // Inspect, off the handle, what the client changed:
    client.set_hostname("after").await.unwrap();
    assert_eq!(mock.device().read().hostname, "after");
}
```

**2. `MockServer` — a standalone server you connect to over real HTTP** (needs
the `mock-server` feature). Start it on its own port and point an *ordinary*
`OnvifClient` / `OnvifSession` at it — nothing is injected into the client, so
the real HTTP transport (and, optionally, WS-Security) is exercised end-to-end:

```rust
use oxvif::{OnvifSession, mock::MockServer};

#[tokio::test]
async fn standalone_server() -> Result<(), oxvif::OnvifError> {
    let server = MockServer::start().await.unwrap();   // ephemeral 127.0.0.1 port

    // A normal session talking to the mock over HTTP — no transport swap.
    let session = OnvifSession::builder(server.device_url()).build().await?;
    assert_eq!(session.get_device_info().await?.manufacturer, "oxvif-mock");

    // Arm an error for the next GetProfiles to test your error handling.
    server.inject_fault("GetProfiles", "ter:NotAuthorized", "denied");
    assert!(session.get_profiles().await.is_err());
    Ok(())
}   // server shuts down when dropped
```

Both default to **no authentication** (frictionless tests) — call `.with_auth()`
(`MockTransport`) / `.enforce_auth(true)` (`MockServer::builder()`) to exercise
WS-Security. State is in-memory; opt into persistence via `MockState::set_on_change`.

> **Full reference: [`docs/mock-server.md`](docs/mock-server.md).** What the mock
> answers for the routed operations, which are state-backed and which are static,
> the complete seeded fixture, worked request/response examples, the fault
> catalogue, and what it deliberately does not model. Essential reading if you
> drive it from a non-Rust ONVIF client.

### `oxvif::mock` API reference

**`MockTransport`** (`mock` feature) — in-process `Transport`; `Clone` + `Default`;
pass via `OnvifClient::with_transport(Arc::new(..))`:

| Method | Description |
|--------|-------------|
| `MockTransport::new()` | Default device, auth off |
| `MockTransport::with_state(MockState)` | Build from a seeded state |
| `.with_auth()` | Enforce WS-Security (builder-style, consumes `self`) |
| `.device() -> &MockState` | Seed / inspect device state |
| `.inject_fault(suffix, code, reason)` | Arm a single-shot SOAP Fault for the next matching action |
| `.clear_faults()` | Drop all queued faults |

**`MockServer`** (`mock-server` feature) — bound-port HTTP server; shuts down on drop:

| Method | Description |
|--------|-------------|
| `MockServer::start().await` | Start on an ephemeral port (auth off) → `io::Result<MockServer>` |
| `MockServer::builder()` | `.port(u16)` · `.initial_state(DeviceState)` · `.on_change(hook)` · `.enforce_auth(bool)` · `.start().await` |
| `.device_url()` / `.base_url()` / `.port()` | Connection info for `OnvifClient` / `OnvifSession` |
| `.device()` / `.inject_fault(..)` / `.clear_faults()` | Same as `MockTransport` |

HTTP extras: `GET /mock/snapshot.jpg`, `POST /admin/inject_fault?action=&code=&subcode=&reason=`, `POST /admin/clear_faults`.

**`MockState`** — shared device state (seed / assert / persist):

| Method | Description |
|--------|-------------|
| `MockState::new()` / `::with_state(DeviceState)` | Create |
| `.read()` | Read guard over `DeviceState`, for assertions |
| `.modify(\|s\| ..)` / `.modify_returning(\|s\| ..)` | Mutate the state |
| `.set_on_change(hook)` | Fire a callback after each mutation — the persistence seam |

`DeviceState` is `serde`-serializable for snapshot/restore; the library itself
never writes to disk.

#### The mock is a two-sensor camera

Since 0.15 the mock presents **two lenses**, not one — `VS_1` and `VS_2`, with
source configs `VSC_1`/`VSC_2`, encoder configs `VEC_1`…`VEC_4` (main + sub per
sensor), and four profiles. The numbers come from a real dual-sensor device.

The two sensors deliberately **disagree**: `VS_1` reaches 2592x1944 and offers
H.265 on Media2; `VS_2` stops at 1280x720 and offers H.264 only. That is what
makes the fixture worth having — a single-sensor mock answers every channel
identically, so it cannot tell a client that passes the configuration token
from one that drops it. Both look correct.

For the same reason the mock **faults** on a per-channel `Get…Options` with no
`ConfigurationToken` rather than answering for a default channel. Real devices
usually answer; this one refuses, because a token-less call is a client bug
that a permissive device hides.

The same applies to **Imaging**, where every operation is per-`VideoSourceToken`.
`VS_1` is a motorised lens reporting levels on 0–100; `VS_2` is fixed-focus on
0–255 and **faults** on `GetMoveOptions` / `Move` / `Stop`. So a client can be
tested against "this *channel* has no focus" rather than only "this device has
none".

### Standalone mock server (`cargo run`)

The `examples/mock_server` binary wraps `oxvif::mock::MockServer` with TOML file
persistence (state survives restarts) — handy for manual testing and OxDM:

```sh
# Terminal 1 — start the mock server (default port 18080); needs the feature
cargo run --example mock_server --features mock-server

# Terminal 2 — run any example against it (no credentials required)
ONVIF_URL=http://127.0.0.1:18080/onvif/device \
cargo run --example camera -- full-workflow
```

It serves `GET /mock/snapshot.jpg` (a test-pattern image) and persists Set
operations to `~/.oxvif/mock_device.toml`. The mock engine's unit tests run with
`cargo test --features mock-server`.

#### Using with OxDM

The mock server is designed to work with [OxDM](https://github.com/smiti1642/oxdm),
the Dioxus-based ONVIF Device Manager:

```sh
# Terminal 1 — start mock server
cd oxvif && cargo run --example mock_server --features mock-server

# Terminal 2 — start OxDM
cd oxdm && dx serve --platform desktop
```

In OxDM:
1. Click the **Manual** tab in the device list
2. Click **Add** and enter `127.0.0.1:18080` (auto-completes to full ONVIF URL)
3. No credentials needed for the mock server — leave empty
4. The device appears with snapshot thumbnails refreshing every 3 seconds
5. Settings tabs (Identification, Network, Time, Users, Maintenance) show
   live data from the mock server's stateful device service

Or copy `.env.example` to `.env` and set `ONVIF_URL=http://127.0.0.1:18080/onvif/device`
so examples pick it up automatically via `dotenvy`.

### Unit test transport mock

Implement the `Transport` trait to inject any response:

```rust
use oxvif::transport::{Transport, TransportError};
use async_trait::async_trait;
use std::sync::Arc;

struct MockTransport { xml: String }

#[async_trait]
impl Transport for MockTransport {
    async fn soap_post(&self, _url: &str, _action: &str, _body: String)
        -> Result<String, TransportError>
    {
        Ok(self.xml.clone())
    }
}

let client = OnvifClient::new("http://ignored")
    .with_transport(Arc::new(MockTransport { xml: MY_FIXTURE_XML.into() }));
```

```sh
cargo test
```

---

## Metamorph (`metamorph` / `metamorph-server` features)

*Metamorph* turns oxvif's mock device into a **shape-shifter**: clone a real
camera and replay it verbatim, put an ONVIF skin on a non-ONVIF device, or diff a
clone's response shapes against oxvif's own reference mock — all offline, no
hardware. `metamorph` is a superset of `mock` (it builds on the same responder
chain and `DeviceState`); everything here is opt-in and feature-gated, and
`metamorph-server` just adds `mock-server` on top to serve a clone over HTTP.

```toml
[dev-dependencies]
oxvif = { version = "0.19", features = ["metamorph"] }         # record / replay in-process
# oxvif = { version = "0.19", features = ["metamorph-server"] } # + serve the clone over real HTTP
```

### The shortest useful thing

Borrow a camera once, keep it forever. Three steps:

```rust
use std::sync::Arc;
use oxvif::OnvifClient;
use oxvif::metamorph::{FixtureStore, MetamorphTransport, record_standard_surface};

// 1. Clone it. This is the ONLY step that needs the camera.
let clone = record_standard_surface(
    "http://192.168.1.100/onvif/device_service",
    Some(("admin", "password")),
    "hikvision-ds2cd",
).await?;
clone.save("clones/hikvision-ds2cd")?;

// 2. Later, on any machine, with no camera anywhere:
let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let client = OnvifClient::new("http://replay")
    .with_transport(Arc::new(MetamorphTransport::new(store)));

// 3. The real camera's recorded answers, byte for byte.
let info = client.get_device_info().await?;

// And: will oxvif choke on this device?
let report = FixtureStore::load("clones/hikvision-ds2cd")?.verify_parsing().await;
for v in report.failures() {
    println!("cannot parse {}: {}", v.action, v.error.as_deref().unwrap_or(""));
}
```

Recordings scrub the supported WS-Security `Password`/`Nonce` fields, the body
`tt:Password` of `CreateUsers` / `SetUser`, and literal
URL `user:pass@` pairs. Canonical keys also strip URL pairs after entity decoding;
replay uses the same credential-free key. Loading legacy keys cleans them only
in memory; explicitly save to persist the cleanup. Only equivalent requests in
the same key bucket use the last stored entry. Review captures and older copies before sharing:
these targeted transforms do not detect arbitrary secrets in custom fields.

The store retains distinct requests even when their legacy keys collide. Replay
selects a unique scoped XML identity from the bucket; absent matches fall through
to synthetic. Exact raw recordings
remain replayable; nonidentical malformed XML, mixed content and unresolved
`xsi:type` are not treated as equivalent. Normal namespace aliases, decoded scalar
text and selected qualified SOAP-header ephemera are supported. This is not full
protocol validation and cannot recover recordings overwritten by older versions.
The JSON shape is unchanged, but older readers can collapse entries on downgrade.
Key-only `lookup` returns `None` for ambiguous buckets; use `lookup_request`.
See [recording storage and report migration](docs/replay-storage.md).

Or from the command line, no code at all:

```bash
# Clone a camera you have
cargo run --example metamorph_record --features metamorph -- \
    http://192.168.1.100/onvif/device_service admin password clones/mycam

# Serve the clone on a real port + print how it deviates from oxvif's reference mock
cargo run --example metamorph_serve --features metamorph-server -- clones/mycam

# No camera at all: put an ONVIF skin on one fixed RTSP stream
cargo run --example metamorph_adapter --features metamorph
```

### Which persona do I want?

| I want to… | Use | Needs a camera? |
|---|---|---|
| Test against *my* camera's real quirks, offline | `record_standard_surface` → `MetamorphTransport` | once, to clone |
| Let **other** tools drive the clone (OxDM, Frigate, ODM) | `MockServer::builder().replay(store)` | once, to clone |
| Know whether oxvif parses a device correctly | `store.verify_parsing()` | once, to clone |
| See *how* a device deviates from the spec-ideal | `store.diff_against_synthetic()` | once, to clone |
| Make a non-ONVIF device (RTSP-only) look like ONVIF | `DeviceAdapter` + `AdapterTransport` | **no** |

---

### Reference

Everything from here down is detail. The block above is enough to use it.

### Clone & replay (Persona B)

`record_standard_surface` drives a camera's standard read surface once and
returns a `FixtureStore` — the recorded SOAP exchanges keyed by the *canonical,
ephemera-masked request*, so `GetProfile(token=A)` and `(token=B)` stay distinct
while per-request nonce / MessageID / timestamps never fragment the key. Recorded
requests have supported WS-Security `Password`/`Nonce` fields and any body
`tt:Password` scrubbed, and both
envelopes have literal URL `user:pass@` pairs removed. Canonical projections also
strip decoded URL pairs. This is targeted redaction, not a guarantee that arbitrary
recorded device data or malformed XML contains no secrets.

```rust
use oxvif::metamorph::record_standard_surface;

// Clone the camera once — the device is needed only here.
let clone = record_standard_surface(
    "http://192.168.1.100/onvif/device_service",
    Some(("admin", "password")),   // None for an open device
    "hikvision-ds2cd",             // label for the store
).await?;
clone.save("clones/hikvision-ds2cd")?;   // → clones/hikvision-ds2cd/fixtures.json
```

`record_standard_surface` sweeps the **full non-destructive `Get*` surface**
(per-profile stream/snapshot URIs, encoder/source configs, OSD, audio, PTZ,
imaging, events, and Media2 when advertised). To capture only part of it — a
whole zone, or a single command to reproduce a model-specific quirk — use
`record_surface` with a `SurfaceSelection`; it returns a `SweepReport` telling
you which operations were recorded, which the device errored on, and which were
skipped for a missing prerequisite. Per-token operations declare their token
source via `SurfaceOp::requires()`, so a UI can render the surface as a
dependency tree and the driver auto-includes prerequisites:

```rust
use oxvif::metamorph::{SurfaceGroup, SurfaceSelection, record_surface};

// Just the media zone plus the single GetStreamUri command.
let selection = SurfaceSelection::from_groups(&[SurfaceGroup::Media]);
let (clone, report) = record_surface(
    "http://192.168.1.100/onvif/device_service",
    Some(("admin", "password")),
    "hikvision-ds2cd",
    &selection,
).await?;
for op in report.skipped() {
    eprintln!("skipped {}: {:?}", op.action_name(), report.outcome(op));
}
```

Replay it **in-process** by pointing an ordinary `OnvifClient` at a
`MetamorphTransport` — the client-drivable counterpart of `MockTransport`. Reads
reproduce the recorded device verbatim; writes fall through to synthetic
`DeviceState`, so `Set → Get` still round-trips. Profile creation and deletion,
Media bindings, and video source, encoder, audio encoder, metadata, OSD and mask
writes retire the recorded reads they affect only once the write commits, so a
refused write leaves the recording in place. Any other write retires its whole
operation family before it runs (coarse copy-on-write), and ack-only operations
retire nothing:

```rust
use std::sync::Arc;
use oxvif::OnvifClient;
use oxvif::metamorph::{FixtureStore, MetamorphTransport};

let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let client = OnvifClient::new("http://replay")
    .with_transport(Arc::new(MetamorphTransport::new(store)));

let info = client.get_device_info().await?;   // the real camera's recorded response
```

Before replay, `store.summary()` returns serializable `FixtureSummary` totals and
sorted per-Action `FixtureActionSummary` counts. Counts describe stored exchanges
after upserts, including retained collisions; `collision_buckets` counts ambiguous
Action/key buckets. `faults` counts parsed direct Body/Fault children using the
existing local-name SOAP parser, and `unreadable` counts XML/no-Body errors. Neither
is schema validation or a typed-operation success check. Transport failures are
absent from the store; consult `SweepReport` for recording outcomes. The summary
omits raw XML, keys, labels and Fault reasons, but preserves caller-supplied Action
strings, which should be reviewed before sharing. No network or disk writes occur.

Or serve the clone from a **real bound port — the "container"** (needs the
`metamorph-server` feature). `MockServer::builder().replay(store)` splices the
replay responder into the HTTP mock server, so *any* ONVIF client — oxdm, ONVIF
Device Manager, Frigate — or oxvif's own `HealthCheck` can drive the cloned
camera over the network:

```rust
use oxvif::metamorph::FixtureStore;
use oxvif::mock::MockServer;

let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let server = MockServer::builder().replay(store).start().await?;
println!("cloned camera at {}", server.device_url());
// point any HTTP ONVIF client here; the server shuts down when dropped.
```

To record with a session you already own instead of the one-shot helper, tap a
live transport with `RecordingTransport` and call `drive_standard_surface(&session)`,
which exposes just the standard read-surface op list.

### Quirk diff — how a clone deviates from the reference mock

`FixtureStore::diff_against_synthetic()` replays each recorded request through
oxvif's synthetic mock and diffs the two responses' **element-path sets**,
returning a serde-serialisable `QuirkReport`. Per drifting operation, an
`OperationQuirk` lists the element paths `only_in_clone` (an extra vendor element
oxvif's mock doesn't emit) and `only_in_synthetic` (a block the clone omits).

```rust
let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let report = store.diff_against_synthetic();
if report.is_empty() {
    println!("no structural drift vs the reference mock");
}
for q in &report.quirks {
    println!("{}: +{:?} -{:?}", q.action, q.only_in_clone, q.only_in_synthetic);
}
```

> **Scope.** This is a **structural** diff — *which element paths exist*, not
> their values (a different `Manufacturer` string is expected, not a quirk) — and
> the baseline is **oxvif's own reference mock, not the ONVIF WSDL/XSD schema.** A
> deviation means "the clone's shape differs from what oxvif emits/expects" (a
> useful proxy for whether oxvif will parse the device correctly), **not** a
> schema-conformance verdict. For a side-by-side view,
> `diff_details() -> Vec<OperationDiff>` renders each operation's baseline and
> clone responses as aligned, pretty-printed XML (instance values like IPs and
> tokens normalised) ready for a git-style line diff.

[![A quirk report grouped by service area, each operation showing added and removed element counts, above a note that operations the device declined with a SOAP Fault are correct device behaviour rather than a client problem](https://raw.githubusercontent.com/smiti1642/oxdm/main/docs/quirks.png)](https://github.com/smiti1642/oxdm)

[![A git-style side-by-side diff of one operation: oxvif's reference response on the left, the cloned camera's on the right, with word-level highlighting on the values that differ and extra vendor blocks the reference does not emit](https://raw.githubusercontent.com/smiti1642/oxdm/main/docs/quirks-diff.png)](https://github.com/smiti1642/oxdm)

<sub>What a `QuirkReport` looks like rendered — demonstrated in **[OxDM](https://github.com/smiti1642/oxdm)**. Top: the report grouped by service area. Bottom: `diff_details()` as a git-style side-by-side, oxvif's reference on the left and the cloned camera on the right. Note the `__MASKED__` tokens — the canonicaliser normalises instance values so the diff shows *shape* drift, and a saved clone carries no credential.</sub>

### Parse verification — will oxvif choke on this device

`FixtureStore::verify_parsing().await` runs oxvif's **own typed parser** over each
recorded response and returns a `ParseReport` of `ParseVerdict`s: `Parsed` (with
the extracted value as JSON), `Failed` (with the parser error), `Faulted` (the
device returned a SOAP Fault — it declined, which is correct behaviour, not an
oxvif problem), or `Unverified` (no parser wired — a write/event op the sweep
never records). This is the value / type-level check — it catches quirks the
structural diff is blind to, e.g. a device returning `<Width>1080p</Width>` where
oxvif expects an integer: same element path (no structural drift), but the parser
rejects it.

`failures()` means "oxvif choked" and deliberately **excludes** `Faulted`, as does
`all_parsed()`; use `faulted()` to list the operations the device declined. This
matters when sweeping with a restricted account, where otherwise every denied
operation would masquerade as an interop bug.

```rust
let store  = FixtureStore::load("clones/hikvision-ds2cd")?;
let report = store.verify_parsing().await;
for v in report.failures() {
    println!("oxvif cannot parse {}: {}", v.action, v.error.as_deref().unwrap_or(""));
}
```

The two diffs are **complementary, not either/or**. Parse verification is
oxvif-opinionated (the verdict: does it work?); the structural SOAP diff is
oxvif-independent wire truth (the evidence: what does the device actually send?).
Both carry the nonunique grouping key `(action, key_canon)`. Full reports from
the same unchanged store can be joined by insertion ordinal, not that pair alone;
filtered reports require separate correspondence. The parse verdict can be the
status badge and the side-by-side SOAP diff the drill-down.

Both reports serialise: `to_json()` / `to_json_pretty()` on either one. Save a
`QuirkReport` as a baseline and `report.diff(&baseline)` returns a `QuirkDiff` of
just what moved — `appeared`, `resolved`, and `changed` (still quirky, but the
deviating paths shifted). With a full sweep covering 52 operations, comparing two
reports by hand is not viable; "three things changed since the firmware update"
is. Output is order-deterministic, so a saved JSON baseline also diffs cleanly
with ordinary text tools.

For colliding groups, `QuirkDiff` retains rows as unmatched observations rather
than inventing a pairing. `resolved` then does not prove a defect was fixed, and
even identical ambiguous reports may produce a nonempty diff. See the
[report identity limits](docs/replay-storage.md#reports).

### Offline reference comparison

`compare_corpora` compares two frozen `FixtureCorpus` inputs without network
access. It is separate from structural quirk diff, `verify_parsing`, and CLI
`config.diff`. Pairing requires the exact full Action and proven bounded decoded
request identity; the canonical key is only a candidate hint. Distinct channel
tokens remain distinct, Media1/Media2 never merge, and duplicate candidates remain
`Ambiguous`, including duplicates present on only one side. Raw replay's exact
malformed-request escape hatch remains compatible but cannot prove comparability.
Comparison covers retained rows; it cannot infer failed/omitted reads or Actions
missing from both inputs. Use CorpusManifest regression for capture coverage.

Support is scoped to 16 exact Actions across Device, Media1/Media2, PTZ,
Analytics, Search and Replay.

| Projection | Selected values |
| --- | --- |
| DeviceInformation | Manufacturer, model, firmware, serial and hardware ID |
| Hostname | Name and DHCP selection |
| Profiles | Unique profile token, name and all modeled configuration/source token bindings |
| EncoderCore | Unique configuration token, name, encoding, resolution, optional bitrate and multicast destination |
| StreamUriScheme | RTSP or RTSPS. The URI authority, path, query and userinfo remain private/unexamined |
| OsdOptions / MaskOptions | Selected quotas, effects, position and geometry flags |
| AudioOutputOptions | Reported output tokens and signed level range |
| AnalyticsSupport | Rule, module, options and metadata capability flags |
| RecordingSummary / PtzSpaces | Recording count and counts of qualified PTZ spaces |

The response passes complete XML and a bounded `NsReader` guard for SOAP 1.2
identity and selected expanded names. Device, profiles and encoder projections
also reuse typed parse routing. Prefix aliases and namespace character references are supported;
wrong selected namespaces cannot become Equal through the local-name parser.
Required selected scalars and token bindings must be present and unambiguous;
this support policy can be stricter than Library compatibility parsing. QName-valued
`xsi:type` remains Unsupported. Encoder multicast destination is additionally
projected from namespace-checked address fields, including Media2's currently
unmodeled destination. Its type/address are retained without display normalization.

Search, pull-point and export lifecycles require ordered workflow evidence.
`compare_event_windows` compares concrete expanded topic identities,
PropertyOperation and relative time within two explicitly supplied observation
windows. Source, Key, Data and extension values remain unexamined.

`Equal` means only this declared projection. Profile fixed flags, other encoder
settings (such as quality, frame rate, GOP/profile and multicast port/TTL), vendor
extensions and other unexamined wire fields are listed explicitly. They are not
fully verified. Unique tokens align reordered lists; missing tokens are
Unparseable and duplicates are Ambiguous. This is not an independent schema or
device-conformance verdict, and same-parser comparison cannot establish one.

Default masks are empty. Firmware, semantic tokens and destination differences
remain visible. Explicit `ComparisonMask` fields such as `/name`,
`/firmware_version`, `/profiles/*/name` or
`/configurations/*/multicast_address` are action-scoped and recorded in output.
Semantic list/token identities cannot be masked; invalid masks fail explicitly.

```rust,no_run
use oxvif::metamorph::{ComparisonOptions, FixtureCorpus, compare_corpora};
# async fn compare() -> Result<(), Box<dyn std::error::Error>> {
let options = ComparisonOptions::default();
let left = FixtureCorpus::load("/private/oxvif-captures/reference", options.limits.input)?;
let right = FixtureCorpus::load("/private/oxvif-captures/candidate", options.limits.input)?;
let report = compare_corpora(&left, &right, &options).await?;
for row in &report.rows { println!("{:?}: {:?}", row.outcome, row.changed_fields); }
# Ok(()) }
```

Outcomes are Equal, Different, MissingLeft, MissingRight, Ambiguous, Unparseable,
Unsupported and DeviceFault. Rows retain input ordinals, controlled reasons,
projection, masks and changed/unexamined field paths. They do not copy request/
response bodies, selected device values or arbitrary Fault reasons. Action and
path metadata can still be private; review reports before sharing.

Defaults bound 1,024 request groups, 16,384 identity checks, 4,096 retained field
paths and 256 KiB compact JSON, in addition to CorpusLimits. Request identity is
limited to 2 MiB/depth 64/16,384 nodes. The response projection additionally caps
16,384 nodes/attributes, 256 namespace declarations, 256-byte names and 1,024-byte
raw namespace URI values; production XML bounds still apply. Refusal returns an explicit
error, never a truncated Equal. `compare_corpora_with_progress` counts completed
request groups; progress remains provisional until the final result.

Run `cargo run --features metamorph --example reference_compare -- <left_dir>
<right_dir>` for deterministic compact JSON and stderr progress. Exit 0 means
nonempty selected equality, 1 means different/missing requests, 2 means unresolved/
Fault/empty evidence, and 3 means usage/input/resource refusal. Loading preserves
on-disk duplicates; older stores cannot recover rows already overwritten.

### Frozen corpus regression

Use `record_surface_with_evidence` with a `SurfaceSelection` to retain all selected
profile/source requests in a param-aware store, the per-operation `SweepReport`,
and separate bounded `RecordingEvidence` for final transport failures. The existing
`record_surface_with_progress` return shape is unchanged. A sweep's `Failed` can
also mean a SOAP/parser/service failure; do not relabel it as a transport failure.
Evidence captures at most 512 transport failures and 4 MiB of Action/request data;
omitted or unavailable evidence is explicit. Request redaction remains targeted.

Freeze a `CorpusManifest` beside the capture: pseudonym, shareable vendor/model/
firmware, recording revision, provenance, permitted sharing scope, selected full
Actions, sweep observations, transport evidence, and one `ExpectedExchange` per
fixture ordinal. Each expectation supplies the exact frozen sanitized request
and reviewed JSON Pointer/value assertions, such as `/brightness: 45.0`. Keep
meaningful source/profile/configuration tokens. Do not generate expectations by
copying the parser's current result; independently review the selected values.

```rust,no_run
use oxvif::metamorph::{CorpusLimits, CorpusManifest, FixtureCorpus, verify_corpus};
# async fn check() -> Result<(), Box<dyn std::error::Error>> {
let limits = CorpusLimits::default();
let corpus = FixtureCorpus::load("/private/oxvif-captures/camera-a", limits)?;
let manifest = CorpusManifest::load("/private/oxvif-captures/camera-a/manifest.json", limits.file_bytes)?;
let report = verify_corpus(&corpus, &manifest).await?;
assert!(report.passed(), "inspect retained dispositions before accepting this corpus");
# Ok(()) }
```

`FixtureCorpus` preserves duplicate rows and ordinals; bounded loading defaults
to 32 MiB per file, 512 fixtures and 4 MiB per request/response. Existing
`FixtureStore::load` keeps its original upsert behavior. `verify_corpus` checks
complete Action/fixture coverage, exact request identity and explicit typed
values. Faulted, Failed, Unverified, missing assertions, incomplete sweep or
transport evidence prevent strict acceptance. `ParseReport::all_parsed()` is
insufficient. This is parser regression evidence, not independent conformance.

Run `cargo run --features metamorph --example corpus_regression -- <corpus_dir>
<manifest.json>` offline. It emits deterministic JSON and exits 0 for strict
acceptance, 1 for retained failure/incompleteness, 2 for invalid/missing/oversized
input. Missing explicitly selected captures fail. Keep raw captures and official
schemas outside the checkout; review targeted-redacted copies before sharing.
Real-device acceptance still needs separately supplied vendor/firmware captures.

### Progress — driving a real camera takes a while

A full sweep is 52 operations and more HTTP requests than that (per-token reads
run once per token), so a UI that just awaits it appears frozen. Each long call
has a `_with_progress` variant taking an `Fn(..) + Send + Sync` callback — usable
from an async UI by feeding a channel. The plain versions are unchanged.

```rust
use oxvif::metamorph::{SurfaceSelection, record_surface_with_progress};

let (clone, sweep) = record_surface_with_progress(
    "http://192.168.1.100/onvif/device_service",
    Some(("admin", "password")),
    "hikvision-ds2cd",
    &SurfaceSelection::all(),
    |p| println!("{}/{}  {}", p.done, p.total, p.op.action_name()),
)
.await?;
```

`SweepProgress::total` counts the **selected operations after prerequisite
expansion**, not HTTP requests — a per-token operation ticks once no matter how
many tokens the camera returns, and the request count cannot be known until the
list read answers. Every selected operation ticks exactly once, whether it ran or
was resolved as skipped. `verify_parsing_with_progress` and
`diff_against_synthetic_with_progress` report `FixtureProgress` over the recorded
fixtures the same way.

### Adapter / skin (Persona C)

Implement the `DeviceAdapter` trait to put an ONVIF skin on a **non-ONVIF**
device (e.g. an RTSP-only camera). Only `identity` and `stream_uri` are required
— enough for a standard NVR / Frigate to ingest it as an ONVIF camera; everything
else (profiles, capabilities, services) falls through to the synthetic mock.
`continuous_move` and `snapshot` are optional hooks that default to unsupported.

Typed hooks require an exact supported Action and matching qualified operation;
profile identities are decoded without trimming. Missing, duplicate, nested or
misrouted identity fields do not reach a typed hook. ContinuousMove accepts both
axis groups with finite coordinates and no explicit space or Timeout; the current
`PtzVector` cannot preserve omitted axes or those options. Other forms are offered
unchanged to `respond_raw`, then synthetic fallback. A raw adapter owns validation
of those requests. This is a typed API limit, not an ONVIF invalidity verdict.
Full StreamSetup/Protocol handling and physical effects are not validated here.

```rust
use std::sync::Arc;
use oxvif::OnvifClient;
use oxvif::metamorph::{AdapterTransport, DeviceAdapter, DeviceIdentity};

struct RtspCam { rtsp: String }

#[async_trait::async_trait]
impl DeviceAdapter for RtspCam {
    fn identity(&self) -> DeviceIdentity {
        DeviceIdentity {
            manufacturer: "Acme".into(),
            model: "RTSP-Skin".into(),
            firmware_version: "1.0".into(),
            serial_number: "SN-0001".into(),
            hardware_id: "HW-0001".into(),
        }
    }
    fn stream_uri(&self, _profile: &str) -> Option<String> {
        Some(self.rtsp.clone())
    }
}

let adapter = Arc::new(RtspCam {
    rtsp: "rtsp://192.168.1.77:554/Streaming/Channels/101".into(),
});
let client = OnvifClient::new("http://adapter")
    .with_transport(Arc::new(AdapterTransport::new(adapter)));

let info = client.get_device_info().await?;   // identity from the adapter
// GetStreamUri returns the real RTSP URL; profiles come from the synthetic scaffolding.
```

See `examples/metamorph_record.rs`, `metamorph_serve.rs`, and
`metamorph_adapter.rs` for runnable versions of each.

---

## Running the built-in examples

```sh
cp .env.example .env   # fill in ONVIF_URL, ONVIF_USERNAME, ONVIF_PASSWORD
```

```sh
cargo run --example camera -- full-workflow          # end-to-end: all implemented operations
cargo run --example camera -- session                # same workflow via OnvifSession API
cargo run --example camera -- device-info            # manufacturer, model, firmware
cargo run --example camera -- device-management      # hostname, NTP, GetServices
cargo run --example camera -- stream-uris            # tabular RTSP URI listing
cargo run --example camera -- snapshot-uris          # tabular HTTP snapshot URI listing
cargo run --example camera -- media-sync --profile Profile_1 # SetSynchronizationPoint on one profile (Media1)
cargo run --example camera -- media-sync-media2 --profile Profile_1 # the same request through Media2
cargo run --example camera -- system-datetime        # device clock and UTC offset
cargo run --example camera -- ptz-presets            # list all PTZ presets
cargo run --example camera -- ptz-status             # current pan/tilt/zoom position
cargo run --example camera -- ptz-config             # PTZ configurations and nodes
cargo run --example camera -- ptz-home               # go to / set PTZ home position
cargo run --example camera -- ptz-tours            # preset tours: list, options, create/modify/run/delete
cargo run --example camera -- ptz-aux              # PTZ vs Device SendAuxiliaryCommand, with discovery
cargo run --example camera -- service-capabilities # GetServiceCapabilities on all nine services
cargo run --example camera -- audio                  # audio sources and encoder configs
cargo run --example camera -- imaging-focus          # focus status, move options, move/stop
cargo run --example camera -- osd                    # on-screen display elements (list, create, delete)
cargo run --example camera -- video-config           # video sources, encoder configs (Media1)
cargo run --example camera -- video-config-media2    # H.265 encoder configs (Media2)
cargo run --example camera -- imaging                # brightness, contrast, exposure settings
cargo run --example camera -- events                 # subscribe, pull, renew, unsubscribe
cargo run --example camera -- event-stream           # continuous event stream via event_stream()
cargo run --example camera -- push-subscribe       # WS-BaseNotification push subscribe (listens on :8899, 60 s)
cargo run --example camera -- recording              # list recordings, search, get replay URI
cargo run --example camera -- recording-jobs         # recording jobs: list, create, set mode, delete
cargo run --example camera -- users                  # list, create, delete device user accounts
cargo run --example camera -- network-config         # interfaces, protocols, DNS, gateway
cargo run --example camera -- relay-outputs          # list relay outputs and trigger state change
cargo run --example camera -- storage                # list storage configurations (SD/NAS)
cargo run --example camera -- discovery-mode         # show and toggle WS-Discovery mode
cargo run --example camera -- discovery              # WS-Discovery UDP multicast probe
cargo run --example camera -- discovery-listen     # passively listen for Hello/Bye announcements (30 s)
cargo run --example camera -- error-handling         # typed error variant matching demo
cargo run --example camera -- healthcheck            # quick reachability + auth check
```

#### Direct device targeting with `--ip` and `--auth`

Instead of using a `.env` file, you can pass the device address and credentials
directly on the command line:

```sh
cargo run --example camera -- --ip 192.168.1.100 --auth admin/password device-info
cargo run --example camera -- --ip 192.168.1.100 healthcheck
```

To run without a real camera, start the mock server first — see
[Testing without a real camera](#testing-without-a-real-camera).

### Mock server

```sh
# Default port 18080; pass a port number to override (needs the feature)
cargo run --example mock_server --features mock-server
cargo run --example mock_server --features mock-server -- 19090

# Run the mock engine's unit tests
cargo test --features mock-server
```

### Conformance check (real devices)

```sh
# Validate the parsers against a list of real cameras; flags silent-parse gaps.
# The device-list file (pipe-delimited: name | url | user | pass) holds
# credentials — keep it out of version control.
cargo run --example conformance --features mock -- devices.txt
```

### Metamorph (clone / serve / skin)

```sh
# Clone a real camera's read surface into clones/<vendor-model>/fixtures.json
cargo run --example metamorph_record --features metamorph -- \
    http://192.168.1.100/onvif/device_service admin password clones/hikvision-ds2cd

# Serve the recorded clone from a bound port + print a structural quirk diff
cargo run --example metamorph_serve --features metamorph-server -- clones/hikvision-ds2cd

# Skin one fixed RTSP stream as an ONVIF device (Persona C template)
cargo run --example metamorph_adapter --features metamorph
```

---

## Project structure

```
src/
├── lib.rs               Public API surface and re-exports
├── client/
│   ├── mod.rs           OnvifClient — constructor and builder methods
│   ├── device.rs        Device service methods
│   ├── events.rs        Events service methods (incl. event_stream)
│   ├── imaging.rs       Imaging service methods
│   ├── media.rs         Media1 service methods
│   ├── media2.rs        Media2 service methods
│   ├── ptz.rs           PTZ service methods
│   └── recording.rs     Recording / Search / Replay service methods
├── session.rs           OnvifSession — convenience wrapper with cached service URLs
├── discovery.rs         WS-Discovery UDP multicast and unicast probes
├── error.rs             OnvifError unified error type
├── transport.rs         Transport trait + HttpTransport (reqwest + rustls)
├── fixtures.rs          CapturingTransport / FixtureTransport — record-and-replay test seam
├── redact.rs            Strip WS-Security digests and URL credentials before a recorder writes to disk
├── recording/           Owned, bounded recording workflows: search, timeline, export, download and replay
├── analytics.rs         Qualified Analytics and RuleEngine reads and metadata XML parsing
├── audio_configuration.rs  Service-qualified audio source, output and decoder configuration
├── events.rs            Qualified pull-point references and notification data
├── media_workflow.rs    Service-qualified read workflows over the native media codecs
├── overlays.rs          Media2 OSD and privacy masks on a selected video-source configuration
├── ptz_motion.rs        Typed PTZ movement and validation against reported configuration options
├── stream_probe.rs      Bounded RTSP 1.0 diagnostics for a stream URI returned by a camera (stream-probe feature)
├── soap/
│   ├── mod.rs
│   ├── envelope.rs      SOAP 1.2 envelope builder
│   ├── security.rs      WS-Security UsernameToken / PasswordDigest
│   ├── xml.rs           Namespace-stripping XML parser (XmlNode)
│   └── error.rs         SoapError
├── types/
│   ├── mod.rs           XML helper functions (xml_escape, xml_str, …)
│   ├── audio.rs         AudioSource, AudioEncoderConfiguration, AudioEncoding
│   ├── capabilities.rs  Capabilities, service sub-structs
│   ├── device.rs        DeviceInfo, NetworkInterfaceConfig, SystemDateTime, Hostname, NtpInfo, StorageConfiguration
│   ├── events.rs        PullPointSubscription, NotificationMessage, EventProperties
│   ├── imaging.rs       ImagingSettings, ImagingOptions, ImagingStatus
│   ├── media.rs         MediaProfile, MediaProfile2, StreamUri, SnapshotUri
│   ├── osd.rs           OsdConfiguration, OsdTextString, OsdColor, OsdOptions
│   ├── ptz.rs           PtzPreset, PtzStatus
│   ├── ptz_config.rs    PtzConfiguration, PtzConfigurationOptions, PtzNode, PtzSpeed
│   ├── recording.rs     RecordingItem, RecordingJob, RecordingJobConfiguration, RecordingJobState
│   └── video.rs         VideoSource, VideoEncoder configs and options
├── mock/                In-process mock ONVIF device (mock / mock-server features)
│   ├── mod.rs           Public surface — MockTransport, MockServer, MockState, DeviceState
│   ├── transport.rs     MockTransport — Transport impl, zero-network
│   ├── server.rs        MockServer — axum bound-port server (mock-server only)
│   ├── state.rs         Stateful DeviceState — Set persists, Get reflects
│   ├── dispatch.rs      SOAP action routing to per-service handlers
│   ├── services/        device / media / media2 / ptz / imaging / events / recording handlers
│   ├── auth.rs          Optional WS-Security enforcement
│   ├── fault_injection.rs  Single-shot SOAP Fault queue per action
│   ├── helpers.rs       SOAP envelope helpers
│   ├── snapshot.rs      Test-pattern JPEG generator (GET /mock/snapshot.jpg)
│   ├── font.rs          5×7 bitmap font used by the snapshot generator
│   └── xml_parse.rs     Request body tag extraction
├── health/              Read-only ONVIF health / conformance check (health feature)
│   ├── mod.rs           HealthCheck builder + HealthReport public surface
│   ├── checks.rs        Individual check implementations (connectivity, services, …)
│   └── report.rs        HealthReport / CheckResult / ReportDiff types (Serde + diff)
├── metamorph/           Metamorph personas (metamorph / metamorph-server features)
│   ├── mod.rs           Public surface — FixtureStore, MetamorphTransport, DeviceAdapter, QuirkReport
│   ├── fixture.rs       FixtureStore — param-aware recorded SOAP exchanges (fixtures.json)
│   ├── record.rs        RecordingTransport + record_standard_surface / drive_standard_surface
│   ├── replay.rs        MetamorphTransport / ReplayResponder — Persona B replay (copy-on-write)
│   ├── adapter.rs       DeviceAdapter / AdapterTransport — Persona C ONVIF skin
│   └── quirk.rs         diff_against_synthetic / diff_details — structural quirk diff
└── tests/
    ├── common.rs        shared test transports + SOAP fault / empty-body fixtures
    ├── client/          unit tests, one file per client service module
    │   ├── device_tests.rs, media_tests.rs, media2_tests.rs, ptz_tests.rs
    │   └── imaging_tests.rs, events_tests.rs, recording_tests.rs
    ├── session_tests.rs unit tests for OnvifSession builder and delegates
    └── types_tests.rs   XML parsing unit tests
examples/
├── camera.rs            Live camera integration examples (all commands)
├── mock_server/         Thin wrapper over oxvif::mock::MockServer with TOML persistence
│   └── main.rs          Entry point (--features mock-server)
├── healthcheck.rs       Scriptable health/conformance check + --json + --baseline (--features health)
├── record_fixtures.rs   Capture every SOAP exchange against a live device for replay (--features mock,health)
├── conformance.rs       Validate the parsers against a fleet of real cameras; flags silent-parse gaps (--features mock)
├── metamorph_record.rs  Clone a real camera into a param-aware fixtures.json (--features metamorph)
├── metamorph_serve.rs   Serve a recorded clone from a bound port + quirk diff (--features metamorph-server)
├── metamorph_adapter.rs Skin one fixed RTSP stream as an ONVIF device (--features metamorph)
├── probe_unicast.rs     One-shot unicast WS-Discovery probe to a specific host
├── odm_compat.rs        ODM compatibility integration test
└── write_workflow.rs    Write-operation workflow with embedded mock server
```

---

## Implemented ONVIF operations

**[OPERATIONS.md](OPERATIONS.md)** — per-service coverage tables for all eleven
services plus WS-Discovery. Split out of this file to keep it navigable; the
method signatures and usage examples for each operation are in the sections
above.

---

## Changelog

See [CHANGELOG.md](CHANGELOG.md) for version history.

## Contributing and security

See [CONTRIBUTING.md](CONTRIBUTING.md) for local gates and the mandatory
real-device redaction rules. Report vulnerabilities privately according to
[SECURITY.md](SECURITY.md), and follow the project
[code of conduct](CODE_OF_CONDUCT.md) in community spaces. Supported versions,
platforms, and compatibility-claim limits are defined in the
[support policy](docs/support.md).

---

## License

MIT — covers oxvif's own source code.

## Trademark & ONVIF

ONVIF® is a trademark of ONVIF, Inc. oxvif is an independent, community project
and is **not affiliated with, endorsed by, or certified by ONVIF**. The name
"ONVIF" is used here only descriptively, to identify the protocol oxvif speaks.
oxvif has not been through the ONVIF conformance program and makes no ONVIF
Profile conformance claim; the `health` / `conformance` features are unofficial
self-diagnostics, not the official ONVIF Device Test Tool. Interface references
under [`docs/`](docs/) are derived from the publicly published ONVIF WSDL/XSD
schemas for interoperability — see [`docs/README.md`](docs/README.md).
