# oxvif mock ONVIF device — reference

**English** | [繁體中文](mock-server_zh.md)

A complete reference for `oxvif::mock`: the in-process [`MockTransport`] and the
bound-port [`MockServer`]. It documents what the mock answers, what it stores,
what you can change, and — explicitly — what it does **not** model.

Every statement here is checked against the code it describes, and the source
symbol is named so you can verify it. Where a behaviour is a deliberate
simplification rather than a fidelity claim, it says so: **an undocumented
omission is a bug, a documented one is a design decision.**

- **Audience** — anyone driving the mock: oxvif's own tests, a downstream Rust
  crate, or a non-Rust ONVIF client (Frigate, ODM, gSOAP, a C++ conformance
  suite) pointed at the bound port.
- **Version** — 0.20.0; a mock camera has a settings page and video over
  RTSP, and `GetStreamUri` answers with an address on the mock. See the
  [release changes](https://github.com/smiti1642/oxvif/blob/v0.20.0/docs/releases/0.20.0.md#mock).
- **Feature flags** — `mock` for the transport, `mock-server` for the HTTP
  server. This crate has **no default features**; nothing below compiles
  without one of those two.

## Quick navigation

| Section | What it answers |
| --- | --- |
| [1. Quick start](#1-quick-start) | How do I run the in-process or HTTP mock? |
| [1.4. Networking limits](#14-local-endpoints-and-discovery-limitations) | Local HTTP endpoints versus WS-Discovery |
| [1.5. Video](#15-video-mock-server-only) | Where is the video of a profile, and what does it show? |
| [2. Request routing](#2-request-routing) | How are paths, service URLs, and namespaces dispatched? |
| [3. Envelope and namespace contract](#3-envelope-and-namespace-contract) | What SOAP/XML shape does the mock guarantee? |
| [4. Authentication](#4-authentication) | Which authentication behavior is modeled? |
| [5. State model](#5-state-model) | Which services share mutable state? |
| [6. Seeded fixture](#6-seeded-fixture) | What device, media, PTZ, audio, and recording data exists initially? |
| [6.2.1 Source configuration](#621-source-configuration-contract) | Which source settings and selectors are modeled? |
| [6.2.2 Encoder configuration](#622-encoder-configuration-contract) | Configuration, fractional rates and Media1 limits |
| [7. Operation reference](#7-operation-reference) | Which operations are stateful, static, or unsupported? |
| [8. Worked examples](#8-worked-examples) | What do representative requests and responses look like? |
| [9. Error model](#9-error-model) | Which SOAP fault shapes and codes are emitted? |
| [10. Fault injection](#10-fault-injection-and-control-endpoints) | How can tests force transport and protocol failures? |
| [11. Changing the device](#11-changing-the-device) | How can a test customize state and responders? |
| [12. Guarantees](#12-what-is-guaranteed-and-by-which-test) | Which tests enforce each fidelity claim? |
| [13. Known limitations](#13-known-limitations) | What is deliberately simplified or not implemented? |
| [13.5. Acknowledgment-only policy](#135-explicit-acknowledgment-only-policy) | How do I opt in to a receipt without pretending an effect occurred? |
| [14. Extending the mock](#14-extending-the-mock) | How should contributors add behavior safely? |

---

## 1. Quick start

### 1.1 In-process transport (`feature = "mock"`)

No sockets, no `axum`, no runtime beyond the one the client already uses. This
is the fast path and what oxvif's own unit tests use.

```rust
use std::sync::Arc;
use oxvif::{OnvifClient, mock::MockTransport};

let client = OnvifClient::new("http://mock")
    .with_transport(Arc::new(MockTransport::new()));
let info = client.get_device_info().await?;
assert_eq!(info.manufacturer, "oxvif-mock");
```

`MockTransport` is cheap to clone and clones share one device state and one
fault queue (`src/mock/transport.rs`).

### 1.2 Bound-port HTTP server (`feature = "mock-server"`)

A real TCP listener, for when a test — or another process, or a non-Rust
client — needs an actual endpoint.

```rust
use oxvif::mock::MockServer;

let server = MockServer::start().await?;          // ephemeral 127.0.0.1 port
let client = oxvif::OnvifClient::new(server.device_url());
```

The server runs on a background task and **shuts down when the `MockServer` is
dropped** — keep the binding alive for as long as you need it. `MockServer::start()`
binds `127.0.0.1:0`; use `MockServer::builder().port(8080)` for a fixed port
(`src/mock/server.rs`).

### 1.3 Builder options

| Method | Default | Effect |
|---|---|---|
| `.port(u16)` | `0` (ephemeral) | TCP port to bind. |
| `.rtsp_port(u16)` | `0` (ephemeral) | TCP port of the RTSP server that serves video; see [§1.5](#15-video-mock-server-only). |
| `.video_file(path)` | none (test picture) | Play the video track of an MP4 or MOV file as the stream of every profile; see [§1.5](#15-video-mock-server-only). |
| `.bind_ip(Ipv4Addr)` | `127.0.0.1` | HTTP interface; LAN access exposes test/control endpoints. |
| `.advertise_ip(Ipv4Addr)` | concrete bind address | Local address used in URLs; required for wildcard binding. |
| `.initial_state(DeviceState)` | factory defaults | Seed the whole device. |
| `.on_change(ChangeHook)` | none | Fired after every mutation — the seam for persistence. The server itself never touches the filesystem. |
| `.enforce_auth(bool)` | `false` | Require WS-Security `PasswordDigest` for ONVIF requests, and a Digest login for RTSP. |
| `.record_requests(bool)` | `false` | Keep the latest requests; see [§10.3](#103-recorded-requests). |
| `.discoverable(Vec<String>)` | off | Answer WS-Discovery `Probe` on UDP `3702` with the given scopes. |
| `.replay(FixtureStore)` | none | Serve a recorded camera clone (`metamorph` feature). |

`.discoverable()` is **best-effort**: if the `:3702` bind fails (port in use,
sandboxed CI) the HTTP server still starts, just undiscoverable. These standalone
servers do not share a listener. The separate `FleetBuilder::discoverable` path
uses a shared responder and treats discovery startup failure as fatal.

### 1.4 Local endpoints and discovery limitations

`MockServer` defaults to `127.0.0.1`; `.port(...)` or `.discoverable(...)` alone
does not change that address. Released builds since 0.17.0 provide explicit
`.bind_ip(...)` and `.advertise_ip(...)` settings. LAN access must be configured deliberately;
receiving a loopback URL on another computer does not make it reachable there.

- The `mock_server` example does **not** enable WS-Discovery. Connect a client on
  the same computer directly to the printed device URL. To run several instances,
  use distinct ports **and distinct `--config` state files**.
- `Fleet` creates independent HTTP servers and device states. Discovery is off
  unless `FleetBuilder::discoverable` is selected. Use `Fleet::device_urls()`
  for direct access and await `Fleet::shutdown()` for cleanup. The `mock_fleet`
  example queries five devices and exits; it is not a persistent discovery service.
- `DiscoveryResponder::spawn` advertises the supplied device; it does not create
  or expose an HTTP service. The caller is responsible for reachable XAddrs.
- Standalone Probe filtering matches type local names and ignores Scopes. The
  shared `DiscoveryResponder::spawn_many` path checks qualified types and declines
  scope filters; it does not implement full scope matching or Hello/Bye/Resolve.
  Automated responder tests cover loopback unicast, not native multicast/VMS acceptance.

For persistent configurable fleets, explicit LAN setup, startup rollback and
security limitations, see the [Mock Fleet guide](mock-fleet.md). `oxvif serve
--mock` leaves authentication unenforced and never rewrites configuration or
state files.

### 1.5 Video (`mock-server` only)

A `MockServer` also listens for RTSP, on a port of its own
(`MockServer::rtsp_port()`, set with `.rtsp_port(...)`). `GetStreamUri` of
Media1 and of Media2 gives each profile its address there:

```text
rtsp://127.0.0.1:<RTSP port>/mock/stream/<ProfileToken>
```

Any RTSP player opens it, and so does `oxvif::stream_probe`. What it shows is a
test picture: colour bars, the hostname, the name and token of the profile, the
size and rate, a clock in UTC, a counter of pictures and a marker that moves one
step a picture. So a viewer shows which stream it opened, and a frozen picture
or a delay can be seen.

The stream follows the video encoder configuration of its profile:

| Setting | Effect on the stream |
|---|---|
| `Resolution` | The size of the picture. When it changes while a stream plays, the stream goes on with new parameter sets and a key picture. |
| `FrameRateLimit` | Pictures a second, kept between 1 and 60. |
| `GovLength` | Pictures from one key picture to the next. |
| `Encoding` | **None.** The picture is always H.264, Constrained Baseline. The setting stays as it was written, and the picture says so: `set to H265, sent as H.264`. |
| `BitrateLimit`, `Quality`, `Profile` | None. |

A playing connection has its own picture and its own encoder, so it starts with
a key picture. The picture is plain areas and a little text, which is what
keeps it small without a real encoder: at the default 1920x1080, 25 pictures a
second and a key picture every 25, a stream is about 2 Mbit/s.

#### A video file in place of the test picture

`.video_file(path)` plays the video track of a file on every profile that has a
stream:

```rust
use oxvif::mock::MockServer;

let camera = MockServer::builder()
    .video_file("street.mp4")
    .start()
    .await?;
```

The `mock_server` example takes the same file as `--video <file>`.

The file is MP4 or MOV, and its first video track is H.264 (`avc1`, `avc3`) or
H.265 (`hvc1`, `hev1`). The track is sent as it is stored. Nothing is decoded or
encoded, so:

- Size, rate, bit rate, encoding and key pictures are those of the file. The
  video encoder configurations are not applied to it, and their answers do not
  change: `GetVideoEncoderConfiguration` still reports what was set. For a
  camera whose settings and stream agree, seed the encoder configurations to
  match the file.
- Every viewer gets the file from its start, and again from its start when it
  ends. The RTP timestamps go on across that point. `PLAY` after `PAUSE` starts
  the file again as well.
- Pictures are sent at the pace the file gives them, and each RTP timestamp says
  when its picture is shown. A file that stores pictures in another order than
  they are shown in (B pictures) plays as it should.
- The session description gives the parameter sets of the file, and the stream
  repeats them before every key picture.
- Sound and every other track are left out.

The file is read when the server starts, and `start()` fails with an error
that names the file and says why when it cannot be played. Its pictures are
read from it while streams play, so it has to stay where it is. A stream whose
next picture cannot be read ends, and `PLAY` for a file that is gone gets
`500 Internal Server Error`.

Not played:

- A fragmented file, which keeps its pictures in `moof` boxes. A copy with a
  tool such as ffmpeg (`ffmpeg -i in.mp4 -c copy out.mp4`) is not fragmented.
- Another encoding than H.264 or H.265. The error names the encoding of the
  track; such a file has to be encoded again first.
- An encrypted track.
- An index of more than 128 MiB, more than 4,194,304 pictures, or a picture of
  more than 16 MiB.

Edit lists are not applied: the track plays from its first key picture to its
last picture.

An H.264 file was decoded by VLC from a mock camera with every picture equal
to the picture in the file. H.265 is checked against the RTP format (RFC 7798)
by the tests and has not been played by a decoder.

#### Transport, reports and login

A player says in its `SETUP` how the video is to reach it:

| `Transport` of the request | What the server does |
|---|---|
| `RTP/AVP/TCP;unicast;interleaved=0-1` | Sends RTP on the RTSP connection, on the two channels the player names. |
| `RTP/AVP;unicast;client_port=5000-5001` | Sends RTP in UDP datagrams to the first port and its reports to the second. The answer names the two ports of the server (`server_port`): an even one for RTP and the one above it for reports. |

Datagrams go to the address the RTSP connection comes from. A `destination` in
the request is not used, so a stream cannot be sent to a machine that did not
ask for it.

Beside the video a stream reports on itself (RTCP): a sender report with the
first picture, and one every five seconds after it. A report gives the time of
day of an RTP timestamp, which is what a player or a recorder places the
pictures in time with, and counts the packets and bytes sent so far. Over TCP
the reports come on the second channel.

A stream on the RTSP connection ends when the connection does. A stream over
UDP also ends when the server hears nothing from the player for 60 seconds:
no RTSP request, and no report from it (RTCP) on the second port. The `Session`
header of the `SETUP` answer says so: `timeout=60`.

With `.enforce_auth(true)` the RTSP server asks for a login as well. It is HTTP
Digest (MD5), with the name and password of any user of the camera: the users
`GetUsers` lists and `CreateUsers`, `SetUser` and `DeleteUsers` change. Every
request but `OPTIONS` needs it. A request without one gets `401 Unauthorized`
and the challenge. Most players take the login from the address:

```text
rtsp://admin:admin@127.0.0.1:<RTSP port>/mock/stream/Profile_1
```

Basic is refused. As for ONVIF requests, the level of the user is not looked
at.

On one machine VLC played the test picture at 1920x1080 over UDP for 75
seconds and received every picture, and it logged in with an address like the
one above. Nothing was measured across a network.

#### What the RTSP server does not do

- No stream to a group of receivers (multicast), no secure RTP (`RTP/SAVP`),
  and no RTSP inside HTTP. A `SETUP` that asks for a transport that is not
  served gets `461 Unsupported Transport`.
- Over UDP a picture is sent at once. A key picture of the test picture at
  1920x1080 is about 150 datagrams, and a network that drops some of them
  spoils the picture until the next key picture. TCP has no such loss.
- The reports of a player are not read. That one arrived keeps a stream over
  UDP going, and nothing else follows from it.
- The Digest challenge offers no `qop`, and its nonce lasts as long as the
  connection.
- Video only: no audio, metadata or backchannel.
- A profile without a video encoder configuration has no stream. `GetStreamUri`
  faults with `ter:IncompleteConfiguration` and RTSP answers `404`. For the
  test picture a size H.264 cannot carry gets `404` as well: zero, odd, or more
  than 36,864 macroblocks.
- A camera clone (`.replay(...)`) replays the recorded `GetStreamUri` answer,
  which names the recorded camera and not this server.
- [`MockTransport`](#11-in-process-transport-feature--mock) has no server. It
  answers `rtsp://127.0.0.1:554/mock/stream/<ProfileToken>`, where nothing
  listens.

---

## 2. Request routing

### 2.1 The URL path is not used for routing

Every `POST` to any path is handled by one axum route, `/{*path}`
(`src/mock/server.rs`). Dispatch keys **entirely on the SOAP action**, which
SOAP 1.2 carries in the `Content-Type` header:

```
Content-Type: application/soap+xml; charset=utf-8; action="http://www.onvif.org/ver10/device/wsdl/GetHostname"
```

`http_binding::action` (`src/mock/http_binding.rs`) splits that out. Consequences worth knowing:

- Posting a Media action to `/onvif/device` works. The mock will not object.
- **A missing `action` parameter reaches the router as an empty action and
  yields the "Not implemented" fault** (`s:Receiver`, HTTP 500), not a 404 and
  not a hint about the path. A supplied `action` that is not an absolute URI is
  refused before dispatch with HTTP 400 and a fixed plain-text body (§9.1).
- The service URLs the mock advertises (below) are cosmetic — they exist so a
  client that follows `GetCapabilities` behaves realistically.

### 2.2 Advertised service URLs

`GetCapabilities` and `GetServices` return these, relative to the server's base
(`src/mock/services/device.rs`). Events is advertised only by `GetCapabilities`
(`GetServices` has no Events entry), and Media2 only by `GetServices`.
Analytics is advertised by both:

| Service | XAddr |
|---|---|
| Device | `{base}/onvif/device` |
| DeviceIO | `{base}/onvif/deviceio` |
| Media (1) | `{base}/onvif/media` |
| Media2 | `{base}/onvif/media2` |
| PTZ | `{base}/onvif/ptz` |
| Imaging | `{base}/onvif/imaging` |
| Events | `{base}/onvif/events` |
| Recording | `{base}/onvif/recording` |
| Search | `{base}/onvif/search` |
| Replay | `{base}/onvif/replay` |
| Analytics | `{base}/onvif/analytics` |

### 2.3 Namespace → dispatcher

`dispatch()` in `src/mock/dispatch.rs` selects a sub-dispatcher by action
namespace, **not** by the operation name — ten services share the operation
name `GetServiceCapabilities`, which is the whole reason:

Synthetic dispatch now matches the complete supported Action URI, including
the Events port segment. The abbreviated prefixes below are an overview, not
substring-matching rules. Wrong hosts, inserted path segments, changed schemes
and cross-port aliases are rejected. Existing client Actions do not change.
HB1 validates HTTP representation headers; broader endpoint binding and replay invalidation remain separate hardening tasks;
fault/auth/replay/custom responders retain precedence. Operation/body identity is
now checked at the common synthetic boundary described below.

| Action prefix | Dispatcher | Operations |
|---|---|---|
| `…/ver10/device/wsdl/` | `dispatch_device` | 38 |
| `…/ver10/deviceio/wsdl/` | `dispatch_device_io` | 1 |
| `…/ver10/media/wsdl/` | `dispatch_media` | 48 |
| `…/ver20/media/wsdl/` | `dispatch_media2` | 43 |
| `…/ver20/ptz/wsdl/` | `dispatch_ptz` | 27 |
| `…/ver20/imaging/wsdl/` | `dispatch_imaging` | 8 |
| Exact ONVIF Events / OASIS WSN port paths | `dispatch_events` | 9 |
| `…/ver10/recording/wsdl/` | `dispatch_recording` | 14 |
| `…/ver10/search/wsdl/` | `dispatch_search` | 10 |
| `…/ver10/replay/wsdl/` | `dispatch_replay` | 2 |
| `…/ver20/analytics/wsdl/` | `dispatch_analytics` | 5 |

The dispatcher handles **205 Actions**, including Media2 OSD and privacy masks
and Search `GetSearchState`. The `deviceio` Action prefix follows the spelling
in `deviceio.wsdl`, and its elements are in `…/ver10/deviceIO/wsdl`.

Events is doubly irregular: its action URIs carry a
portType segment *and* a `Request` suffix, so its operation names are
`GetServiceCapabilitiesRequest`, `PullMessagesRequest`, and so on.

An action that matches no arm returns:

```xml
<s:Fault>
  <s:Code><s:Value>s:Receiver</s:Value></s:Code>
  <s:Reason><s:Text xml:lang="en">Not implemented: {action}</s:Text></s:Reason>
</s:Fault>
```

…and logs `[WARN] unhandled action:` to stderr.

---

## 3. Envelope and namespace contract

### Synthetic request boundary

The HTTP SOAP endpoint accepts valid UTF-8 bytes only. Invalid sequences receive
HTTP 400 with `s:Sender` / `mock:RequestPolicy` and reason
`Mock HTTP request body must be valid UTF-8.` before fault injection, authentication,
replay or mutation. No replacement-character repair is performed; correctly
encoded Unicode, including U+FFFD itself, remains allowed. This is a project
transport policy, not support for every XML charset or complete HTTP binding.

Requests that reach synthetic dispatch are parsed once into a bounded,
namespace-aware tree. The operation namespace/local name must match the resolved
Action, including on static reads. SOAP envelopes require one Body after an
optional Header, one operation, and whitespace-only container text; Header decoys
cannot substitute for a Body operation. The migrated DeleteProfile handlers borrow
that tree rather than parsing it again.

Direct harnesses must send an identified operation, not an empty string or bare
field fragments. For example, `<GetHostname xmlns="http://www.onvif.org/ver10/device/wsdl"/>`
remains accepted as a standalone operation by the shared engine; actual clients
should send SOAP 1.2 envelopes. This retained standalone support is not acceptance
of the HTTP SOAP binding.

Malformed XML, namespace failures, operation mismatch and container shape failures
now use structured generic faults. Wrong SOAP Envelope versions use
`s:VersionMismatch`. Existing operation-specific faults retain their own migration
status. Synthetic XML is limited to 2 MiB of UTF-8 text, depth 64 and 16,384 nodes;
these are mock parser limits, not camera capacity. Resource refusals use
`mock:RequestLimit`, and unsupported DTDs use `mock:RequestPolicy`, both bound to
`urn:oxvif:mock:error`. These reasons contain no request text. HTTP may reject a
request before this engine; HB1's header/status/encoding policy is described in §9.1.

This is not runtime XSD validation or complete field validation. Full WS-Security,
must-understand/encoding policy, remaining handler readers and replay effects still
need their own migration. Explicit fault/auth/raw/replay responders retain their
precedence. Metamorph comparisons use the stricter synthetic baseline without
rewriting stored request/response bytes.

### Response envelopes

Every response is a SOAP 1.2 envelope built by `helpers::soap`:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"
            xmlns:tt="http://www.onvif.org/ver10/schema"
            {service namespace}>
  <s:Body>…</s:Body>
</s:Envelope>
```

`xmlns:s` and `xmlns:tt` are always present; each handler adds its own service
namespace. Two rules are now **mechanically checked across the inventoried routes**
(`src/mock/dispatch.rs`):

| Guard | Rule |
|---|---|
| `no_response_declares_an_attribute_twice` | No repeated attribute name in the envelope start-tag (XML 1.0 §3.1). |
| `every_response_binds_the_prefixes_it_uses` | Every element prefix used is declared somewhere in the document. |

**Both existed as real defects until 0.15.0**, and neither could fail a test
here: oxvif's `find_response` matches on *local* name and quick-xml enforces
neither rule, so the entire suite was green against XML a conforming parser
rejects. They were found by feeding captured responses to a strict parser.
If you consume the mock from gSOAP, `lxml`, or anything else namespace-strict,
this is the section that matters to you.

Namespace prefixes the mock emits, and their bindings (`helpers::namespace_for`):

| Prefix | Namespace |
|---|---|
| `tt` | `http://www.onvif.org/ver10/schema` |
| `tds` | `http://www.onvif.org/ver10/device/wsdl` |
| `trt` | `http://www.onvif.org/ver10/media/wsdl` |
| `tr2` | `http://www.onvif.org/ver20/media/wsdl` |
| `tptz` | `http://www.onvif.org/ver20/ptz/wsdl` |
| `timg` | `http://www.onvif.org/ver20/imaging/wsdl` |
| `trc` | `http://www.onvif.org/ver10/recording/wsdl` |
| `tse` | `http://www.onvif.org/ver10/search/wsdl` |
| `trp` | `http://www.onvif.org/ver10/replay/wsdl` |
| `tev` | `http://www.onvif.org/ver10/events/wsdl` |
| `wsnt` | `http://docs.oasis-open.org/wsn/b-2` |
| `tns1` | `http://www.onvif.org/ver10/topics` (declared on the element, in event topic sets) |

---

### 3.1 0.17 request hardening

Media1 and Media2 `DeleteProfile` now read the required token from the identified
operation's direct child in the correct service namespace. XML text is decoded
once without trimming the token. Nested decoys, duplicate fields, incorrect
operation/namespace, unbound prefixes, DTDs and malformed documents are refused
before state changes. Both a complete SOAP 1.2 envelope and a namespace-qualified
operation document are accepted; unbound-prefix test fragments are not.

This migrated parser accepts at most 2 MiB of UTF-8 input, 64 element levels and
16,384 elements, including the envelope. These are mock resource limits, not
ONVIF protocol limits. Failures return `env:Sender` with an
`InvalidRequest-DELETEPROFILE` reason. Missing/empty tokens now use this error
rather than the old `ter:InvalidArgs` response.

This was the first scoped migration. The candidate also migrates authentication,
selected profile/PTZ identities and the source/encoder/audio/metadata families
described below. Other handlers still use legacy field extractors. This is not
full XSD validation or complete mock conformance.
See the [hardening plan](active/mock-fidelity-hardening-plan.md).

---

## 4. Authentication

Off by default, so a credential-less client works immediately. Enable with
`MockTransport::with_auth()` or `MockServerBuilder::enforce_auth(true)`. The
second makes the RTSP server ask for a login too, in its own way:
[§1.5](#15-video-mock-server-only).

When on, the mock validates WS-Security **`PasswordDigest`**
(`src/mock/auth.rs`) — the same `Base64(SHA1(nonce + created + password))`
construction a real device uses.

Credential lookup is scoped to one qualified SOAP 1.2 Header/Security/UsernameToken
path. Required credential fields are unique direct scalars, decoded once; username
and Created whitespace is preserved. Password must declare the full PasswordDigest
Type. Nonce EncodingType may be omitted or declare Base64Binary, and its decoded
bytes must be nonempty. Base64 lexical whitespace is ignored only for decoding.
Duplicate/nested fields, foreign or Body credentials, unsupported recipient roles
and malformed/bounded XML cannot authenticate. Only the absent or explicit SOAP
ultimateReceiver role is supported. Plain missing-credential diagnostics retain
`Missing Username`; other diagnostic reasons are static and do not echo credentials.

Authentication now also checks Created freshness and decoded nonce reuse.
Exact UTC second timestamps must be within 300 seconds past / 60 seconds future,
inclusive. Outer XML whitespace is ignored for time validation only; the digest
still hashes the original decoded Created text. Fractional/offset timestamps
are outside this mock policy. Nonces are nonempty and at most 256 decoded bytes;
each state retains at most 4096, shared across users and transport clones.
Entries remain through both creation+300 and admission+300 seconds. Live entries
are never evicted for capacity; a full cache refuses. A last-accepted clock floor
prevents wall-clock rollback from reopening evicted freshness intervals.

Digest, freshness, reuse and capacity failures leave the cache unchanged and
do not invoke device hooks. Successful authentication consumes the nonce even if
service validation then refuses. Disabled auth and the exact clock-query exemption
do not consume nonces. Restart clears the private volatile cache. Tests replaying
literal tokens must now generate a fresh nonce and current timestamp per success.

This is an authentication test double, not production access control. User-level
authorization, PasswordText and full WS-Security processing remain unmodeled.
Raw/replay responses do not bypass an enabled auth gate; fault injection still
precedes it and does not consume a nonce. The existing HTTP body limit may return `413` before
SOAP authentication runs. Public Fault classification and auth-off defaults are unchanged.

- **Seeded credentials**: `admin` / `admin` (Administrator) and
  `operator` / `operator` (Operator).
- **One action is exempt**: `GetSystemDateAndTime`. The ONVIF spec requires it
  to answer unauthenticated, because a client needs the device clock to build
  a valid digest in the first place.
- HTTP Digest is **not** implemented for ONVIF requests. A client configured
  for HTTP Digest only will fail against the mock even with correct
  credentials. The RTSP server is the one place that uses Digest.

---

## 5. State model

`DeviceState` (`src/mock/state.rs`) is a flat serde struct — 35 fields: 32
persisted, 3 runtime-only. `MockState` wraps it in a lock exposing
`read()`, `modify()`, `modify_returning()`, `replace()` and `set_on_change()`.
`replace()` acts like a restart: it also ends subscriptions, searches and exports.

Every persisted field carries `#[serde(default = …)]`, so a partial JSON
snapshot loads and the rest falls back to the factory fixture.

| Field | Type | Seeded | Written by |
|---|---|---|---|
| `info` | `DeviceInfo` | yes | — (read-only) |
| `hostname` | `String` | `"mock-camera"` | `SetHostname` |
| `hostname_from_dhcp` | `bool` | `false` | `SetHostname` |
| `users` | `Vec<MockUser>` | 2 | `CreateUsers`, `DeleteUsers`, `SetUser` |
| `scopes` | `Vec<String>` | yes | `SetScopes` |
| `timezone` | `String` | yes | `SetSystemDateAndTime` |
| `daylight_savings` | `bool` | `false` | `SetSystemDateAndTime` |
| `dns` | `DnsState` | yes | `SetDNS` |
| `ntp` | `NtpState` | yes | `SetNTP` |
| `gateway_ipv4` | `Vec<String>` | yes | `SetNetworkDefaultGateway` |
| `discovery_mode` | `String` | `"Discoverable"` | `SetDiscoveryMode` |
| `imaging_sources` | `Vec<ImagingState>` | 2 | `SetImagingSettings`, `Move`, `Stop` |
| `ptz` | `PtzState` | 2 channels, **keyed by PTZ node token** | 12 PTZ operations |
| `ptz_nodes` | `Vec<PtzNodeEntry>` | 2 | — (read-only) |
| `ptz_configs` | `Vec<PtzConfigEntry>` | 2 | `SetConfiguration` |
| `interface` | `NetworkInterfaceState` | yes | `SetNetworkInterfaces` |
| `protocols` | `Vec<NetworkProtocolState>` | yes | `SetNetworkProtocols` |
| `osd` | `OsdState` | yes | `CreateOSD`, `SetOSD`, `DeleteOSD` |
| `profiles` | `ProfilesState` | 4 | profile create/delete, config add/remove |
| `recording` | `RecordingState` | 2 recordings, 2 jobs | 8 Recording operations |
| `video_sources` | `Vec<VideoSourceEntry>` | 2 | — (read-only) |
| `video_source_configs` | `Vec<VideoSourceConfigEntry>` | 2 | `SetVideoSourceConfiguration` (both services) |
| `video_encoders` | `Vec<VideoEncoderState>` | 4 | `SetVideoEncoderConfiguration` (both services) |
| `relay_outputs` | `Vec<RelayOutputState>` | 2 | `SetRelayOutputState`, `SetRelayOutputSettings` |
| `digital_inputs` | `Vec<DigitalInputState>` | 2 | REST simulator only |
| `storage` | `Vec<StorageEntry>` | 3 | `SetStorageConfiguration` |
| `audio_sources` | `Vec<AudioSourceEntry>` | 2 | — (read-only) |
| `audio_source_configs` | `Vec<AudioSourceConfigEntry>` | 2 | `SetAudioSourceConfiguration` (both services) |
| `audio_encoders` | `Vec<AudioEncoderEntry>` | 2 | `SetAudioEncoderConfiguration` (both services) |
| `audio_outputs` | `Vec<AudioOutputEntry>` | 2 | `SetAudioOutputConfiguration` (both services) |
| `audio_decoders` | `Vec<AudioDecoderEntry>` | 2 | `SetAudioDecoderConfiguration` (both services; name only) |
| `metadata` | `Vec<MetadataEntry>` | 2 | `SetMetadataConfiguration` |
| `event_seq` | `u64` | runtime | Aggregate synthetic-event count; wrapping, independent of subscription counters |
| `event_filter` | `Option<Vec<String>>` | runtime | Legacy source-compatible field; live filters belong to subscriptions |
| `pending_io_events` | `Vec<PendingIoEvent>` | runtime | REST simulator |

The last three are `#[serde(skip)]` — per-instance, never persisted.

### 5.1 Media1 and Media2 share one state

Both profile-creation operations require one direct scalar `Name`. Names are
stored as decoded text and escaped once in profile responses, including names
seeded through `MockState`; do not pre-escape them. Empty names and significant
whitespace survive in state and raw XML (the public client DOM still trims text).
Shared escaping represents CR/LF/tab data as character references, preserving
their decoded values rather than letting XML normalization change them. This is
also used by client requests and the structured Fault serializer; bytewise raw
fixtures containing those data characters use the new reference spelling.
Missing, duplicate or nested names are refused before allocation without a state
notification. This does not complete nested-configuration,
attribute, length, capacity or whole-operation validation.
Existing persisted snapshots are not automatically decoded: an entity-looking
name may be intentional literal text. Review names created by older mock versions
and correct their fixture values explicitly if they contain accidental XML spelling.

Media1 CreateProfile's optional Token, GetProfile's ProfileToken and all six
Media binding entry points now read unique, direct qualified scalar identities.
Both profile views escape the token attribute once, preserving meaningful
whitespace. Duplicate or nested identity fields fault before mutation. Seed and
persist profile tokens as literal strings, not pre-escaped XML; older snapshots
are not automatically renamed or decoded. An explicitly empty Create token or
read selector returns `s:Sender` / `mock:RequestPolicy` before mutation; omit the
Create token to allocate one. Nonempty whitespace remains significant. An
unfiltered profile read containing an empty seeded token returns `s:Receiver` /
`mock:RequestPolicy`; valid profiles can still be selected individually. Repair
such snapshot entries explicitly. These are mock limits, not a claim that ONVIF
prohibits every empty string. Raw/replay overrides retain their precedence.
Full field policy remains incomplete. Selected configuration and adapter paths
are described below; recording-key collision handling is documented in §9.1.

Media1 `GetProfiles`/`GetProfile` and Media2 `GetProfiles` capture profiles and all
configuration catalogues under one read lock before rendering. A response cannot
join profile bindings from one revision with catalogues from another. Independent
requests can still observe different revisions; this is not a multi-call transaction.

They are two views of one device. Any operation present in both dispatchers
reads and writes the same `DeviceState`; only the rendering differs (both
inline whole configurations, but Media1 lists them as siblings of `Name` where
Media2 groups them under `<tr2:Configurations>`, and two of the types differ).
This said *"Media2 emits token references"* until 0.15 — see §8.3.
`tests/mock_media1_media2_agree.rs`
is the standing guard, and the audit records two shipped bugs from getting
this wrong.

---

## 6. Seeded fixture

The factory device is a **two-sensor camera**. That is deliberate: a
single-channel fixture cannot distinguish a handler that honours a token from
one that ignores it, so every per-channel answer would look correct.

**The seed values disagree on purpose.** Where two entries could plausibly
carry the same value, they do not.

### 6.1 Identity

| Field | Value |
|---|---|
| Manufacturer | `oxvif-mock` |
| Model | `MockCam-1080p` |
| Firmware | `1.0.0` |
| Serial | `MOCK-0001` |
| Hardware ID | `1.0` |

### 6.2 Video chain

| Sensor | Source config | Encoder configs | Native resolution |
|---|---|---|---|
| `VS_1` | `VSC_1` (`VSConfig1`) | `VEC_1` `MainStream` 1920×1080, `VEC_2` `SubStream` 704×480 | 2592×1944 |
| `VS_2` | `VSC_2` (`VSConfig2`) | `VEC_3` `MainStream2` 1280×720, `VEC_4` | 1280×720 |

`VEC_1` advertises six resolutions up to 2592×1944; `VEC_3`'s list tops out at
1280×720. **Only `VS_1` advertises H.265.** An assertion that reads a
resolution list or an encoding set therefore fails if the handler answers for
the wrong channel.

### 6.2.1 Source configuration contract

**Since 0.17:** both Media services require a complete modeled source configuration
and validate its scoped fields before one atomic commit. Name and identity text are
decoded and escaped once. UseCount and ViewMode are read-only; callers cannot change
the stored reference count. Media1 ForcePersistence must be a valid boolean; storage
remains in-memory with the existing optional caller-owned persistence hook.

Only zero-origin crops are modeled. Nonzero x/y, invalid numbers and unknown source
references are refused. Positive dimensions larger than the selected sensor are
clamped; readback returns the committed dimensions. Nonempty extensions/other
unmodeled settings refuse explicitly instead of being discarded. Unknown configuration
or profile references use Sender/InvalidArgVal/NoConfig or NoProfile; unassignable
settings use ConfigModify. Structural errors retain the generic request Fault policy.

Source options use physical sensor dimensions, so cropping does not shrink the options.
An omitted configuration selector returns conservative generic ranges and available
sources; ProfileToken is validated. Media2 list requests support ConfigurationToken
and ProfileToken. The mock permits source reassignment for all profiles and does not
model physical encoder-routing conflicts. Built-in replay preserves recordings on
refusal and retires dependent source/profile/options reads only after a commit.
See [VS1 evidence and limits](done/mock-fidelity-video-source.md).

### 6.2.2 Encoder configuration contract

**Since 0.17:** both Media services validate a complete, namespace-scoped encoder
candidate before one atomic commit. Refusal preserves every field, change hooks
and built-in replay. Name/token text is decoded and escaped once; UseCount is
read-only. Partial raw request fixtures must supply required configuration fields.
Media1 also requires a boolean ForcePersistence; persistence remains in memory
with the optional caller-owned hook.

Configuration selectors return the matching encoder or Sender/InvalidArgVal/NoConfig.
Profile selectors validate existence; the explicit all-profile logical compatibility
model returns compatible catalogues, not just the currently bound configuration.
Omitted options selectors return the device-wide union, not a default channel or
a promise that every encoder accepts every value. Query the actual configuration
before writing. Explicit empty, duplicate, nested and foreign fields are rejected.

Options and writes share per-encoder resolution/codec/rate limits. JPEG/H264 are
modeled on both sensors; H265 is available through Media2 for VS_1 only. Quality
is clamped to 0–10 and valid signed out-of-range bitrate to the advertised range.
Present rates are adapted deterministically to the nearest advertised value
(ties select the lower rate); zero adapts to 1. Shared rates use f32 and include
12.5 and, on VS_1, 29.97. Omitted RateControl retains stored rate/bitrate, including
on codec changes; callers should provide it to reconcile new codec limits.

Media1 encoder/profile views containing H265 or fractional rates return a
top-level Receiver / mock:RequestPolicy Fault without altering shared state.
Invalid seeded numeric values also refuse rendering. Ordinary integer JSON rates
remain readable; negative/nonfinite rates cannot be persisted. Unaffected individual
encoders remain readable. See the [rate migration](media2-frame-rate.md).

No streaming is performed. Media1 accepts only the unchanged interval 1,
zero multicast address/port, TTL 1, AutoStart false and zero session timeout.
Unsupported multicast, signing or constant-bitrate effects refuse explicitly.
Media2 GetVideoEncoderInstances requires a **source configuration** token:
the defaults return totals 4 for VSC_1 and 2 for VSC_2, with codec-specific limits.
These are synthetic capacity bounds, not usage counters or hardware performance.
Imported source catalogues above the eight-profile model limit refuse this view.
Source commits retire capacity recordings; profile commits retire profile-scoped
encoder options; encoder commits retire dependent encoder/profile reads.
See [VE1 scope and evidence](done/mock-fidelity-video-encoder.md).

### 6.3 Profiles

Supported configuration bindings validate the complete request before writing
any slot under a shared lock. A refused request preserves state and does not
notify; a successful multi-entry Media2 request notifies once, including an
idempotent removal. This does not imply complete configuration-conflict modeling.

Generated profile identities skip occupied tokens; explicit duplicate checks and
insertion share one write lock. Rejected duplicates preserve state and skip the
change hook. The persisted counter is a wrapping search hint, not a guarantee
against reusing historically deleted tokens. Creation now enforces the advertised
limit of eight profiles. Larger imported fixtures remain readable/deletable, but
creation refuses until below the limit; no imported profile is silently removed.

Media2 creation applies initial configurations atomically. AddConfiguration can
update Name without bindings; omission preserves the name. `All` is ignored on
create/add and clears all modeled slots on remove. Identical repeated references
are idempotent; different references for one slot are refused. Supported kinds are
VideoSource, VideoEncoder, AudioSource, AudioEncoder and PTZ; unsupported kinds
remain explicit refusals. A rejected plan does not rename, allocate or change counts.
Touched configuration `UseCount` fields are recomputed from committed references
in the same lock, including deletion. Unrelated arbitrary seed counts are preserved.
Full physical configuration compatibility and field validation remain under review;
see the [assembly batch](done/mock-fidelity-profile-assembly.md).

| Token | Name | Fixed | Source cfg | Encoder cfg | PTZ cfg | Audio cfg |
|---|---|---|---|---|---|---|
| `Profile_1` | `mainStream` | yes | `VSC_1` | `VEC_1` | `PTZConfig_1` | `ASC_1` + `AEC_1` |
| `Profile_2` | `subStream` | no | `VSC_1` | `VEC_2` | `PTZConfig_1` | *(none)* |
| `Profile_3` | `mainStream2` | yes | `VSC_2` | `VEC_3` | `PTZConfig_2` | *(none)* |
| `Profile_4` | `subStream2` | no | `VSC_2` | `VEC_4` | *(none)* | *(none)* |

`fixed="true"` profiles refuse deletion (`ter:DeletionOfFixedProfile`).
The flag does not make their configuration bindings immutable: supported
Add/Remove configuration operations may still change them. This existing behavior
is intentional, not an acknowledgment-only stub or a mock-only exception.

`Profile_4` binds no PTZ configuration on purpose: it is the fixture for a
profile that is **not PTZ-capable**, and every PTZ operation on it faults.

### 6.4 PTZ — two heads, one per lens

**A profile does not own a head.** It reaches one through a PTZ configuration:

```
ProfileToken → ProfileEntry.ptz_config_token → PtzConfigEntry.node_token → PtzChannel
```

So the main and the sub stream of one lens are **one** head, which is what a
camera does. Until 0.15 `PtzState` was keyed by *profile*, and moving
`Profile_1` left `Profile_2` reporting its old position.

| Node | Reached by | Spaces | Home | Fixed home | Max presets | Aux |
|---|---|---|---|---|---|---|
| `PTZNode_1` | `Profile_1`, `Profile_2` (lens 1) | all 8 | yes | no | 100 | 2 |
| `PTZNode_2` | `Profile_3` (lens 2) | **zoom only** (4) | no | yes | 8 | 0 |

| Node | Position (pan, tilt, zoom) | Presets | Tours |
|---|---|---|---|
| `PTZNode_1` | 0.0, 0.0, 0.0 | `Home`, `Door` | 1 |
| `PTZNode_2` | 0.0, 0.0, 0.80 | `Lobby`, `Dock`, `Roof` | 0 |

`PTZNode_2` declares **no pan/tilt space at all**, so `AbsoluteMove`,
`RelativeMove` and `ContinuousMove` on `Profile_3` are refused if the request
carries a `<tt:PanTilt>` element — even `x="0" y="0"`, because the question is
whether the vector is present. Its presets therefore carry zero pan and tilt;
they differ from each other, and from lens 1's, in **zoom**.

> **This makes lens 2 unreachable through oxvif's move API.**
> `ptz_absolute_move`, `ptz_relative_move` and `ptz_continuous_move` always emit
> a `<tt:PanTilt>` element. Use `GotoPreset` to position a zoom-only head. That
> is a gap in the *client* against real zoom-only hardware, not a mock quirk —
> `docs/done/ptz-wiring-plan-2026-07.md` §3.5.

### 6.4.1 PTZ configurations

| Token | Node | UseCount | Default spaces | DefaultPTZSpeed | PanTiltLimits | ZoomLimits | Timeout | Options |
|---|---|---|---|---|---|---|---|---|
| `PTZConfig_1` | `PTZNode_1` | 2 | all 6 | 0.5 / 0.5 / 0.5 | ±0.9 × ±0.7 | 0.0–1.0 | `PT10S` | `PT1S`–`PT60S` |
| `PTZConfig_2` | `PTZNode_2` | 1 | the 3 zoom ones | *(absent)* | *(absent)* | 0.1–0.95 | `PT30S` | `PT5S`–`PT30S` |

**The absences are load-bearing.** An `Option` field is only observable as
`None`-versus-`Some` if some fixture exercises each arm; `CLAUDE.md`'s batch
mutation for `Option` parse helpers has nothing to redden otherwise.

The absolute pan/tilt space element is spelled
`DefaultAbsolutePantTiltPositionSpace` — `Pant`, double `t`. That is ONVIF's own
typo in `onvif.xsd` and it is normative.

### 6.4.2 Audio — one catalogue, two shapes

Two of everything that can be addressed by a token, disagreeing on every value
an assertion reads.

| Source | Channels | | Source config | Name | UseCount | Reads |
|---|---|---|---|---|---|---|
| `AudioSrc_1` | 1 | | `ASC_1` | `AudioSourceConfig1` | 1 | `AudioSrc_1` |
| `AudioSrc_2` | 2 | | `ASC_2` | `AudioSourceConfig2` | 0 | `AudioSrc_2` |

| Encoder | Encoding | Bitrate | SampleRate | Multicast | SessionTimeout | Options |
|---|---|---|---|---|---|---|
| `AEC_1` | `G711` | 64 | 8 | `239.0.0.5:40002` ttl 5 | `PT60S` | 1 row: G711 |
| `AEC_2` | `AAC` | 128 | 48 | `239.0.0.6:40006` ttl 3 | `PT30S` | 2 rows: AAC, G726 |

Plus two audio outputs, `AOC_1` (`AudioOut_1`, level 50) and `AOC_2`
(`AudioOut_2`, level 20), and two decoders, `ADC_1` and `ADC_2`. Each family had
one entry until Media1 gained its reads after 0.18.0, and one entry cannot show
whether a handler reads the token it was given.

**`Multicast` and `SessionTimeout` are on both encoders on purpose.** Both are
*required* members of `tt:AudioEncoderConfiguration`, so a conformant Media1
device always sends them, and this mock is the conformant device.

`Profile_1` is the only profile with audio (§6.3). Every profile was unbound
while the family was a string literal, so both renderers emitted nothing and
agreed perfectly.

**0.17 audio/metadata:** the table above uses Media1 codec names. Media2 renders
PCMU / MP4A-LATM; G726 uses the ONVIF name with a bitrate-selected variant.
Complete candidates must match per-configuration options before an atomic write.
Selectors are scoped; absent references fault. UseCount and AutoStart are readonly,
and omitted Media2 multicast preserves shared settings. No RTP is produced.
See [audio/metadata migration and limits](audio-metadata.md).

### 6.5 The two option shapes

`GetAudioEncoderConfigurationOptions` nests **differently on the two services**,
and the mock had it backwards on both:

```text
Media1  Response/Options   tt:AudioEncoderConfigurationOptions   ← a wrapper
                /Options   tt:AudioEncoderConfigurationOption    ← repeated, the entry
Media2  Response/Options   tt:AudioEncoder2ConfigurationOptions  ← repeated, IS the entry
```

Media1's response was flat (Media2's shape) and Media2's was wrapped (Media1's).
`AudioEncoderConfigurationOptions::from_xml` read only the flat one, so Media1
agreed with the parser and with no real device, and Media2 agreed with neither.
Both nesting defects were fixed in 0.15; the parser reads either. AM1 additionally
fixes Items cardinality: the mock emits one integer per element and the client
reads every repeated item, retaining compatibility with old whitespace lists.

**That makes a client-level test unable to tell the shapes apart**, which is why
`audio_options_use_media1_nesting_on_the_wire` and its Media2 twin assert raw
bytes. Same reason as the PTZ `Pant` spelling test, and found the same way — by
a perturbation that came back green.

### 6.6 Storage

| Token | Type | LocalPath | StorageUri | User |
|---|---|---|---|---|
| `SD_01` | `LocalStorage` | `/mnt/sd` | — | — |
| `NAS_01` | `NFS` | `/mnt/nas` | `nfs://192.168.1.50/records` | `recorder` |
| `CIFS_01` | `CIFS` | — | `smb://192.168.1.60/cam` | — |

Each optional field is present on some entries and absent on others, so an
assertion on any one of them can fail on its own.

### 6.7 Metadata (Media2)

| Token | Name | Analytics | PTZ status / position | Multicast | Pan/tilt · zoom status supported |
|---|---|---|---|---|---|
| `MetaConf_1` | `MetadataConfig` | true | false / true | `239.0.1.10:40010` | true · false |
| `MetaConf_2` | `MetadataMinimal` | false | true / false | *(no group)* | false · true |

`tt:MetadataConfiguration/Multicast` is **required**, so both configurations
send the block. The 0.17 factory `MetaConf_2` explicitly uses 0.0.0.0,
port 0 and TTL 1. Both entries report readonly AutoStart false and PT60S.
The last column is `Options/PTZStatusFilterOptions`, answered per token by
`GetMetadataConfigurationOptions`.

### 6.8 Recording

| Recording | Tracks | Bounds | Status |
|---|---|---|---|
| `Rec_001` | `VIDEO001` (Video) | 2026-01-01 → 2026-04-01 | `Stopped` |
| `Rec_002` | *(none)* | 2026-05-01 → 2026-06-01 | `Recording` |

| Job | Recording | Mode |
|---|---|---|
| `Job_001` | `Rec_001` | `Active` |
| `Job_002` | `Rec_002` | `Idle` |

### 6.9 I/O

`RelayOutput_1` (Bistable, idle closed), `RelayOutput_2` (Monostable, `PT1S`,
idle open); `DigitalInput_1` (idle closed), `DigitalInput_2` (idle open).

### 6.10 Users

`admin` / `admin` (Administrator), `operator` / `operator` (Operator).

---

## 7. Operation reference

**Legend** — ● state-backed (reads or writes `DeviceState`) · ○ static fixture
(same answer every time) · **T** answers per token, and the seeded fixture
makes two tokens disagree.

### 7.1 Device — 38 operations

| Operation | | Notes |
|---|---|---|
| `GetServiceCapabilities` | ○ | |
| `GetCapabilities`, `GetServices` | ○ | Emit the base URL. |
| `GetDeviceInformation` | ● | |
| `GetSystemDateAndTime` | ● | Clock is the **real current time**, all six components. |
| `SetSystemDateAndTime` | ● | Writes timezone + DST. |
| `GetHostname` / `SetHostname` | ● | |
| `GetNTP` / `SetNTP` | ● | |
| `GetDNS` / `SetDNS` | ● | |
| `GetScopes` / `SetScopes` | ● | |
| `GetUsers`, `CreateUsers`, `DeleteUsers`, `SetUser` | ● | |
| `GetNetworkInterfaces` / `SetNetworkInterfaces` | ● | Writes `Enabled`, `FromDHCP`, `Address`, `PrefixLength`, `MTU`. |
| `GetNetworkProtocols` / `SetNetworkProtocols` | ● | |
| `GetNetworkDefaultGateway` / `SetNetworkDefaultGateway` | ● | |
| `GetDiscoveryMode` / `SetDiscoveryMode` | ● | Only `Discoverable` / `NonDiscoverable` accepted. |
| `GetRelayOutputs`, `SetRelayOutputState`, `SetRelayOutputSettings` | ● | See §13 on `SetRelayOutputState`. Device-service operations even though DeviceIO binds them too — `deviceio.wsdl` types their messages with the `tds:` elements. |
| `GetStorageConfigurations` / `SetStorageConfiguration` | ● | Unknown token faults; token-less Set creates. |
| `GetSystemLog`, `GetSystemUris` | ○ | Static read fixtures. |
| `SendAuxiliaryCommand`, `StartFirmwareUpgrade`, `StartSystemRestore`, `SystemReboot` | — | Refuse by default; individual receipt-only opt-ins (§13.5), no command/maintenance effects. |
| `SetSystemFactoryDefault` | — | Refuses by default; explicit receipt-only opt-in, no reset (§13.5). |

### 7.1a DeviceIO — 1 operation

Answered at `{base}/onvif/deviceio`, advertised by both `GetCapabilities`
(`Capabilities/Extension/DeviceIO`) and `GetServices`. The action segment is
lowercase `deviceio`; the elements are in `…/ver10/deviceIO/wsdl`. Shares one
`DeviceState` with §7.1 — `dispatch_device_io` reaches the same
`services/device.rs` renderer.

| Operation | | Notes |
|---|---|---|
| `GetDigitalInputs` | ● | Driven by the REST simulator. Was answered at the device endpoint in `tds:` until 0.15.0. |

### 7.2 Media1 — 48 operations

| Operation | | Notes |
|---|---|---|
| `GetProfiles`, `GetProfile`, `CreateProfile`, `DeleteProfile` | ● | |
| `GetVideoSources`, `GetVideoSourceConfigurations` | ● | |
| `GetVideoSourceConfiguration` / `SetVideoSourceConfiguration` | ● **T** | Shared writer with Media2. |
| `GetVideoSourceConfigurationOptions` | ● **T** | |
| `GetVideoEncoderConfigurations`, `GetVideoEncoderConfiguration`, `SetVideoEncoderConfiguration` | ● **T** | |
| `GetVideoEncoderConfigurationOptions` | ● **T** | Nested `Extension` shape — see §13. |
| `GetCompatibleVideoEncoderConfigurations` | ● | Requires an existing profile; answers the whole encoder catalogue, as Media2's profile-scoped `GetVideoEncoderConfigurations` does. |
| `AddVideoEncoderConfiguration`, `RemoveVideoEncoderConfiguration`, `AddVideoSourceConfiguration`, `RemoveVideoSourceConfiguration` | ● | Profile bindings, visible to Media2. |
| `GetOSD`, `GetOSDs`, `SetOSD`, `CreateOSD`, `DeleteOSD` | ● **T** | |
| `GetStreamUri` | ● **T** | The address of the profile's video on the RTSP server ([§1.5](#15-video-mock-server-only)), the same as Media2 gives. An unknown profile faults with `ter:NoProfile`, one without a video encoder with `ter:IncompleteConfiguration`. |
| `GetSnapshotUri` | ○ | One canned URI for every profile. |
| `GetAudioSources`, `GetAudioSourceConfigurations`, `GetAudioEncoderConfigurations`, `GetAudioOutputConfigurations`, `GetAudioDecoderConfigurations` | ● | Whole-catalogue reads. |
| `GetAudioSourceConfiguration`, `GetAudioOutputConfiguration`, `GetAudioDecoderConfiguration` | ● **T** | Per configuration, rendering the entry Media2 lists; unknown token faults. |
| `GetCompatibleAudioSourceConfigurations`, `GetCompatibleAudioOutputConfigurations`, `GetCompatibleAudioDecoderConfigurations` | ● | Require an existing profile; answer the whole catalogue. |
| `GetAudioEncoderConfiguration`, `GetAudioEncoderConfigurationOptions` | ● **T** | Per configuration; unknown token faults. Options use Media1's **wrapped** nesting — §6.5. |
| `SetAudioEncoderConfiguration` | ● | **Refuses a body without `Multicast` or `SessionTimeout`** — both are required by `tt:AudioEncoderConfiguration`. §13.3. |
| `GetAudioSourceConfigurationOptions`, `GetAudioOutputConfigurationOptions`, `GetAudioDecoderConfigurationOptions` | ● | Device-wide: every input, every output with level 0–100 and no send primacy, and decoder formats merged from the encoder catalogue. A named configuration or profile must exist. |
| `SetAudioSourceConfiguration`, `SetAudioOutputConfiguration`, `SetAudioDecoderConfiguration` | ● | Write the entry Media2 reads. Values outside the options — an unknown input or output, a level outside 0–100, any send primacy — fault and store nothing; `UseCount` is readonly. |
| `GetOSDOptions`, `GetServiceCapabilities` | ○ | |
| `SetSynchronizationPoint` | — | Refuse by default; explicit Media1 receipt-only opt-in, no stream effect (§13.5). |

### 7.3 Media2

Selector duplicate/scalar/order checks are implemented; full field-length and
attribute policy remain part of the unfinished validation programme.

| Operation | | Notes |
|---|---|---|
| `GetProfiles` | ● **T** | Optional decoded `Token` selects one profile or faults. Omitted `Type` returns no configurations; one `All` returns all bindings; other lists project matching modeled configuration kinds without changing profile count or state. |
| `CreateProfile`, `DeleteProfile` | ● | `tr2:DeleteProfile` names its token element `Token`, not `ProfileToken`. |
| `AddConfiguration`, `RemoveConfiguration` | ● | Resolves every kind and validates all required tokens before committing the complete plan; one notification per successful request. |
| `GetVideoSourceConfigurations`, `SetVideoSourceConfiguration`, `GetVideoSourceConfigurationOptions` | ● **T** | |
| `GetVideoEncoderConfigurations`, `SetVideoEncoderConfiguration`, `GetVideoEncoderConfigurationOptions` | ● **T** | |
| `GetMetadataConfigurations` | ● **T** | Scoped configuration/profile selectors; unknown references fault (§6.4, AM1). |
| `GetMetadataConfigurationOptions` | ● **T** | Addressed read — no match **faults**. |
| `SetMetadataConfiguration` | ● | Unknown token faults. |
| `GetStreamUri` | ● **T** | As Media1. |
| `GetSnapshotUri` | ○ | |
| `GetVideoEncoderInstances` | ● **T** | Source-configuration-selected synthetic capacity; §6.2.2. |
| `GetAudioSourceConfigurations`, `GetAudioEncoderConfigurations`, `GetAudioOutputConfigurations`, `GetAudioDecoderConfigurations` | ● | Same state Media1 serves, in Media2's shapes. |
| `GetAudioEncoderConfigurationOptions` | ● **T** | Media2's **flat** nesting — §6.5. |
| `SetAudioEncoderConfiguration` | ● | Shares Media1's writer. Not required to carry `Multicast`, and cannot carry `SessionTimeout` — §13.3. |
| `GetAudioSourceConfigurationOptions`, `GetAudioOutputConfigurationOptions`, `GetAudioDecoderConfigurationOptions` | ● | Media1's answers in Media2's shapes; decoder formats use Media2's encoding names. |
| `SetAudioSourceConfiguration`, `SetAudioOutputConfiguration`, `SetAudioDecoderConfiguration` | ● | Share Media1's writers. |
| `GetVideoSourceModes` | ○ | Declared stub — §13. |
| `GetOSDs`, `GetOSDOptions`, `CreateOSD`, `SetOSD`, `DeleteOSD` | ● | Scoped Media2 binding over the shared Media1 OSD state. |
| `GetMasks`, `GetMaskOptions`, `CreateMask`, `SetMask`, `DeleteMask` | ● | Independent transient masks, capped at four per video-source configuration. |
| `SetVideoSourceMode` | — | **Always faults** (`ter:ActionNotSupported`). The mock does not model sensor modes and will not claim it does — §13.1. |
| `SetSynchronizationPoint` | — | Refuse by default; independent Media2 receipt-only opt-in, no stream effect (§13.5). |

### 7.4 PTZ — 27 operations

The 19 handlers using profile/head resolution read one direct, namespace-qualified
`ProfileToken` from the shared parsed operation. XML text is decoded once and
whitespace is significant. Duplicate or nested scalar fields return generic
`InvalidArgs` before state changes; foreign, nested and Header fields cannot
supply the token. Missing/empty and unknown-token ordinary Fault payloads are
retained. Configuration/preset/tour tokens, coordinate parsing, full Fault policy,
replay invalidation and timing guarantees remain separate work.

**Operations using profile/head resolution require `ProfileToken`.** PTZ auxiliary
is a separate receipt-only stub with no profile validation (see §13.5).
For profile/head resolution, a missing token faults
(`env:Sender` / `NoProfileToken-…`); a token naming no profile faults
(`ter:NoProfile` / `NoSuchProfile-…`); and a profile that binds no PTZ
configuration faults (`ter:NoConfig` / `NoPTZConfig-…-5619`), because it
addresses no head at all — §6.4.

| Operation | | Notes |
|---|---|---|
| `GetStatus`, `GetPresets`, `SetPreset`, `RemovePreset`, `GotoPreset` | ● **T** | |
| `AbsoluteMove`, `RelativeMove`, `ContinuousMove`, `Stop` | ● **T** | Moves are instantaneous; there is no motion model. |
| `GotoHomePosition`, `SetHomePosition` | ● **T** | |
| `GetPresetTours`, `GetPresetTour`, `GetPresetTourOptions`, `CreatePresetTour`, `ModifyPresetTour`, `OperatePresetTour`, `RemovePresetTour` | ● **T** | |
| `GetNodes`, `GetConfigurations` | ● | Whole-catalogue reads; no token to discriminate on. |
| `GetNode`, `GetConfiguration`, `GetConfigurationOptions`, `SetConfiguration` | ● **T** | Addressed by **node** or **configuration** token, not by profile. An unknown token faults. `GetConfigurationOptions` reports the coordinate spaces of the node its configuration drives, so `PTZConfig_2` answers with zoom slots only. |
| `GetCompatibleConfigurations` | ● **T** | The profile's bound configuration — or an **empty list**, not a fault, for a profile that is not PTZ-capable. |
| `GetServiceCapabilities` | ○ | Static capability fixture. |
| `SendAuxiliaryCommand` | — | Refuses by default; PTZ-specific opt-in retains the command allowlist but does not validate ProfileToken or execute commands (§13.5). |

### 7.5 Imaging — 8 operations

`GetImagingSettings`, `SetImagingSettings`, `GetOptions`, `GetStatus`,
`GetMoveOptions`, `Move`, `Stop` are all ● **T**, keyed by
`VideoSourceToken` (`VS_1` / `VS_2`, which disagree).
`GetServiceCapabilities` is ○.

### 7.6 Events — 9 operations

| Operation | | Notes |
|---|---|---|
| `CreatePullPointSubscriptionRequest` | ● | Creates a unique volatile pull point with its own filter, queue and expiry; four live points maximum. |
| `PullMessagesRequest` | ● | Requires the returned live endpoint; drains its filtered IO queue up to MessageLimit, otherwise emits one immediate synthetic event. |
| `GetEventPropertiesRequest` | ○ | Topic set. Declares `tns1` on the element. |
| `GetServiceCapabilitiesRequest` | ○ | Static read fixture. |
| `RenewRequest`, `UnsubscribeRequest` | ● | Set expiry or remove only the addressed live pull point. Explicit receipt opt-ins disable these effects (§13.5). |
| `SubscribeRequest`, `SetSynchronizationPointRequest`, `SeekRequest` | — | Refuse by default; explicit receipt-only opt-ins do not deliver push or synchronization events, or reposition a pull point (§13.5). |

### 7.7 Recording / Search / Replay — 26 operations

| Operation | | Notes |
|---|---|---|
| `GetRecordings`, `CreateRecording`, `DeleteRecording`, `CreateTrack`, `DeleteTrack` | ● | Deleting a recording deletes its jobs. |
| `GetRecordingJobs`, `CreateRecordingJob`, `SetRecordingJobMode`, `DeleteRecordingJob`, `GetRecordingJobState` | ● **T** | |
| `ExportRecordedData` | ● **T** | Refused unless `RecordingExport` is selected (§13.5). Checks the scope's recordings and the storage token, writes nothing, and registers a job with one file per recording. |
| `GetExportRecordedDataState` / `StopExportRecordedData` | ● **T** | Report the job's files, all complete; Stop then forgets the job. Unknown operation token faults. |
| `GetRecordingSearchResults` / `GetSearchState` | ● | Snapshot cursor and lease per token. |
| `GetReplayUri` | ● **T** | Faults on a token naming no recording. |
| `FindRecordings` | ● | Bounded snapshot and live token. |
| `GetRecordingSummary` | ● | Earliest and latest stored range over every recording, and the recording count. Faults when no recording holds a range. |
| `GetRecordingInformation` | ● **T** | Same rendering as a FindRecordings result, tracks included. Unknown token faults. |
| `GetMediaAttributes` | ● **T** | Recordings with data at `Time`; each track reports `TrackInformation` only. Unknown token faults. |
| `FindEvents` / `GetEventSearchResults` | ● | `RecordingHistory/Recording/State` changes derived from each recording's stored range; see §13.3. Each kind of search reads only its own tokens. |
| Three × `GetServiceCapabilities` | ○ | Static capability fixtures. |
| `EndSearch` | ● | Releases a live token. The explicit receipt-only mode leaves the token live (§13.5). |

### 7.8 Analytics — 5 operations

A static catalogue in `src/mock/services/analytics.rs`, not part of
`DeviceState`: two video analytics configurations, `VAC_1` and `VAC_2`. Each
holds one `tt:FieldDetector` rule and one `tt:CellMotionEngine` module, with
different names, fields and sensitivities. `MyFieldDetectorRule` in `VAC_1` is
the rule the pull point reports. The mock models no
`VideoAnalyticsConfiguration` in Media, so no profile references these tokens,
and nothing can change them: rule and module writes are not routed.

| Operation | | Notes |
|---|---|---|
| `GetServiceCapabilities` | ○ | Rule and module support `true`; rule and module options `false`; `SupportedMetadata` omitted. |
| `GetRules`, `GetAnalyticsModules` | ○ **T** | The configuration's own rule or module. Unknown token faults `ter:NoConfig`; a missing token faults. |
| `GetSupportedRules`, `GetSupportedAnalyticsModules` | ○ | One engine serves both configurations: the same catalogue (rule limit 4, module limit 2) for any existing token. |

---

## 8. Worked examples

All captured from the real dispatcher and pretty-printed; the envelope
attributes and element order are verbatim. Request fragments show `<s:Body>`
only — the client's envelope declares fourteen prefixes and is elided.

### 8.1 A simple read

**Request** — action `http://www.onvif.org/ver10/device/wsdl/GetHostname`

```xml
<tds:GetHostname/>
```

**Response**

```xml
<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"
            xmlns:tt="http://www.onvif.org/ver10/schema"
            xmlns:tds="http://www.onvif.org/ver10/device/wsdl">
  <s:Body>
    <tds:GetHostnameResponse>
      <tds:HostnameInformation>
        <tt:FromDHCP>false</tt:FromDHCP>
        <tt:Name>lobby-cam</tt:Name>
      </tds:HostnameInformation>
    </tds:GetHostnameResponse>
  </s:Body>
</s:Envelope>
```

### 8.2 A void write

**Request** — action `…/device/wsdl/SetHostname`

```xml
<tds:SetHostname><tds:Name>lobby-cam</tds:Name></tds:SetHostname>
```

**Response**

```xml
<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"
            xmlns:tt="http://www.onvif.org/ver10/schema"
            xmlns:tds="http://www.onvif.org/ver10/device/wsdl">
  <s:Body><tds:SetHostnameResponse/></s:Body>
</s:Envelope>
```

That `xmlns:tds` declaration is new in 0.15.0. Before it, the prefix was
unbound and the document was not namespace-well-formed (§3).

### 8.3 Media1 vs Media2 — same state, two shapes

`trt:GetProfiles` inlines whole configurations:

```xml
<trt:Profiles token="Profile_1" fixed="true">
  <tt:Name>mainStream</tt:Name>
  <tt:VideoSourceConfiguration token="VSC_1">
    <tt:Name>VSConfig1</tt:Name>
    <tt:UseCount>2</tt:UseCount>
    <tt:SourceToken>VS_1</tt:SourceToken>
    <tt:Bounds x="0" y="0" width="2592" height="1944"/>
  </tt:VideoSourceConfiguration>
  <tt:VideoEncoderConfiguration token="VEC_1">
    <tt:Name>MainStream</tt:Name>
    <tt:UseCount>1</tt:UseCount>
    <tt:Encoding>H264</tt:Encoding>
    <tt:Resolution><tt:Width>1920</tt:Width><tt:Height>1080</tt:Height></tt:Resolution>
    <tt:Quality>5</tt:Quality>
    <tt:RateControl>
      <tt:FrameRateLimit>25</tt:FrameRateLimit>
      <tt:EncodingInterval>1</tt:EncodingInterval>
      <tt:BitrateLimit>4096</tt:BitrateLimit>
    </tt:RateControl>
    <tt:H264><tt:GovLength>25</tt:GovLength><tt:H264Profile>Main</tt:H264Profile></tt:H264>
    <tt:Multicast>
      <tt:Address><tt:Type>IPv4</tt:Type><tt:IPv4Address>0.0.0.0</tt:IPv4Address></tt:Address>
      <tt:Port>0</tt:Port><tt:TTL>1</tt:TTL><tt:AutoStart>false</tt:AutoStart>
    </tt:Multicast>
    <tt:SessionTimeout>PT0S</tt:SessionTimeout>
  </tt:VideoEncoderConfiguration>
</trt:Profiles>
```

`tr2:GetProfiles` with `Type=All` (as sent by the full-profile client) groups the
same profile's configurations under one wrapper:

```xml
<tr2:Profiles token="Profile_1" fixed="true">
  <tr2:Name>mainStream</tr2:Name>
  <tr2:Configurations>
    <tr2:VideoSource token="VSC_1">
      <tt:Name>VSConfig1</tt:Name>
      <tt:UseCount>2</tt:UseCount>
      <tt:SourceToken>VS_1</tt:SourceToken>
      <tt:Bounds x="0" y="0" width="2592" height="1944"/>
    </tr2:VideoSource>
    <tr2:AudioSource token="ASC_1">…</tr2:AudioSource>
    <tr2:VideoEncoder token="VEC_1">…</tr2:VideoEncoder>
    <tr2:AudioEncoder token="AEC_1">…</tr2:AudioEncoder>
    <tr2:PTZ token="PTZConfig_1">…</tr2:PTZ>
  </tr2:Configurations>
</tr2:Profiles>
```

**This paragraph used to say `<tr2:Audio>` is the audio encoder reference.** It
is `<tr2:AudioEncoder>`; `Audio` was a name oxvif invented, which the parser,
this mock, a unit fixture and `CLAUDE.md` all agreed on and no device sends.
See the `Fixed` entry in `CHANGELOG.md` for 0.15.0.

**And it used to say the members carried a token and no body**, with the note
that ~~*"the token-only elements above are a simplification of this mock, not the
schema shape"*~~ and that `MediaProfile2::video_source_token` was ~~*"therefore
always `None` here"*~~. Both were true, and both stopped being true in 0.15:
`tr2:ConfigurationSet` types every member as the *full* configuration, so this
mock now inlines it as Media1 does, and `video_source_token` reports `VS_1`.

Two things the shape above still does not share with Media1:

- **The member names.** `VideoSource`, not `VideoSourceConfiguration` — and
  `Name` is `tr2:` here (declared locally in `media2.wsdl`) where Media1's is
  `tt:`.
- **Two of the types.** `VideoEncoder` is `tt:VideoEncoder2Configuration` and
  `AudioEncoder` is `tt:AudioEncoder2Configuration`, which have their own
  member sequences and no `SessionTimeout`. The other three members —
  `VideoSource`, `AudioSource`, `PTZ` — are the *same* types `tt:Profile`
  inlines, and are rendered by the same helpers.

  `tt:VideoEncoder2Configuration` also moves two members Media1 keeps as
  elements into **attributes** — the full opening tag is
  `<tr2:VideoEncoder token="VEC_1" GovLength="25" Profile="Main">`, where
  Media1 nests the same two facts as `<tt:H264><tt:GovLength>…</tt:GovLength>
  <tt:H264Profile>…</tt:H264Profile></tt:H264>`. This mock emitted them as
  `<tt:GovLength>` / `<tt:Profile>` children until 0.15, matching a client bug
  of the same shape; see the `Fixed` entry in `CHANGELOG.md` for 0.15.0.

**The sequence is `VideoSource, AudioSource, VideoEncoder, AudioEncoder,
Analytics, PTZ, …`** — audio source sits between the two video members, and
`tt:Profile` interleaves the same way. Two separate declarations that happen to
agree; neither licenses assuming the other.

### 8.4 Per-channel answers

The same operation with two tokens gives two answers. `VEC_1` (sensor `VS_1`):

```xml
<tt:H264>
  <tt:ResolutionsAvailable><tt:Width>2592</tt:Width><tt:Height>1520</tt:Height></tt:ResolutionsAvailable>
  <tt:ResolutionsAvailable><tt:Width>2560</tt:Width><tt:Height>1440</tt:Height></tt:ResolutionsAvailable>
  <tt:ResolutionsAvailable><tt:Width>2304</tt:Width><tt:Height>1296</tt:Height></tt:ResolutionsAvailable>
  <tt:ResolutionsAvailable><tt:Width>1920</tt:Width><tt:Height>1080</tt:Height></tt:ResolutionsAvailable>
  <tt:ResolutionsAvailable><tt:Width>1280</tt:Width><tt:Height>720</tt:Height></tt:ResolutionsAvailable>
  …
</tt:H264>
```

`VEC_3` (sensor `VS_2`) returns a list topping out at 1280×720.

**The response also carries a nested `Extension` copy**, which is where ONVIF
puts the superset. The mock's Media1 response has exactly these two levels
(`src/mock/services/video_encoder.rs`):

```
Options/JPEG, Options/H264                       no BitrateRange; drops the first of several resolutions
Options/Extension/JPEG, Options/Extension/H264   full resolution list, adds BitrateRange
```

In ONVIF Media1, H265 lives only one level deeper, at
`Options/Extension/Extension/H265`; the mock sends neither that level nor H265
(§13.3).

A parser reading only the top level silently drops what the extension added.
Prefer the deepest node and fall back outward.

### 8.5 PTZ is per-head

`Profile_1`:

```xml
<tt:PanTilt x="0" y="0" space="http://www.onvif.org/ver10/tptz/PanTiltSpaces/PositionGenericSpace"/>
<tt:Zoom x="0" space="http://www.onvif.org/ver10/tptz/ZoomSpaces/PositionGenericSpace"/>
```

`Profile_3`:

```xml
<tt:PanTilt x="0" y="0" space="http://www.onvif.org/ver10/tptz/PanTiltSpaces/PositionGenericSpace"/>
<tt:Zoom x="0.8" space="http://www.onvif.org/ver10/tptz/ZoomSpaces/PositionGenericSpace"/>
```

### 8.6 Optional elements are omitted, not blanked

`GetStorageConfigurations` over the three seeded entries:

```xml
<tds:StorageConfigurations token="SD_01">
  <tt:Data type="LocalStorage"><tt:LocalPath>/mnt/sd</tt:LocalPath></tt:Data>
</tds:StorageConfigurations>
<tds:StorageConfigurations token="NAS_01">
  <tt:Data type="NFS">
    <tt:LocalPath>/mnt/nas</tt:LocalPath>
    <tt:StorageUri>nfs://192.168.1.50/records</tt:StorageUri>
    <tt:User><tt:UserName>recorder</tt:UserName></tt:User>
  </tt:Data>
</tds:StorageConfigurations>
<tds:StorageConfigurations token="CIFS_01">
  <tt:Data type="CIFS"><tt:StorageUri>smb://192.168.1.60/cam</tt:StorageUri></tt:Data>
</tds:StorageConfigurations>
```

An absent value is an absent element. Note that `StorageConfiguration` in
oxvif parses these as `String` with `unwrap_or_default()`, so **an oxvif
client cannot distinguish omitted from empty here**. The 0.17
`MetadataConfiguration` instead requires a complete structured multicast
value; address-less metadata blocks are explicitly unrepresentable. See the
[metadata migration](audio-metadata.md).

### 8.7 A fault

**Request** — `DeleteRecording` with `Rec_999`

```xml
<trc:DeleteRecording><trc:RecordingToken>Rec_999</trc:RecordingToken></trc:DeleteRecording>
```

**Response**

```xml
<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope"
            xmlns:tt="http://www.onvif.org/ver10/schema">
  <s:Body>
    <s:Fault>
      <s:Code><s:Value>ter:NoRecording</s:Value></s:Code>
      <s:Reason><s:Text xml:lang="en">NoSuchRecording-DELREC-5701: Rec_999</s:Text></s:Reason>
    </s:Fault>
  </s:Body>
</s:Envelope>
```

---

## 9. Error model

### 9.1 Shape

SOAP 1.2 `<s:Fault>` with `Code/Value` and `Reason/Text`
(most service handlers still use `helpers::resp_soap_fault`). HB1 resolves the
direct Fault Code QName in its namespace scope: SOAP Sender uses HTTP **400**;
Receiver, VersionMismatch, MustUnderstand and DataEncodingUnknown use **500**.
Legacy nonstandard codes, malformed raw fixtures and non-Fault responses retain
**200**. Response XML is unchanged, including SOAP Content-Type.
Status inspection falls back to 200 above 2 MiB, depth 64 or 16,384 elements;
these are inspection limits and do not truncate the raw response. The existing
HttpTransport continues parsing SOAP bodies on 200/400/500. Invalid UTF-8 at the
HTTP SOAP entry point still uses **400**.

HTTP requests require exactly one `application/soap+xml` Content-Type, limited to
8192 bytes. Media type and parameter names are case-insensitive; action values
retain case. Quoted parameters support escapes and embedded semicolons. Duplicate
parameters/headers, malformed syntax, oversized Content-Type and invalid supplied
action URI syntax return **400**. Missing/unsupported media type, non-UTF-8 charset
or content coding other than a single `identity` returns **415**. Charset and
Content-Encoding may be omitted; well-formed unknown parameters are ignored.
These header refusals use fixed plain-text bodies without input echoes and run
before auth, armed faults, replay and mutation. SOAPAction is ignored. An omitted
action remains empty for the existing router; no Body/WS-Addressing fallback is
implied. Full endpoint mapping and broader HTTP/WS-Addressing conformance remain
separate work.

Action validation checks RFC 3986 component structure without normalizing or
resolving the URI. The additional nonempty scheme remainder is a local mock
policy. The framework buffers request bodies before entering the adapter;
bodies above 2 MiB receive 413 before these header or UTF-8 checks.

On the hardening branch, Media1/Media2 `DeleteProfile` missing/fixed-profile
refusals use nested Sender faults. `SoapError::Fault.code` is `s:Sender`, and
`subcode` retains the **first** level: `ter:InvalidArgVal` for a missing profile,
`ter:Action` for a fixed one. The deepest wire conditions are `ter:NoProfile`
and `ter:DeletionOfFixedProfile`, respectively. Reason text is unchanged.
This scoped migration does not correct other operations. DeleteProfile now also
suppresses change-hook notifications for missing/fixed-profile refusals and
notifies exactly once after a successful deletion. The internal notification
predicate is not rollback; public `modify`/`modify_returning` semantics are
unchanged. Built-in replay clones now preserve profile recordings on creation or deletion
refusal and retire Media1 GetProfile/GetProfiles and Media2 GetProfiles after
successful synthetic creation or deletion. Creation therefore refreshes recorded
profile lists as well as the singular profile view. Committed Media1 video
source/encoder Add/Remove and Media2 Add/RemoveConfiguration also retire these
profile reads, including successful idempotent removals. These committed effects
also retire modeled configuration reads and PTZ compatible configurations,
which depend on bindings/reference counts, plus profile-scoped encoder options.
Encoder capacity does not depend on profile usage and is not retired by bindings;
source configuration commits do retire its recordings. Refused bindings
preserve recordings, including other-service reads with matching family names.
Other configuration writes and mutations, standalone ReplayResponder
construction, additional dependencies and concurrent visibility remain under review.

Profile assembly also migrates duplicate-token and binding-reference refusals.
The public `subcode` remains the first level, not the deepest condition:

| Refusal | SOAP code | Ordered subcodes |
| --- | --- | --- |
| Duplicate explicit profile token | Sender | InvalidArgVal → ProfileExists |
| Unknown binding profile/configuration | Sender | InvalidArgVal → NoProfile/NoConfig |
| Profile creation capacity reached | Receiver | Action → MaxNVTProfiles |
| Different configurations assigned to one modeled slot | Receiver | Action → ConfigurationConflict |

Other legacy service Faults and complete physical compatibility remain separate work.

Replay keys now strip URL `user:pass@` pairs after projection, including decoded
XML entities. Legacy loaded keys are cleaned in memory, not automatically on disk;
explicitly save and review old copies before sharing. Only equivalent requests
within the same key bucket keep the last stored entry. Raw-envelope redaction remains targeted; arbitrary
device data is not certified secret-free. See the Metamorph section of the
[library guide](../LIBRARY_GUIDE.md#metamorph-metamorph--metamorph-server-features).

Storage retains distinct requests in colliding key buckets. Replay selects a
unique scoped XML identity; absent matches fall through to synthetic, while exact raw recordings
remain supported. Nonidentical malformed XML, mixed content and unresolved
`xsi:type` do not establish equivalence. Key-only `lookup` returns `None` for
ambiguity; use `lookup_request`. This is not complete protocol or QName-valued
content validation and cannot recover entries lost by older versions. The JSON
shape is unchanged; keep backups before downgrading to an older reader.
See [recording storage and report migration](replay-storage.md).

### 9.2 Reason strings are tagged and unique

Many token-error reasons carry an operation tag and a numeric id:

```
NoSuchRecording-DELREC-5701: Rec_999
│              │      │      └─ the offending value
│              │      └──────── unique numeric id
│              └─────────────── operation abbreviation
└────────────────────────────── condition
```

This exists so a test can assert *which* operation faulted. A suite that
asserts only `is_err()` cannot tell `DeleteRecording` from `DeleteTrack`, and
oxvif's own testing rules ban that.

### 9.3 Codes in use

| Code | Meaning | Example reason tags |
|---|---|---|
| `env:Sender` | Malformed or missing required input | `NoProfileToken-STATUS-5601`, `NoStorageType-STOR-5801`, `InvalidDiscoveryMode-5551` |
| `ter:NoProfile` | Profile token names nothing | `NoSuchProfile-ABSMOVE-5606` |
| `ter:ProfileExists` | Duplicate profile token on create | |
| `ter:DeletionOfFixedProfile` | `DeleteProfile` on `fixed="true"` | |
| `ter:NoConfig` | Configuration token names nothing | `NoPTZConfig-…-5619`; an unknown audio/metadata configuration returns `s:Sender` with subcodes `ter:InvalidArgVal` → `ter:NoConfig` and reason `Configuration not found: {token}` |
| `ter:ConfigurationConflict` | Media2 `AddConfiguration` type not modelled | `UnmodelledConfigType-CFG2-5542` |
| `ter:InvalidArgs` | Bad argument to a Media operation | |
| `ter:InvalidArgVal` | Value outside the accepted set | `NoSuchStorage-STOR-5802`, `BadJobMode-SETJOBMODE-5705` |
| `ter:NoRecording` / `ter:NoTrack` / `ter:NoJob` | Recording-family token names nothing | `NoSuchRecording-REPLAY-5709` |
| `ter:ActionNotSupported` | Routed, but deliberately not modelled — see §13.1 | `NotModelled-VSMODE-5813` |
| `s:Receiver` | Unrouted action | `Not implemented: {action}` |

**0.17 correction.** The shared fault helper now declares `ter:` and
`env:` (in addition to `s:`) and escapes code/reason text, including explicit
fault injections. Pass literal text to injection APIs, not pre-escaped XML.
Custom, unknown QName prefixes are not automatically resolved by this helper.

Authentication faults and the empty-chain defensive Receiver fault now use a
private structured serializer. Authentication retains `s:Sender` and first
subcode `wsse:FailedAuthentication`; the subcode is now bound at its Value
element. Literal reason text is escaped once, invalid XML characters become
U+FFFD, and a literal CR is represented by a character reference. Credential
parsing has separately changed as described in §4; exemptions, authentication
defaults are unchanged. HB1 now maps the SOAP Sender code to HTTP 400.
The client still exposes the first subcode, not the deepest nested subcode.

**Remaining deviation.** Other service faults still use the legacy flat `Code/Value`
representation. Namespace binding does not fix operation-specific code/subcode
hierarchies. HB1 separately maps recognized SOAP codes to HTTP status. The remaining service migration is still pending;
do not interpret this correction as full SOAP/ONVIF fault conformance. Older
unmigrated request extractors may also supply already-escaped values to a reason,
so literal token echo correctness is only covered for the migrated paths.

---

## 10. Fault injection and control endpoints

### 10.1 From Rust

```rust
server.inject_fault("GetProfiles", "ter:NoProfile", "injected");
// next action whose URI ends with "GetProfiles" faults, once
server.clear_faults();
```

Single-shot and consumed on first match. `MockTransport` has the same pair.

### 10.2 Over HTTP (`mock-server` only)

| Endpoint | Method | Parameters |
|---|---|---|
| `/admin/inject_fault` | POST | `action` (**required**), `code` (default `s:Receiver`), `subcode` (optional), `reason` (default `Injected fault`) |
| `/admin/clear_faults` | POST | — |
| `/mock/snapshot.jpg` | GET | Generated BMP (`Content-Type: image/bmp`), despite the `.jpg` path |
| `/mock/digital-input/{token}/pulse` | POST | Fires an event, then reverts |
| `/mock/digital-input/{token}/set` | POST | Latches a state |

A missing `action` returns `400`. These exist so a non-Rust client can drive
failure paths.

Without `subcode` the Fault is flat: `code` is its only code. A code that is no
SOAP code, such as `ter:NotAuthorized`, is then answered with HTTP `200`. A
camera sends an ONVIF error under a SOAP code instead. To get that shape, give
both: `code=env:Sender&subcode=ter:NotAuthorized` answers `400`, with
`ter:NotAuthorized` as `Code/Subcode/Value`, which is where
`SoapError::not_authorized` looks. With a `subcode`, `code` must be `env:Sender`
or `env:Receiver` (`s:` works too) and `subcode` a `ter:` name; anything else
returns `400` and queues nothing. `MockServer::inject_fault` and
`MockTransport::inject_fault` queue the flat Fault.

**There is no authentication on `/admin`.** Bind the mock to loopback (the
default) and do not expose it. The one caller that is refused is a page of
another web site in a browser; see
[Settings page](#104-settings-page-mock-server-only).

`oxvif serve --mock` offers the same and more as JSON, with a token; see
[Control from a test](http-service.md#control-from-a-test). A person can use the
[settings page](#104-settings-page-mock-server-only) instead.

### 10.3 Recorded requests

```rust
let server = MockServer::builder().record_requests(true).start().await?;
// … run the program under test against server.device_url() …
let recorded = server.requests();
assert!(recorded.requests.iter().any(|r| r.action.ends_with("GetProfiles")));
server.clear_requests();
```

Each entry has the SOAP `action`, the HTTP `path` and the `body`. The latest 1000
requests are kept, up to 8 MiB; `dropped` counts older ones. The contents of
`Password` and `Nonce` elements are replaced with `[masked]`. A body that is not
well-formed XML is left empty. Requests that get an injected fault or fail
authentication are recorded; those that the HTTP adapter refuses are not.

`server.set_digital_input(token, active)` and `server.pulse_digital_input(token)`
do what the two digital-input endpoints do.

### 10.4 Settings page (`mock-server` only)

Open the address of a mock camera (`server.base_url()`) in a browser. Like a
camera, the mock serves a settings page: a live picture, which is the test
pattern, with the RTSP address of each profile under it, and setup pages for
identity, network, DNS, ports, video encoders,
imaging, OSD, PTZ positions and presets, alarm inputs and outputs, users and time.
A value that is saved there is what the next ONVIF read returns, and event
subscriptions stay. The page also triggers an alarm input, queues a fault in the
shape a camera sends it ([10.2](#102-over-http-mock-server-only)), shows
the recorded requests, exports and imports the whole state, and returns to the
state the server started with.

The page uses these endpoints, and a test can call them too:

| Endpoint | Method | Effect |
|---|---|---|
| `/` | GET | The page. |
| `/mock/web/state` | GET | `{"state": …, "meta": …}`: the `DeviceState` as JSON, and `address`, `version`, `auth_enforced`, `records_requests`, `replays_recording`, `uptime_s` and `unix_time` of the server, the stream of each profile that has one (`streams`: `profile`, `address`, and `plays`, which is `false` where RTSP answers `404`), and the name of the video file that plays, or `null` (`video_file`). |
| `/mock/web/state` | PATCH | A JSON merge patch (RFC 7396) of the state: objects merge, arrays are replaced. A result that is no valid state changes nothing and gets `422` with the reason. |
| `/mock/web/state` | PUT | A whole state. The camera behaves as if it had been restarted with it, like `MockState::replace`. |
| `/mock/web/reset` | POST | Back to the state at startup. Waiting faults and recorded requests are dropped. |
| `/mock/web/faults` | GET | The faults that wait for a request, each with `action`, `code`, `subcode` (`null` for a flat Fault) and `reason`. |
| `/mock/web/requests` | GET, DELETE | The latest 100 recorded requests, or `"recording": false`. DELETE drops them. |

Like `/admin`, **the page asks for no login**, also on a server that enforces
authentication for ONVIF requests. The state document is the internal model of this
oxvif version and can change in any release. A camera clone that replays a recording
shows a change only in what was not recorded; the page says so. The picture on the
page is a still test pattern, the same for every profile. The video of a profile is
what plays at its RTSP address ([§1.5](#15-video-mock-server-only)), which a browser
cannot open. The page shows that address under the picture and says what a player
gets there: the test picture, the video file by its name, or `404`.

Since the mock has a page, it is open in a browser, next to other web sites. So
the endpoints above and those of [10.2](#102-over-http-mock-server-only) answer
`403` to a write (`POST`, `PUT`, `PATCH` or `DELETE`) that the browser reports as
sent by a page of another site: by `Sec-Fetch-Site`, or by an `Origin` that is not
the address of the mock. A program that is no browser sends neither header and is
not affected. ONVIF requests are not covered. The answers of the page forbid other
sites to embed them, and allow no script, style or picture from elsewhere. None of
this is a login: whoever can reach the address can still read and change the mock.

---

## 11. Changing the device

Four seams, in increasing order of intrusiveness.

### 11.1 Mutate state directly

```rust
server.device().modify(|s| {
    s.info.model = "MyCam-4K".into();
    s.video_encoders[0].width = 3840;
});
```

`device()` returns the `MockState`; `read()` for assertions, `modify()` for
changes. This is how tests seed a scenario the ONVIF API cannot express.

### 11.2 Supply a whole `DeviceState`

```rust
let state: DeviceState = serde_json::from_str(&saved)?;   // `serde` feature
let server = MockServer::builder().initial_state(state).start().await?;
```

Every field has a serde default, so a partial JSON document is valid and
unspecified fields fall back to the factory fixture.

### 11.3 Persist on change

```rust
let server = MockServer::builder()
    .on_change(Arc::new(|s: &DeviceState| { /* write to disk */ }))
    .start().await?;
```

The library never touches the filesystem itself. This hook is the only seam.
The snapshot is captured within the mutation's write lock; the hook runs after
that lock is released. It can perform a bounded reentrant write, but must prevent
its own infinite recursion. Concurrent callbacks may run out of commit order:
coordinate mutations or use versioned storage when persistence ordering matters.
The snapshot may therefore differ from a fresh `read()` inside the hook. No
snapshot clone is made when no hook is registered. Explicitly rejected conditional
outcomes still do not notify; this mechanism does not roll back partial writes.

### 11.4 Interpose a responder

`Chain` / `Responder` / `RequestCtx` (`src/mock/responder.rs`) let you splice
your own handler ahead of the synthetic dispatcher — the mechanism the
`metamorph` replay clone uses.

### 11.5 What you cannot change through the ONVIF API

These are read-only over SOAP; use §11.1:

- `info` — no ONVIF operation sets device information.
- `video_sources` — sensor geometry.
- `digital_inputs` — driven by the REST simulator only.
- `MetadataEntry::pan_tilt_status_supported` / `zoom_status_supported` — device
  capabilities, not part of `tt:MetadataConfiguration`.
- `MetadataEntry::session_timeout` — Media2 ignores this deprecated setting.
- Multicast `auto_start` — readonly status, not a configuration start command.
  Address/port/TTL are writable configuration data; the mock sends no multicast
  stream.
- `use_count` anywhere — derived from bindings on a real device.

---

## 12. What is guaranteed, and by which test

The mock's contract is enforced by property tests over the **public API only**,
each against a fresh server. If you depend on a behaviour, this is where to
check whether it is pinned or incidental.

| Guarantee | Test |
|---|---|
| Inventoried client Actions are routed (169 routes) | [Source inventory](active/mock-fidelity-source-audit.md), dispatcher smoke tests, and [Media2 overlay tests](../tests/media2_overlays.rs) |
| No response repeats an attribute | `no_response_declares_an_attribute_twice` |
| No response uses an undeclared prefix | `every_response_binds_the_prefixes_it_uses` |
| The 55 selected write/read pairs round-trip | `tests/mock_roundtrip.rs` — does not cover every effectful operation |
| Every token-taking operation either discriminates or is declared blind (57 rows) | `tests/mock_token_discrimination.rs` |
| A stream address plays H.264 that follows the encoder of its profile | `tests/mock_video.rs`, over a real RTSP connection. That every picture decodes to the samples it was made from is checked by the decoder in `src/mock/video/h264/tests.rs` |
| A video file is sent as it is stored, at its own pace, and again from its start | `tests/mock_video.rs`, with H.264 and H.265 files written by another library (`tests/support/movie.rs`). The reader alone, over the layouts files come in, is checked in `src/mock/video/mp4/tests.rs` |
| Media1 and Media2 never disagree about shared state | `tests/mock_media1_media2_agree.rs` |
| Per-sensor answers really differ | `tests/mock_multi_sensor.rs` |
| End-to-end flows | `tests/mock_workflow.rs` |
| The XML matches the ONVIF schema — namespaces, names, cardinality, sequence order | `tests/mock_schema_shape.rs` — **not a guarantee in the same sense**, see below |

The last row is weaker than the others and is listed so nobody mistakes it for a
gate. It is `#[ignore]`d and reads the ONVIF schema set at run time from
`$OXVIF_ONVIF_SCHEMA`, a directory outside the tree, because nothing derived
from that schema may enter this repository. Explicitly selecting the test now
fails if resources are missing; the external SOAP 1.2 envelope schema is also
required. Node-scoped namespace resolution and separate Envelope/payload checks
include Fault structure, but do not validate all XSD values or error semantics.
Separate Windows/Linux CI is configured to validate the selected 224 profile/source/rate/encoder/audio/metadata/synchronization/read-selector/event-pull/auth-freshness/OSD-CRUD request/response
instances (112 exchanges, 60 Actions; see the
[auth freshness completion record](done/mock-fidelity-auth-freshness.md)) with
independently pinned Xerces and external schemas. That limited corpus does not
cover all operations, and Security headers are removed from the exported
authentication requests, so those headers are not validated; the inventory job alone
does not validate XML. See the
[verification checkpoint](active/mock-fidelity-schema-preflight.md).

**As of 0.15.0 all ten of its counts are 0.** That is not the same as "the
mock is conformant". A type carrying an `xs:any` suppresses its unknown-child
rule for the whole type; and an element whose children are all optional is
schema-valid empty — `<tt:Spaces/>` would have cleared a finding while claiming
the head supports no coordinate space. Five of the twelve client-facing bugs
the 0.15.0 sweep found were found *in spite of* the counts rather than by them,
and what asserts the part the counts miss is the per-operation value assertions
in `tests/mock_workflow.rs`.

**Five of those counts were nine only from the end of the sweep**: the checker
read `xs:element` and never `xs:attribute` until it gained `MISSING-ATTR`,
`UNKNOWN-ATTR`, `ATTR-AS-ELEMENT` and `ELEMENT-AS-ATTR`. All four read 0 on
their first run and all four were perturbed to prove they move.
`ATTR-AS-ELEMENT` is the one worth knowing: it is the only kind here that an
`xs:any` cannot suppress, because a name the type declares as an attribute is
not an *unknown* child.

The two tables are the important ones. Each row **declares its intent** —
`Works` / `Static(§)` for round-trip, `Discriminates` / `Blind(§)` for tokens —
and **all arms are asserted**. Wire a declared stub up and the test goes red
telling you to move the row, so the list cannot rot into a permanent blind
spot. Current state: 55 round-trip pairs (**55** working, **0** static, 0
known-broken) and 57 token rows (42 discriminating, 15 blind).

**All 55 selected write/read pairs round-trip.** The last two static rows were
audio encoder configurations; other effectful operations are outside that table. Both
`Expect::Static` and `Expect::Broken` are kept as arms with an `#[allow(dead_code)]`
and a comment saying why: they are the only place the distinction between
"deliberately fixture data" and "not wired up yet" can be *written down*, and
deleting an unused arm is how that distinction goes back to being nowhere.

*The token figures read "28 rows, 22 discriminating" until this was written.*
The PTZ node work took them to 31/25 and updated §6 and the audit but not this
paragraph. The pin in `tests/mock_token_discrimination.rs` names both documents
in its failure message for exactly this reason — it fired, and the message was
read only as far as the count that had changed in the *other* table.

---

## 13. Known limitations

Everything here is deliberate and asserted. None of it is a lie the mock tells:
where a family is static, the getter never claims to reflect a write.

### 13.1 Declared stubs — static on both sides

Pinned by a `Blind` row in `tests/mock_token_discrimination.rs`. Catalogued in
[`done/mock-audit-2026-07.md`](done/mock-audit-2026-07.md) §5.

**No `Static` row is left in the 55-pair `tests/mock_roundtrip.rs` table.**
That does not cover every `Set` or effectful operation: §13.5 documents selected
refusals and receipt-only stubs. The table below concerns static reads.

| Family | What is missing |
|---|---|
| **Media2 `GetVideoSourceModes`** | Static — one mode (`Mode_1`) for every `VideoSourceToken`. `SetVideoSourceMode` is **not** a stub: it faults, see below. |
| **`GetSnapshotUri`**, both services | One canned URI for every profile. A real device gives each profile its own. |
| **Media1 `GetOSDOptions`** | Source identity is validated; every modeled source shares the same static option values. |

### 13.2 Fidelity gaps — a parser field nothing feeds

Audit §6.

- **Four PTZ attributes are not in oxvif's types, so the mock has nowhere to
  put them.** `onvif.xsd` gives `tt:PTZConfiguration` the optional `xs:int`
  attributes `MoveRamp`, `PresetRamp` and `PresetTourRamp`, and `tt:PTZNode`
  the optional `GeoMove` — `oxvif::PtzConfiguration` and `oxvif::PtzNode` parse
  none of the four. Deliberate: adding public fields is a breaking change, and
  unlike the `Pant` spelling defect none of these causes *silent data loss*,
  because nothing in the crate ever claimed to carry them. Read from the
  schema during the PTZ planning, 2026-07-31.
- **`VideoSourceMode/@Enabled` is not in oxvif's type.** The ONVIF schema marks
  the active mode with it; `oxvif::VideoSourceMode` has `token`,
  `max_framerate`, `max_resolution_*`, `encodings` and `reboot` only. This is
  why `SetVideoSourceMode` has no getter to answer it, and closing the gap means
  a public-API change, not a mock change.

### 13.3 Documented simplifications

- **No motion model.** `AbsoluteMove` and friends update position
  instantaneously; `MoveStatus` is always `IDLE`. There is no timer, so a
  `Monostable` relay does not auto-revert either — use the REST pulse hook.
- **Recording search scope.** FindRecordings snapshots all recordings or an
  IncludedRecordings subset. The mock advances a cursor and refreshes its lease
  on a successful poll. Results are available immediately. A completed snapshot
  stays available to EndSearch until lease expiry. Search state is transient and
  does not fire DeviceState persistence hooks.
- **Recorded events are derived, not stored.** The mock keeps no event
  history, so FindEvents reports `RecordingHistory/Recording/State`: on at each
  recording's `earliest`, off at its `latest` unless it is still recording, and
  an `Initialized` start-state event per recording when `IncludeStartState` is
  set. A non-empty `SearchFilter` is refused, as are `IncludedSources`, because
  the mock holds no topic set or source index to match. `GetMediaAttributes`
  omits Video/Audio/MetadataAttributes: no codec or resolution is stored per
  track. Metadata searches and actual recordings remain separate work.
- **Source crops only support zero origin.** Nonzero `Bounds/@x` or `@y` now
  faults; positive sizes may be clamped to the selected sensor. See §6.2.1.
- **Media1 `SetAudioEncoderConfiguration` refuses a body without `Multicast` or
  `SessionTimeout`** with the generic request fault (`s:Sender` / `ter:InvalidArgs`,
  reason `Invalid Args`).
  Both are *required* members of `tt:AudioEncoderConfiguration`, so a device
  validating the request rejects one that omits them — and oxvif omitted both
  until 0.15. Accepting it here would make the mock the one device on which the
  old, invalid request worked.
- **A Media2 `SetAudioEncoderConfiguration` never changes `SessionTimeout`.**
  `tt:AudioEncoder2Configuration` has no such member, so a Media2 write cannot
  express it; the stored value is preserved rather than cleared. `Multicast` is
  optional there: omission preserves the shared value, and a supplied complete
  block updates it. `UseCount` and the
  options list are the device's, not the caller's, and are never written.
- **`SetConfiguration` ignores `ForcePersistence`.** The configuration is always
  stored as if `true`. Real devices differ too widely on what `false` means —
  some keep the change until reboot, some until the session ends, some ignore
  the flag — for a pretend model to be better than none. `UseCount` is likewise
  left alone: it is the device's count of profiles referencing the
  configuration, not a field a caller sets.
- **A freshly created recording has no time bounds**, so `Earliest` / `Latest`
  are omitted rather than faked. The seeded recordings do carry bounds, so the
  distinction is observable.
- **Deleting a recording deletes its jobs.** A job pointing at nothing is not
  a state a device would report.
- **Media1 encoder options omit `H265`.** Deliberate: it lives only at
  `Options/Extension/Extension/H265`, and adding it changes what every caller
  sees. Media2 does advertise H.265, on sensor `VS_1` only.
- **`SetRelayOutputState` writes `logical_state`, but no ONVIF getter returns
  it.** `GetRelayOutputs` per spec does not carry live state. The value is
  observable from Rust via `server.device().read()`, and it drives event
  emission.
- **`SetVideoSourceMode` faults rather than reporting a success it cannot
  back.** It answered `<tr2:Reboot>false</tr2:Reboot>` until 0.15 while storing
  nothing — and, uniquely, **no getter in this crate could ever contradict
  that**: `GetVideoSourceModes` is static, and oxvif's `VideoSourceMode` type
  carries no active-mode field. An unfalsifiable success is the one answer a
  mock must not give, so it now returns `ter:ActionNotSupported` /
  `NotModelled-VSMODE-5813`. If your code calls this operation, expect a fault
  and treat it as "unsupported on this device", not as a bug.

### 13.4 Protocol surface not implemented

- HTTP Digest authentication of ONVIF requests (WS-Security `PasswordDigest`
  only). RTSP does use Digest.
- Multicast and secure RTP, RTSP inside HTTP, and audio, metadata and
  backchannel tracks. The video stream itself is served, over TCP or UDP and
  with a login when one is enforced: [§1.5](#15-video-mock-server-only).
- `Metadata`, `Analytics`, `AudioOutput` and `AudioDecoder` configuration types
  are rejected by Media2 `AddConfiguration` with
  `UnmodelledConfigType-CFG2-5542`, because `ProfileEntry` has no slot for them
  and `MediaProfile2` exposes none — so a success could never be observed.
  **`PTZ` was on that list until the PTZ family was wired**; it now binds like
  the other four, and `docs/done/ptz-wiring-plan-2026-07.md` §6.2 records why
  leaving it rejected was not an option once the slot existed.

---

### 13.5 Explicit acknowledgment-only policy

Media synchronization also validates the unique scoped profile selector after
opt-in. It never emits media or invalidates recorded reads; recorded write
receipts are not replayed. See the [Media synchronization guide](media-synchronization.md).

**Since 0.17:** classified operations refuse by default with `s:Receiver` and
first subcode `mock:UnmodeledEffect`. There are fifteen; `EventsSeek` and
`RecordingExport` joined after 0.18.0, when Events `Seek` and the recording
export family gained routes. For a workflow that needs only a receipt:

```rust
use oxvif::mock::{AckOnlyOperation, MockTransport};

let mock = MockTransport::new()
    .with_acknowledgment_only(AckOnlyOperation::EventsUnsubscribe);
```

| Selection | Receipt does not prove |
| --- | --- |
| `DeviceFactoryDefault` | Device state reset |
| `EventsUnsubscribe` | Subscription termination or queued-event removal |
| `EventsSynchronizationPoint` | Synchronization-event creation or delivery |
| `DeviceAuxiliaryCommand` | Execution of a Device auxiliary command |
| `PtzAuxiliaryCommand` | Execution or profile validation of a PTZ auxiliary command |
| `DeviceReboot` | Restart; the receipt explicitly states no reboot was performed |
| `DeviceFirmwareUpgrade` | Working upload endpoint or firmware upgrade |
| `DeviceSystemRestore` | Working upload endpoint or restored configuration |
| `EventsSubscribe` | Push subscription creation or notification delivery |
| `MediaSynchronizationPoint` | Media1 video/metadata stream synchronization |
| `Media2SynchronizationPoint` | Media2 video/metadata stream synchronization; independent of Media1/Events |
| `EventsRenew` | Subscription lifetime extension |
| `SearchEnd` | Search termination or expiration |
| `EventsSeek` | Pull-point repositioning or replay of stored events |
| `RecordingExport` | Any file written to storage; the job reports complete because nothing is transferred |

The same method is available on `MockServer::builder()`, `MetamorphTransport`
and `AdapterTransport`. Repeated calls accumulate selected operations; transport
clones copy policy independently while retaining existing shared device state.
`AckOnlyOperation::action()` names the exact Action URI; no global/suffix opt-in
exists. Events synchronization is distinct from Media synchronization.

Both refusal and acknowledgment leave state, change hooks, committed effects and
replay invalidation unchanged. Common XML/Action/body identity checks still run;
complete operation-field and subscription validation is not implied. Fault/auth
and caller-owned raw adapter responses retain precedence. Selection is not stored
in device snapshots. PTZ auxiliary retains its legacy command allowlist, not full
ProfileToken/field validation. Upload URIs, subscription references and timestamps
are fixture data; they do not identify working services or completed effects.
A selected export is more than a receipt: it still refuses an unknown recording
or storage token, and its job stays readable through `GetExportRecordedDataState`
until `StopExportRecordedData`. Jobs are runtime state, like search sessions,
and are not in device snapshots. At most 16 are live at once.
Capability responses remain static fixtures and may overstate modeled behavior;
full reconciliation is tracked under W17. Remaining operation contracts and
partially modeled effects still require review. See the
[policy checkpoint](done/mock-fidelity-ack-policy-preflight.md) and
`tests/mock_ack_policy.rs`; this is not a hardware-effect or conformance test.

## 14. Extending the mock

The full procedure is `CLAUDE.md` → *Adding a new ONVIF service*, step 5a–5c.
In short:

1. Add the action URI to the right `dispatch_*` arm in `src/mock/dispatch.rs`.
2. Add a `resp_<operation>()` or `handle_<operation>()` in
   `src/mock/services/<service>.rs`.
3. If the operation exists on **both** Media1 and Media2, it must read and
   write the same state. Put the state operation in `services/media.rs` and let
   each service render its own envelope — the shapes genuinely differ.
4. **Every `Set` needs a row in `tests/mock_roundtrip.rs`**, declaring `Works`,
   `Broken(audit §)` or `Static(audit §)`.
5. **Every token-taking operation needs a row in
   `tests/mock_token_discrimination.rs`**, declaring `Discriminates` or
   `Blind(audit §)`, naming two tokens the fixture disagrees on.

Steps 4 and 5 are not optional and `Broken` is a legitimate answer — what is
not legitimate is no row. Nothing else in the codebase distinguishes
"deliberately static" from "not wired up yet", which is how five instances of
that class reached users before the tables existed.

Routing is enforced automatically: a client method whose action has no dispatch
arm fails `mock_handles_every_action_the_client_can_send`, or, for the clients
that assemble their action at run time, `dynamic_actions_are_routed_as_declared`.
0.18.0 shipped 35 actions without a mock route: the Analytics service, most
audio configuration operations, recording export, timeline search, the Media1
compatible encoder list and event `Seek`. All are routed now, and no entry in
`src/mock/dispatch.rs` is declared `Unrouted`. A gap found later is declared
there, answers `Not implemented`, and turns the test red once it is wired until
the entry is removed or marked `Routed`. **Payload is not** checked —
give the handler a plausible response, because nothing checks that for you.
Each of the 35 has a public-client test asserting the parsed payload:
`tests/mock_scoped_clients.rs`, and `tests/mock_roundtrip.rs` for the six audio
writes.

The candidate scopes `GetOSD`, PTZ `GetNode`/`GetConfiguration`, and Recording `GetRecordingJobState` selectors to their direct qualified operation fields. Duplicate or nested scalar selectors refuse; Header/extension decoys cannot supply identity. Existing missing/unknown operation faults remain. OSD and PTZ renderers escape stored strings; OSD text ordering/image nesting and recording-token escaping are corrected. This does not complete OSD writes, PTZ motion or recording lifetimes.

EP1 historically shared one instance filter/queue. EP2 replaces that model with independent pull points; see the lifecycle notes below. IO tokens remain XML-escaped and successful operations notify after releasing state and subscription locks.

### Modeled OSD CRUD (OS1)

Media1 OSD creation and replacement validate a scoped candidate and its existing
video-source configuration. Set rejects a changed source binding. Total capacity
is eight per source (including images); Plain/Date/Time/DateAndTime limits are
7/1/1/1. Replacement excludes itself. Quota checks, unique token allocation and
commit share one lock. Unknown/invalid/over-capacity writes preserve state, the
counter and notification count. Successful writes notify once and invalidate
built-in replay GetOSD/GetOSDs; options and unrelated recordings remain intact.

Text/Image, named/custom positions, finite coordinates, font size 8–72, advertised
date/time formats, plain text and font color are modeled. Font transparency accepts
integer levels 0–255. Background color, temporary text and unmodeled write fields
or extensions return an explicit mock refusal. Missing date/time formats use the
advertised defaults. Image URIs are stored without downloading/decoding; the
options URN is a synthetic reference. Optional persistent=true is normalized to
the existing default state, not a separate field. The host owns durable storage
through the change hook; this does not prove physical overlays or reboot behavior.

The existing GetOSD legacy unknown-token fault remains outside OS1's fault audit.
Client round trips now retain custom coordinates and standard color/persistence
attributes; legacy child-form parsing remains for compatibility. Full programme
scope and evidence: [OS1 record](done/mock-fidelity-osd-crud.md).

### Pull-point lifecycle (EP2)

Create a subscription before emitting IO events, then pass its returned URL to
PullMessages, Renew and Unsubscribe. The service URL alone is not a subscription.
Each subscription owns a namespace-resolved ConcreteSet filter, sequence and
128-event queue. Four can be live concurrently. IO ingress fans out to existing
live subscriptions during successful lifecycle operations; a newly created point
does not receive historical ingress. Slow-consumer overflow returns an explicit
mock policy fault until that point is removed; other points continue independently.

Lifetimes support integer PT hours/minutes/seconds and exact UTC
YYYY-MM-DDTHH:MM:SSZ, with a remaining lifetime of 1–3600 seconds (default 60).
Pull timeout is 0–60 seconds; delivery is immediate, without actual timeout pacing.
Positive MessageLimit values are capped at 128. Empty queues produce one
synthetic motion/rule event, which may be filtered out. Pull preserves at least
the requested timeout as remaining lifetime. This is a bounded simulation.

Unknown/expired endpoints, invalid times and overflow return Sender/mock:RequestPolicy;
capacity returns Receiver/mock:RequestLimit; unsupported filter/policy settings
return Sender/mock:UnmodeledEffect. These are mock policies, not a claim of complete
WS-Notification fault semantics. Filters support the four advertised literal
topic paths and unions; full XPath, content filters and subscription policy are
not modeled. Push, synchronization initialization and persistence are not implemented.
Renew/Unsubscribe receipt opt-ins still deliberately return receipts without effects.

Built-in Metamorph chains defer lifecycle operations to live state even when a
recorded response exists. Public RequestCtx construction is unchanged; built-in
transports carry endpoint identity privately. Direct custom chains without an
endpoint cannot address a pull point. DeviceState.event_filter is retained as an
unused legacy field; event_seq counts synthetic selections and wraps at u64::MAX.
