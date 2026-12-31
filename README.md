# oxvif

**English** | [繁體中文](README_zh.md)

[![crates.io](https://img.shields.io/crates/v/oxvif.svg)](https://crates.io/crates/oxvif)
[![docs.rs](https://img.shields.io/docsrs/oxvif)](https://docs.rs/oxvif)
[![downloads](https://img.shields.io/crates/d/oxvif.svg)](https://crates.io/crates/oxvif)
[![license](https://img.shields.io/crates/l/oxvif.svg)](https://github.com/smiti1642/oxvif/blob/master/LICENSE)

Async Rust client library and command-line tooling for
[ONVIF](https://www.onvif.org/) IP cameras. oxvif covers discovery, device
management, Media1/Media2, PTZ, imaging, events, recording, search, replay,
health diagnostics, and camera-free testing.

## Why oxvif

- Async-first with `tokio` and `reqwest`.
- WS-Security `UsernameToken` and HTTP Digest authentication.
- WS-Discovery with fallible, interface-aware APIs.
- Event subscriptions that renew themselves, recover after an interruption and
  report what may have been missed.
- High-level `OnvifSession` URL caching or direct `OnvifClient` routing.
- Built-in stateful mock device and bound-port mock server.
- Metamorph tooling to clone, replay, and compare real camera behavior.
- Pure Rust XML parsing and no unsafe code.
- A read-only, human- and Agent-friendly `oxvif` CLI with deterministic JSON.

## Choose your interface

| Interface | Best for | Start here |
| --- | --- | --- |
| Rust library | Applications that need typed ONVIF access and full routing control. | [Quick start](#quick-start) |
| `oxvif` CLI | Operators, diagnostics, CI, Agents, and fleet inventory. | [CLI overview](#command-line-interface) |
| HTTP service | Backends and test suites that are not written in Rust. | [HTTP service guide](docs/http-service.md) |
| Mock device | Tests that need ONVIF behavior without camera hardware. | [Testing without a camera](#testing-without-a-camera) |

## Installation

**0.20.0** adds `oxvif serve`: a read-only HTTP/JSON service over your cameras,
for backends that are not written in Rust, with simulated cameras for test
suites in any language. A mock camera now has a settings page in the browser
and video over RTSP. No Rust API of the library changes; what the mock answers
differently is in the
[release notes](https://github.com/smiti1642/oxvif/blob/v0.20.0/docs/releases/0.20.0.md).

**0.19.0** makes upgrading from an older release easier: a migration guide
covering every source-breaking change since 0.9.0, error enums that later
releases can extend without breaking your `match`, discovery over a list of
addresses, and a quick start that works on cameras offering only Media2.
See the [release notes and upgrade guide](https://github.com/smiti1642/oxvif/blob/v0.19.0/docs/releases/0.19.0.md).

**0.18.0** adds managed event recovery and absolute-time
replay. The CLI adds one-shot `inspect`, event watch and shareable diagnostics.
See the [release notes and upgrade guide](https://github.com/smiti1642/oxvif/blob/v0.18.0/docs/releases/0.18.0.md).

**0.17.1** is a security-only dependency update based on 0.17.0.
See the [patch release notes](https://github.com/smiti1642/oxvif/blob/v0.17.1/docs/releases/0.17.1.md).

**0.17.0** adds guided CLI maintenance and stricter selected Mock contracts, with source-breaking
migration requirements. Read the [summary](https://github.com/smiti1642/oxvif/blob/v0.17.0/docs/releases/0.17.0.md)
or [full changelog and migration](https://github.com/smiti1642/oxvif/blob/v0.17.0/docs/releases/0.17.0-changelog.md).

Add the latest published oxvif to your application:

```sh
cargo add oxvif
cargo add tokio --features rt-multi-thread,macros
```

## Quick start

### `OnvifSession` — service discovery and URL caching

`OnvifSession` discovers and caches service URLs during construction.
`media_catalogue` reads profiles from Media2 when the device advertises it and
falls back to Media1 otherwise, so the same code works on both:

```rust
use oxvif::media_workflow::{MediaSelection, StreamRequest};
use oxvif::{OnvifError, OnvifSession};

#[tokio::main]
async fn main() -> Result<(), OnvifError> {
    let session = OnvifSession::builder(
        "http://192.168.1.100/onvif/device_service",
    )
    .with_credentials("admin", "password")
    .with_clock_sync()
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

### `OnvifClient` — direct service routing

Use `OnvifClient` when your application needs to supply every service URL:

```rust
use oxvif::{OnvifClient, OnvifError};

#[tokio::main]
async fn main() -> Result<(), OnvifError> {
    let client = OnvifClient::new(
        "http://192.168.1.100/onvif/device_service",
    )
    .with_credentials("admin", "password");

    let capabilities = client.get_capabilities().await?;
    let media_url = capabilities.media.url.unwrap();
    let profiles = client.get_profiles(&media_url).await?;
    let uri = client.get_stream_uri(&media_url, &profiles[0].token).await?;
    println!("RTSP: {}", uri.uri);
    Ok(())
}
```

The [complete library and feature guide](LIBRARY_GUIDE.md) covers
both interfaces, discovery, every service family, error handling, and advanced
features. The generated [Rust API documentation](https://docs.rs/oxvif) is the
authoritative method and type reference.

## Command-line interface

The `oxvif-cli` package installs `oxvif`, a human- and Agent-friendly diagnostic
tool. Its ONVIF operations are read-only; it can maintain local camera inventory,
save snapshots, export settings and compare them without changing the camera.

Install the CLI from crates.io:

```sh
cargo install oxvif-cli --locked
oxvif setup
oxvif manage
```

To query a camera without setup, use
`oxvif inspect 192.168.1.100 --username admin`.
Run `cargo run -p oxvif-cli -- manage` for the interactive workspace.
The guided workspace retains discovery results and per-camera state. It offers
search, saved/new filters, Vim-style navigation, a bottom status bar and
`?` settings/key-binding help. Agents use the same operations through versioned
JSON/JSONL without interactive prompts.

See the [CLI guide](docs/oxvif-cli.md) for installation and automation, and
[maintenance workflows](docs/cli-maintenance.md) for diagnosis, snapshots and
configuration comparison. Snapshots do not prove video playback; exported settings
are not restorable backups. APT/Homebrew staging is not official channel admission.

## Feature overview

| Area | Highlights | Detailed reference |
| --- | --- | --- |
| Discovery and device | WS-Discovery, capabilities, services, identity, time, network, users, and I/O. | [Guide](LIBRARY_GUIDE.md#ws-discovery) |
| Media | Media1/Media2 profiles, H.264/H.265, audio, stream/snapshot URIs, and video source modes. | [Guide](LIBRARY_GUIDE.md#media-service-media1-methods) |
| PTZ and imaging | Move/stop, presets, tours, home, status, exposure, focus, IR cut, and OSD. | [Guide](LIBRARY_GUIDE.md#ptz-methods) |
| Events | Pull-point subscriptions, renew/unsubscribe, and continuous event streams. | [Guide](LIBRARY_GUIDE.md#events-service-methods) |
| Recording | Recording/job management, time/scope search, and replay URIs. | [Guide](LIBRARY_GUIDE.md#recording-service-methods) |
| Diagnostics | Optional health checks, parse-coverage detection, and conformance tooling. | [Guide](LIBRARY_GUIDE.md#health-check-health-feature) |
| Test tooling | Stateful in-process mock, HTTP mock server, fault injection, clone, and replay. | [Mock reference](docs/mock-server.md) |

For the exact implemented surface, use the
[per-service operation tables](OPERATIONS.md). An operation absent from those
tables is not claimed as implemented.

## Testing without a camera

Enable `mock` to run client tests against an in-process stateful ONVIF device:

```toml
[dev-dependencies]
oxvif = { version = "0.20", features = ["mock"] }
```

```rust
use std::sync::Arc;
use oxvif::{mock::MockTransport, OnvifClient};

#[tokio::test]
async fn updates_a_mock_camera() {
    let client = OnvifClient::new("http://mock")
        .with_transport(Arc::new(MockTransport::new()));

    client.set_hostname("lab-cam").await.unwrap();
    let hostname = client.get_hostname().await.unwrap();
    assert_eq!(hostname.name.as_deref(), Some("lab-cam"));
}
```

Use `mock-server` for HTTP endpoints (loopback by default). Test suites that are
not written in Rust can run the CLI instead: `oxvif serve --mock` starts
[simulated cameras from a file](docs/mock-fleet.md), with opt-in LAN access and
basic shared WS-Discovery. See
the [mock device reference](docs/mock-server.md) for routing, state, supported
operations, fault injection, and limitations.

## Documentation

| Document | Purpose |
| --- | --- |
| [Library and feature guide](LIBRARY_GUIDE.md) | Detailed library usage, service methods, health checks, Mock, and Metamorph. |
| [Rust API documentation](https://docs.rs/oxvif) | Authoritative public types and method signatures. |
| [CLI guide](docs/oxvif-cli.md) | Installation, commands, security, fleet workflows, structured output, and exit codes. |
| [Implemented operations](OPERATIONS.md) | Exact per-service ONVIF coverage. |
| [Mock device reference](docs/mock-server.md) | Complete behavior and fidelity contract for the mock. |
| [Migration guide](docs/migration.md) | Every source-breaking change since 0.9.0, by API area, and what to write instead. |
| [Audio/metadata migration](docs/audio-metadata.md) | 0.17 Rust/JSON changes and mock limits. |
| [Support boundaries](docs/support.md) | Versioned platform, security, compatibility, and commercial-claim limits. |
| [Changelog](CHANGELOG.md) | Release history and current release changes. |

## Project status

oxvif is suitable for application development, diagnostics, interoperability
testing, and controlled pilots. ONVIF devices vary significantly by vendor and
firmware, so compatibility claims are evidence-based rather than inferred from
the protocol profile alone. Sanitized reports from additional real cameras are
welcome.

The CLI provides versioned JSON and JSONL output. See the
[0.20.0 release notes](https://github.com/smiti1642/oxvif/blob/v0.20.0/docs/releases/0.20.0.md)
for compatibility changes and platform checks, and the
[0.18.0 release notes](https://github.com/smiti1642/oxvif/blob/v0.18.0/docs/releases/0.18.0.md)
for the hardware coverage of the CLI's device commands.

## Contributing and security

Read [CONTRIBUTING.md](CONTRIBUTING.md) before submitting changes. Use the
[compatibility report](https://github.com/smiti1642/oxvif/blob/master/.github/ISSUE_TEMPLATE/compatibility.yml) for camera
results and follow its redaction checklist.

Please report security issues privately according to
[SECURITY.md](SECURITY.md), not through a public issue.

## License

MIT — see [LICENSE](LICENSE).

ONVIF is a trademark of ONVIF, Inc. This project is not affiliated with or
endorsed by ONVIF, Inc.

## Support

If oxvif saves you time, consider supporting its development.

[Buy me a coffee](https://buymeacoffee.com/smiti1642)
