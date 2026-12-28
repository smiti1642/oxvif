# Configurable Mock Fleet

[English](mock-fleet.md) | [繁體中文](mock-fleet_zh.md)

`oxvif serve --mock` runs multiple independent ONVIF test devices in one
foreground process, using one IPv4 address and different HTTP ports. The same
process offers them as HTTP/JSON; see the [HTTP service guide](http-service.md)
for that side. Each device also serves video over RTSP, at the address
`GetStreamUri` reports: a test picture, or a video file that the manifest names;
see [Video](mock-server.md#15-video-mock-server-only). It does not provide a
production security boundary.

Up to 0.19 this was the Rust example `mock_fleet_serve`. Its manifests still
work, with one difference: device IDs are registry IDs now, so uppercase letters
and dots are refused.

| Section | Contents |
| --- | --- |
| [Quick start](#quick-start) | Serve two cameras |
| [Configuration](#configuration) | Stable identities and initial state |
| [LAN discovery](#lan-discovery) | Explicit interface and exposure settings |
| [Lifecycle and limits](#lifecycle-and-limits) | Cleanup, persistence and protocol boundaries |
| [Validation](#validation) | Reproducible checks and remaining acceptance |
| [References](#references) | Implementation plan and protocol sources |

## Quick start

Write `lab.toml`:

```toml
schema_version = 1

[[devices]]
id = "front-door"
port = 18080

[[devices]]
id = "yard"
port = 18081
manufacturer = "Example"
model = "Dome 2"
```

Start the cameras. The token protects the HTTP/JSON side only; the
[service guide](http-service.md#quick-start) shows how to create it:

```sh
oxvif serve --mock lab.toml --token-file oxvif-token
```

The process validates the whole manifest before it opens a port, prints one ready
line and runs until Ctrl+C. By default only this machine can reach the cameras,
and discovery is off. In another terminal, for example:

```sh
oxvif device info --target http://127.0.0.1:18080/onvif/device --json --non-interactive
```

Stop the process before changing settings. The same manifest gives the same
identities after a restart.

To watch a camera in a player or a VMS, give it an RTSP port that stays the same
and, if you have one, a video file:

```toml
[[devices]]
id = "yard"
port = 18081
rtsp_port = 18554
video_file = "yard.mp4"
```

A player then opens `rtsp://127.0.0.1:18554/mock/stream/Profile_1`, which is the
address `GetStreamUri` reports. Without `video_file` it shows a moving test
picture. The settings page of the camera, at `http://127.0.0.1:18081/`, lists the
address of each profile and says what plays there.

## Configuration

A manifest has 1–256 devices; this is not a promise of VMS capacity. Only
`schema_version` and one `id` per device are required.

| Field | Meaning |
| --- | --- |
| Root `schema_version` | Required; currently `1` |
| Root `bind_ip` | Local IPv4 HTTP interface; default `127.0.0.1` |
| Root `advertise_ip` | Optional concrete local IPv4 address; required with wildcard binding |
| Root `discovery` | Default `false`; enable the shared responder explicitly |
| Root `discovery_interface` | Required when discovery is enabled; must match the advertised, non-loopback local address |
| Device `id` | Required and unique: lowercase letters, digits, `_` and `-`. The registry ID in the service and the initial hostname |
| Device `uuid` | Unique UUID used as the discovery endpoint identity; derived from `id` when omitted, so it stays the same |
| Device `port` | Unique HTTP port; omitted or `0` selects a free one |
| Device `name` | Name advertised through an encoded ONVIF name scope; default `id` |
| Device `manufacturer`, `model`, `serial_number` | Device-information identity; serial numbers must be unique. Defaults: `oxvif-mock`, `MockCamera`, `MOCK-` and the ID |
| Device `scopes` | Optional absolute scope URIs, advertised but not used for scope-filter matching |
| Device `state_file` | Optional existing `DeviceState` TOML; relative paths resolve from the manifest directory |
| Device `rtsp_port` | TCP port of the RTSP server of the device, which serves its video; no other `port` or `rtsp_port` of the manifest may have the same number. Omitted or `0` selects a free one, which is another one at each start |
| Device `video_file` | Optional MP4 or MOV file whose H.264 or H.265 video track plays in place of the test picture; relative paths resolve from the manifest directory. [Video](mock-server.md#15-video-mock-server-only) says which files play |

The manifest rejects unknown fields, invalid/duplicate identities and invalid
network combinations. Manifest and referenced state files are each limited to
4 MiB. A missing or malformed referenced file is an error, not a request to use
factory defaults. State files use the existing `DeviceState` parser. A
`video_file` has no such limit, because its pictures stay on disk until they are
sent. One that cannot be played stops the start, and the message names the file
and the reason. Several devices may play the same file.

Without `state_file`, factory state is used. With it, the ID replaces the
hostname, and identity fields and scopes replace those of the file only where the
manifest sets them. A `name` adds its scope. Input files are read-only: runtime
ONVIF writes change only that member's memory and are discarded on restart.

## LAN discovery

Use only an isolated, authorized test network. The cameras do **not enforce
authentication**, and exposing them also exposes their `/mock` control endpoints.
A warning is printed in this case. The process never changes firewall rules or
assigns host addresses.

Put these root settings **before the first `[[devices]]` table**. Replace the
documentation address with the IPv4 address already assigned to your test
interface:

```toml
schema_version = 1
bind_ip = "192.0.2.10"
advertise_ip = "192.0.2.10"
discovery = true
discovery_interface = "192.0.2.10"
```

One UDP 3702 listener advertises the ready HTTP members
with distinct UUIDs and their actual device URLs. The HTTP/JSON side stays on
loopback. A port conflict is fatal and
rolls back the fleet; it never terminates another process. The advertised IP must
be local and concrete. With a concrete bind address it must match that address;
`0.0.0.0` binding requires an explicit advertised address.

The responder supports basic, unscoped WS-Discovery Probe requests, including
namespace-qualified NetworkVideoTransmitter/Device type filters. **Nonempty Scopes
or explicit scope-matching attributes are declined.** If your VMS sends scoped
probes, it may discover nothing; test manual URL onboarding separately. A VMS
that identifies devices only by IP may also collapse this same-IP fleet.

## Lifecycle and limits

- All configuration is validated before startup. An HTTP bind or shared discovery
  startup failure shuts down already-created members and returns a nonzero exit.
- Ctrl+C stops discovery before awaiting HTTP shutdown. There is no hot reload,
  dynamic membership, automatic state write-back or process supervision.
- A test can reset the cameras, replace the state of one, inject faults and read
  the requests that arrived; see [Control from a test](http-service.md#control-from-a-test).
- Shared discovery bounds packet sizes to 16 KiB, sends separate member responses
  and suppresses recent duplicate probes. This is not full WS-Discovery conformance:
  no scope matching, Hello/Bye, Resolve or persisted boot counter is implemented.
- The existing `mock_server` persistence example and short-lived `mock_fleet`
  example retain their behavior. Standalone `MockServerBuilder::discoverable`
  remains best-effort, with legacy matching; it does not share listeners. Use
  `FleetBuilder::discoverable` for the shared, fail-closed startup path.
- Library callers can configure members with `FleetBuilder::member`, enumerate
  `Fleet::device_urls`, and await `Fleet::shutdown`. Default HTTP remains loopback.
- The command asks for no login, for ONVIF or for RTSP. A fleet built in Rust
  with `FleetBuilder::enforce_auth(true)` asks for one on both. No HTTP Digest
  for ONVIF requests, multi-brand Metamorph configuration, multiple-host-IP
  management or long-duration stability guarantee is provided.
  General Mock fidelity limits still apply; see the [Mock reference](mock-server.md).

## Validation

The recorded Windows batch of 0.17 completed with **1,316 passed, 0 failed and 6 ignored**
under all features; the default-feature batch completed with **1,204 passed,
0 failed and 6 ignored**. Ignored tests are skipped, not failed or passed. The
capacity test was run separately and passed; the other five were not executed
in this batch. See the [six-item breakdown](active/mock-fleet-basic-plan.md#ignored-tests)
for prerequisites and the two unverified documentation examples. These counts
do not establish native LAN multicast, VMS or cross-platform acceptance.

Focused configuration and lifecycle tests cover invalid inputs, no-clobber,
independent state, occupied HTTP/UDP rollback, exact shared-probe identities/URLs,
duplicate handling and cleanup. The optional capacity check is deliberately ignored
in normal test runs:

```sh
cargo test --features mock-server --lib configured_fleet_capacity_smoke -- --ignored --nocapture
```

This check starts 64, then 256 devices on Windows in the recorded local run, collects
distinct loopback-unicast announcements and performs 64/256 concurrent basic
device-information reads with deadlines. It does not measure native multicast,
VMS onboarding, streaming, sustained load or peak memory/CPU. See the
[implementation evidence](active/mock-fleet-basic-plan.md#local-evidence).

For manual acceptance, start with four devices on an authorized interface. Check
that your VMS lists four distinct identities, connects to all four URLs, retains
their identity after restart, and reconnects after Ctrl+C/restart. Only then try
64 or 256 while recording VMS connection counts, failures and host resources.
Native LAN/VMS and Linux/macOS acceptance remain separate from local unit tests.

## References

The bounded discovery implementation was reviewed against
[ONVIF Core §7.3](https://www.onvif.org/specs/core/ONVIF-Core-Specification.pdf) and
[WS-Discovery April 2005 §2.4, §5.3 and Appendix I](https://specs.xmlsoap.org/ws/2005/04/discovery/ws-discovery.pdf).
These references do not certify the simplified responder. The remaining scope
and lifecycle gaps above are intentional first-stage exclusions.
