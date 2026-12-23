# HTTP service

[English](http-service.md) | [繁體中文](http-service_zh.md)

`oxvif serve` makes the cameras registered with the oxvif CLI available to
other programs as HTTP/JSON. It is meant for backends that are not written in
Rust, and for test suites that need simulated cameras.

The service reads from cameras and never changes them. It does not relay video:
a caller gets the RTSP address and connects to the camera itself.

| Section | Contents |
| --- | --- |
| [Quick start](#quick-start) | Token, start, first request |
| [Endpoints](#endpoints) | What can be read |
| [Answers and errors](#answers-and-errors) | Envelope, status codes, `reason` |
| [Many cameras at once](#many-cameras-at-once) | Health of a Group or View |
| [Events](#events) | Server-sent events, gaps, reconnecting |
| [Generated clients](#generated-clients) | OpenAPI document and tested generators |
| [Camera credentials](#camera-credentials) | Credential store or a directory of secrets |
| [Limits](#limits) | Concurrency, sessions, wrong passwords |
| [Simulated cameras](#simulated-cameras) | `--mock` for tests |
| [Control from a test](#control-from-a-test) | Reset, prepare, let fail, inspect |
| [Running it](#running-it) | Ready line, log, shutdown, other machines |
| [Started by another program](#started-by-another-program) | Cameras and the request to stop over standard input |
| [Security boundaries](#security-boundaries) | What is protected and what is not |

## Quick start

The service needs a token of at least 16 visible ASCII characters in a file.
Every program that knows the token can read every registered camera, so keep the
file readable by the service account only.

```sh
openssl rand -hex 32 > oxvif-token
chmod 600 oxvif-token
oxvif device add front-door --target 192.168.1.100
oxvif device credential set front-door --username viewer --password-stdin
oxvif serve --token-file oxvif-token
```

In another terminal:

```sh
curl -H "Authorization: Bearer $(cat oxvif-token)" http://127.0.0.1:8787/v1/devices/front-door/info
```

Devices are addressed by their registry ID. No endpoint accepts an address, so
the service cannot be used to reach other hosts. Changes made with the CLI, such
as a new device, address or password, apply to the next request without a restart.

## Endpoints

| `GET` | Answer |
| --- | --- |
| `/healthz` | The process answers. The only endpoint without a token; it does not contact a camera. |
| `/openapi.json` | The contract of this version. |
| `/metrics` | Counters for a [monitoring system](http-service-deployment.md#monitoring). |
| `/v1/devices` | Registered cameras. Does not contact them. |
| `/v1/devices/{id}` | One registered camera. Does not contact it. |
| `/v1/devices/{id}/info` | Manufacturer, model, firmware, serial number. |
| `/v1/devices/{id}/capabilities` | ONVIF services the camera offers. |
| `/v1/devices/{id}/profiles` | Media profiles with configured video settings. |
| `/v1/devices/{id}/stream-uri?profile=TOKEN` | RTSP address of one profile, without credentials. |
| `/v1/devices/{id}/snapshot?profile=TOKEN` | Still image of one profile: JPEG, PNG or BMP. |
| `/v1/devices/{id}/health` | The checks of `oxvif health`. |
| `/v1/devices/{id}/events` | [Events](#events) as they happen. |
| `/v1/groups/{id}/health` | The checks for [every camera of a Group](#many-cameras-at-once). |
| `/v1/views/{id}/health` | The same for a View. |

`profile` is required. A camera with several lenses answers for its first lens
when it is asked without a profile, and nothing in that answer shows it.

Media1 or Media2 is selected per camera. `--media-service media1` or `media2`
selects one for all of them.

## Answers and errors

```json
{
  "ok": true,
  "data": { "manufacturer": "…", "model": "…" },
  "warnings": [],
  "meta": { "request_id": "5f…-12", "device_id": "front-door", "elapsed_ms": 84 }
}
```

A snapshot has the image itself as body. Errors are always JSON:

```json
{
  "ok": false,
  "error": {
    "code": "DEVICE_CONNECTION_FAILED",
    "message": "…",
    "reason": "device_auth_rejected",
    "retryable": false
  },
  "meta": { "request_id": "5f…-13", "device_id": "front-door", "elapsed_ms": 61 }
}
```

Fields without a value are left out, never `null`. Within `/v1`, fields, codes
and reasons may be added; clients have to accept values they do not know. A
breaking change gets a new path prefix.

| Status | `reason` | Who has to act |
| --- | --- | --- |
| 400, 404, 405 | | The caller: argument, device ID, profile token or method. |
| 401 | | The caller: the service token is missing or wrong. |
| 421 | | The caller: the `Host` header is neither a loopback name nor one from `--allow-host`. |
| 502 | `device_auth_rejected` | The camera refused the stored login. Not a problem of the service token. |
| 502 | `device_fault` | The camera answered with a SOAP fault. `error.fault` holds its code. |
| 502 | `device_response_invalid` | The camera sent something that is not a usable answer. |
| 502 | `device_unreachable` | No connection to the camera. |
| 504 | `device_timeout` | The camera did not answer in time. |
| 503 | `busy` | Too many requests. Wait for `Retry-After` and try again. |
| 503 | `credential_unavailable` | The operator: the stored password cannot be read. |

`retryable` says whether the same request can succeed later without a change.
A failed health check is not an error: the answer is 200 with `healthy: false`.

## Many cameras at once

`/v1/groups/{id}/health` checks every member of a Group, and `/v1/views/{id}/health`
every camera that a View selects now. Groups and Views are managed with the CLI,
see its [guide](oxvif-cli.md).

```sh
curl -N -H "Authorization: Bearer $(cat oxvif-token)" http://127.0.0.1:8787/v1/groups/outside/health
```

```text
{"ok":true,"data":{"healthy":true,…},"warnings":[],"meta":{"request_id":"5f…-20","device_id":"front-door","elapsed_ms":740}}
{"ok":false,"error":{"code":"DEVICE_CONNECTION_FAILED","reason":"device_unreachable",…},"meta":{"request_id":"5f…-20","device_id":"yard","elapsed_ms":10022}}
```

The answer has one line for each camera, in the order in which the checks finish.
A line is what `/v1/devices/{id}/health` would answer, so one camera that fails
does not spoil the others. The status is 200 as soon as the Group is found.

The answer is complete when it ends normally. If the connection breaks before that,
HTTP libraries report an error; `curl` ends with exit code 18.

These checks wait for their turn instead of failing as `busy`. Together they use
at most half of `--max-concurrent`, so other requests keep getting answers.

## Events

`/v1/devices/{id}/events` is a stream of server-sent events that stays open:

```sh
curl -N -H "Authorization: Bearer $(cat oxvif-token)" http://127.0.0.1:8787/v1/devices/front-door/events
```

```text
id: 5f…-41
event: notification
data: {"delivery":"live","topic":"tns1:VideoSource/MotionAlarm","utc_time":"2026-12-22T08:00:00Z","source":[…],"data":[{"kind":"simple","name":"IsMotion","value":"true"}],…}
```

| `event` | Meaning |
| --- | --- |
| `notification` | What the camera reported. `delivery` is `live`; after an interruption also `recovered` for an earlier event the camera had kept, or `snapshot` for a present state. |
| `event_gap` | Events may be missing or repeated from here on. Treat what you derived from earlier ones as outdated. `reason` says why. |
| `event_resumed` | Events arrive again after a gap. |

All clients of a camera share one subscription, because cameras allow only a few.
It starts with the first client and ends about five seconds after the last one.
If it cannot start, the answer is an error like that of any other endpoint.

When a connection breaks, send the last `id` as `Last-Event-ID`. The stream then
continues after that event. If the service no longer knows it, because it was
restarted or more than 512 events or 1 MiB ago, the stream starts with an
`event_gap` and the events that are still known.

If the camera stops answering, the service keeps trying, with pauses of up to a
minute, as long as a client is connected. A line with a colon arrives every 15
seconds when nothing happens; a client that sees nothing for longer has lost its
connection. A client that reads too slowly is disconnected, and the others are
not affected. Waiting for events does not count towards the [limits](#limits).

ONVIF guarantees neither order nor delivery. Do not use this stream as the only
trigger of something that must not be missed.

## Generated clients

The document at `/openapi.json` is OpenAPI 3.0.3. It is also part of the release
archives and packages as `schema/oxvif-service-v1.openapi.json`. These generators
were run against it and the result was compiled and used against the service:

| Generator | Result |
| --- | --- |
| openapi-generator 7.28.0, Python | Types, error branches and images work. |
| openapi-generator 7.28.0, C# | Types, error branches and images work. |
| NSwag 14.8.0, C# | Works with `/GenerateOptionalPropertiesAsNullable:true`. Without it a missing number becomes `0`. |

Generators usually do not cover the snapshot's three media types as separate
types; the body is a file or stream in each of them. They do not support event
streams at all; the programs below show how to read one. The answer of a Group or
View check is a file or stream like an image; read it line by line.

Complete programs without a generator, using only the standard library:
[Python](../crates/oxvif-cli/examples/http-service/python) and
[C#](../crates/oxvif-cli/examples/http-service/csharp).

## Camera credentials

By default the service reads passwords from the operating system's credential
store, as the CLI does. Most servers have no unlocked Secret Service. For these,
name a directory that another tool fills:

```sh
oxvif serve --token-file oxvif-token --credentials-dir /run/oxvif-credentials
```

| File | Content |
| --- | --- |
| `device.ID` | Password of the device with this registry ID. |
| `device.ID.username` | User name. Needed only when the registry holds no login for the device. |
| `profile.ID` | Password of a credential profile that devices use. |

Each file holds one value; a line break at the end is ignored. This matches
systemd credentials and secrets mounted into a container. oxvif only reads the
directory, and reads it for every request, so a new password needs no restart.
The files are as safe as their permissions: oxvif does not encrypt or check them.
Without this option there is no fallback to files.

`OXVIF_USERNAME` and `OXVIF_PASSWORD` have no effect on the service. They would
be sent to every camera that has no login of its own.

## Limits

| Limit | Default | Option |
| --- | --- | --- |
| Simultaneous requests to one camera | 2 | `--max-per-device` (1–16) |
| Simultaneous requests to all cameras | 32 | `--max-concurrent` (1–256) |
| Waiting for a turn before the answer is `busy` | 5 s | |
| Each step with the camera | 10 s | `--timeout` |
| Connections | 512 | |
| Connection without a request | 75 s | |

The per-camera default is an assumption. It has not been calibrated on real
cameras; lower it if a camera fails under load.

The first request to a camera opens a session, which later requests share for up
to five minutes. A refused login is not sent again for one minute, then for up to
15 minutes, because cameras lock an account after a few wrong passwords. A
changed password is used at once.

`--timeout` applies to each step: opening a session, reading, and downloading an
image. A request that needs all three can take longer.

## Simulated cameras

`--mock` starts the cameras of a TOML file and serves these instead of the
registered ones. Your registry and credential store are not opened.

```toml
schema_version = 1

[[devices]]
id = "front-door"

[[devices]]
id = "yard"
model = "Dome 2"
```

```sh
oxvif serve --mock cameras.toml --token-file oxvif-token --listen 127.0.0.1:0
```

Ports are free ones unless the file sets them, so several test runs can work side
by side. The [Mock Fleet guide](mock-fleet.md) describes the file, and how to
offer the simulated cameras to a VMS.

## Control from a test

With `--mock`, a test suite in any language can prepare the cameras, let requests
fail, and see what its program sent. The program under test connects to the camera
itself; its address is `target` in `/v1/devices/{id}`. Opened in a browser, the
host and port of that address show the
[settings page](mock-server.md#104-settings-page-mock-server-only) of the camera,
for changes by hand.

| Request | Effect |
| --- | --- |
| `POST /v1/mock/reset` | All cameras return to their state at startup. Injected faults, recorded requests, subscriptions and login pauses are gone. |
| `GET /v1/mock/devices/{id}/state` | What the camera is made of. |
| `PUT /v1/mock/devices/{id}/state` | Replaces it, as if the camera had been restarted with it. |
| `POST /v1/mock/devices/{id}/faults` | The next request whose SOAP action ends with `action` fails, once. |
| `DELETE /v1/mock/devices/{id}/faults` | Drops faults that have not been used. |
| `POST /v1/mock/devices/{id}/digital-inputs/{token}` | `{"state": "active"}`, `"inactive"` or `"pulse"`. The camera sends an event. |
| `GET /v1/mock/devices/{id}/requests` | The SOAP requests that arrived, oldest first. |
| `DELETE /v1/mock/devices/{id}/requests` | Forgets them. |

Call `reset` before each test. To change a camera, read its state, modify it and
send it back:

```sh
AUTH="Authorization: Bearer $(cat oxvif-token)"
curl -X POST -H "$AUTH" http://127.0.0.1:8787/v1/mock/reset
curl -H "$AUTH" -H "Content-Type: application/json" \
  -d '{"action": "GetProfiles", "code": "ter:NotAuthorized", "reason": "Injected"}' \
  http://127.0.0.1:8787/v1/mock/devices/yard/faults
```

`PUT` also takes the TOML of a `state_file` with `Content-Type: application/toml`.
Fields that are left out get the factory value. **The state is the internal model
of this oxvif version and can change in any release**, unlike the rest of `/v1`.
Keep prepared states next to the tests, and pin the version of oxvif.

The latest 1000 requests of a camera are kept, up to 8 MiB; `dropped` counts older
ones. Password digests and nonces are masked. Requests that the service itself
sends to the camera are recorded too.

Without `--mock` these paths do not exist. The simulated cameras do not check the
login, so inject `ter:NotAuthorized` to test a refusal.
[`mock_service.py`](../crates/oxvif-cli/examples/http-service/python/mock_service.py)
wraps all of this for Python's `unittest`, and
[`test_your_client.py`](../crates/oxvif-cli/examples/http-service/python/test_your_client.py)
uses it.

## Running it

When the service accepts requests, it prints one line to standard output:

```json
{"event":"ready","mode":"gateway","url":"http://127.0.0.1:8787","version":"0.19.0"}
```

Read `url` from it when you use port 0. Startup errors appear in the format
selected with `--output`, with the exit codes of the CLI.

Standard error gets one JSON line per request, unless `--quiet` is set:

```json
{"unix_ms":1798000000000,"request_id":"5f…-13","method":"GET","endpoint":"/v1/devices/{id}/info","device_id":"front-door","status":502,"elapsed_ms":61,"reason":"device_auth_rejected"}
```

Ctrl+C or SIGTERM stops the service. It ends the event streams, unsubscribes from
the cameras, and gives running requests ten seconds to finish.

To start the service with a server, reach it from other machines, or monitor it,
see [Running the HTTP service permanently](http-service-deployment.md).

## Started by another program

A program with a camera list of its own, such as a desktop application, can start
the service as a child process and hand over its cameras. The registry and the
credential store of the user are not opened, and no password reaches a file.

```sh
oxvif serve --token-file oxvif-token --cameras-stdin --control-stdin
```

With `--cameras-stdin` the first line of standard input is one JSON document:

```json
{"schema_version": 1, "devices": [{"id": "front-door", "name": "Front door", "target": "192.168.1.100", "username": "viewer", "password": "…"}, {"id": "yard", "target": "https://192.168.1.101/onvif/device_service"}]}
```

| Field | Meaning |
| --- | --- |
| `id` | The ID in the paths of the service: lowercase letters, digits, `-` and `_`. |
| `target` | Address of the camera, as for `oxvif device add --target`. A login in the URL is refused. |
| `name` | Display name. Optional. |
| `username`, `password` | Login of the camera. Optional, and only together. |

A document holds 1 to 1024 devices and at most 4 MiB. The service waits ten
seconds for it. A refused document ends the service with an error that names the
device and the cause, but repeats neither a target nor a password. The cameras
cannot change while the service runs: start it again with a new document.

With `--control-stdin` the service also stops when standard input gets a line
`stop`, or ends. So the service does not outlive the program that started it, and
it can be stopped in an orderly way on Windows, where a process without a console
gets no Ctrl+C. It then takes up to ten seconds to end. The option works with
registered and simulated cameras too.

An executable that supports both options marks the command with
`"hosted_service": "serve_stdin_v1"` in `oxvif describe --grammar --output json`.

## Security boundaries

- By default the service listens on loopback only. Other programs and web pages on
  the same machine can reach it there too, so the token is always required, the
  `Host` header is checked, and no CORS headers are sent.
- It refuses to listen on another address without [encryption](http-service-deployment.md#access-from-other-machines).
  `--behind-tls-proxy` is a statement of the operator that oxvif cannot check.
- The token is compared in constant time and is accepted only in the
  `Authorization` header. Query parameters end up in logs.
- User names and passwords in a camera's URIs are removed. A camera that puts a
  secret into the path or query of an address does reveal it to the caller.
- Answers and logs contain no password and no token. The log holds the registry
  ID, never an address.
- There are no users or roles: the token gives access to all registered cameras.
- A `--mock` process that is killed leaves a small `oxvif-mock-*` directory in the
  system's temporary directory. It holds no secret.
- A `--cameras-stdin` process that is killed leaves a directory `oxvif-serve-*`
  there, with the names, addresses and user names of its cameras, but no password.
