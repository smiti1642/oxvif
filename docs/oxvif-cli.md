# oxvif CLI

Professional command-line operations for ONVIF devices, designed for both
interactive operators and automated Agents.

**English** | [繁體中文](oxvif-cli_zh.md)

## Quick navigation

| Section | Purpose |
| --- | --- |
| [Overview](#overview) | Scope, audience, and read-only boundary. |
| [Installation](#installation) | crates.io, source, and native-package installation guidance. |
| [Synopsis and global options](#synopsis) | Command shape, selectors, timeouts, retries, TLS, and output flags. |
| [Quick start](#quick-start) | Read a device by address or set it up for repeated use. |
| [Device inventory](#device-inventory) | Registry paths, backup, restore, and validation. |
| [Network discovery](#network-discovery) | Scans, interfaces, snapshots, filters, and enrichment. |
| [Bulk import](#fingerprinted-bulk-import) | Reviewable plan/apply workflow and fingerprints. |
| [Groups and Views](#groups-and-views) | Static and dynamic fleet selection. |
| [Credentials](#credentials) | Native stores, headless use, and secret-handling rules. |
| [Read-only diagnostics](#read-only-diagnostics) | Device, media, PTZ, health, and ephemeral targets. |
| [Maintenance workflows](#maintenance-workflows) | Snapshot downloads, layered diagnosis and configuration comparison. |
| [Shareable diagnostics](#shareable-diagnostics) | Single-file JSON reports for diagnosis and config validation, without credentials or addresses. |
| [Event watch](#event-watch) | Watch one camera with a terminal summary or live JSONL. |
| [Fleet diagnostics](#fleet-diagnostics) | Bounded concurrency and deterministic aggregation. |
| [Agent contract](#agent-and-automation-contract) | Embedded guidance and command descriptors. |
| [Output and exit codes](#output-formats) | JSON/JSONL schemas, completion, and process status. |
| [Environment variables](#environment-variables) | Supported automation inputs and configuration paths. |

## Overview

`oxvif-cli` is the command-line interface for the [`oxvif`](../README.md)
ONVIF client library. The Cargo package is named `oxvif-cli`; the installed
executable is named `oxvif`.

The CLI provides:

- a local registry of devices identified by stable, operator-assigned IDs;
- retained WS-Discovery snapshots with filtering and enrichment;
- static Groups and dynamic Views for large camera fleets;
- read-only device, media, PTZ, and health diagnostics;
- native operating-system credential storage;
- secure interactive setup and concise daily-operation commands;
- deterministic JSON and JSONL contracts for Agents and automation; and
- typed errors with stable process exit codes.

The CLI reads ONVIF device state for diagnostics. Registry, Group, View,
credential, and snapshot commands modify local CLI state.

## Installation

Install the latest published version from crates.io:

```sh
cargo install oxvif-cli --locked
oxvif --version
```

Install the current workspace to try unreleased changes on `master`:

```sh
cargo install --path crates/oxvif-cli --locked
oxvif --version
```

APT and Homebrew packages are distributed only through channels explicitly
listed in the project [`README`](../README.md#command-line-interface) after
independent install/remove verification. Until a native channel is listed, use
crates.io or a checksum-verified portable artifact from the matching GitHub Release. The
platform verification summary is in the [0.19.0 release notes](releases/0.19.0.md#dependencies-and-verification).

Confirm the available command surface after installation:

```sh
oxvif --help
oxvif describe
```

## Synopsis

```text
oxvif [GLOBAL OPTIONS] <COMMAND> [COMMAND OPTIONS]
```

The primary command groups are:

| Command | Purpose |
| --- | --- |
| `inspect` | Query an ONVIF address once with optional, temporary credentials. |
| `setup`, `auth` | Securely onboard a device or update its native credential. |
| `info`, `test`, `health` | Run common diagnostics against a positional or current device. |
| `profiles`, `stream`, `snapshot` | Use common media operations without the canonical namespace. |
| `list` | List saved IP cameras with cached identity; no camera connection is made. |
| `devices`, `groups`, `views` | List local inventory with concise plural commands. |
| `agent` | Print version-matched guidance for AI Agents. |
| `describe` | List commands or describe a command as human-readable text or structured data. |
| `device` | Manage saved devices and run device-level diagnostics. |
| `discover` | Scan the network and manage retained discovery snapshots. |
| `group` | Manage static device collections and Group-local aliases. |
| `view` | Manage dynamic, filter-based device collections. |
| `credential` | Manage reusable credentials outside the registry. |
| `media` | Inspect media profiles and obtain read-only media URIs. |
| `ptz` | Inspect PTZ status and presets without moving the camera. |
| `health` | Run read-only device health diagnostics. |
| `use`, `current` | Manage the ambient device selection for interactive sessions. |
| `completion` | Generate Bash, Zsh, Fish, or PowerShell completion. |
| `serve` | Offer registered, supplied or simulated cameras to other programs over HTTP/JSON. See the [HTTP service guide](http-service.md). |

Use `oxvif <command> --help` for the authoritative syntax of an installed
version.

## Global options

| Option | Description |
| --- | --- |
| `--output table\|json\|jsonl` | Select terminal, JSON, or newline-delimited JSON output. The default is `table`. |
| `--json`, `--jsonl` | Human shorthands for `--output json` and `--output jsonl`. |
| `--line-numbers absolute\|relative\|hybrid\|off` | Override interactive navigation numbers for this process; default `hybrid` unless saved. No effect on plain tables or JSON. See [line-number settings](cli-maintenance.md#line-number-settings). |
| `--device <ID>` | Select one saved device by canonical ID or `group/local-alias`. |
| `--group <ID>` | Select every explicit member of a static Group for fleet diagnostics. |
| `--view <ID>` | Select every current match of a dynamic View for fleet diagnostics. |
| `--jobs <N>` | Set fleet concurrency. The default is 16 and the maximum is 64. |
| `--non-interactive` | Disable prompts and GUI interaction; fail if required input is unavailable. |
| `--timeout <DURATION>` | Bound each network attempt. Supported units are `ms`, `s`, and `m`; the default is `10s`. |
| `--retries <N>` | Retry transient transport failures up to `N` times with bounded backoff. Authentication rejection, invalid input, deterministic SOAP faults, and parse/schema failures are not retried. The default is zero. Discovery retries each selected interface; it does not duplicate a successful full scan. |
| `--clock-sync <POLICY>` | `auto` (default) reads device time when credentials are present and the SOAP mode uses UsernameToken. `always` requests a clock read and `never` disables synchronization. Synchronization adjusts the client timestamp. |
| `--soap-auth <MODE>` | Select `combined` (default), `digest` or `ws-security` for SOAP device requests. |
| `--media-service <SERVICE>` | Select `media1`, `media2` or `auto` for profile, URI, diagnosis, inventory and Health media reads. Omit for the legacy Media1 workflow. |
| `--rtsp-probe <MODE>` | Opt in to RTSP with `diagnose`. `describe` inspects SDP and codec, and `packet` adds interleaved RTP observation and TEARDOWN. |
| `--ca-certificate <FILE>` | Add a PEM CA certificate or bundle to platform trust roots. Repeat for multiple bundles. Invalid/empty bundles and private keys are rejected; normal chain and hostname verification remain enabled. |
| `-v`, `--verbose` | Increase diagnostic verbosity; repeat for additional detail. |
| `-q`, `--quiet` | Suppress non-essential diagnostics. |
Health retries the entire report only when every failing check is HTTP-related
and every observed transport failure is transient. Discovery enrichment uses the
same typed transport policy per record; a successful scan, including an empty
one, is not repeated. The default retry count remains zero.

`--timeout` also configures the inner HTTP deadline, so values above ten seconds
extend it as well as the outer attempt budget. SOAP bodies are limited to 4 MiB;
an oversized response is a non-retryable resource refusal. JSON envelope v3 and
the timeout scope for a whole diagnostic/Health attempt remain unchanged.


Root selectors such as `--device`, `--group`, and `--view` are written before
the command. An ephemeral `--target` is a command-level option and is written
after the command:

```sh
oxvif --device front-door device info --output json
oxvif device info --target 192.168.1.100 --output json
```

With `--media-service`, `media profiles` returns an object containing
`media_service`, `endpoint_source`, `attempts` and `profiles`. URI results include
`media_service` and preserve the selected service's native URI fields. Auto
prefers advertised Media2 and falls back after an absent endpoint or explicit
unsupported-action Fault. JSON and JSONL use envelope schema v3.

`--ca-certificate` applies consistently to setup/refresh, single-device
diagnostics, health, discovery enrichment, and fleet items. `-vv` reports only
the number of configured bundles; it does not print certificate contents. The
CLI intentionally has no insecure-certificate or hostname-bypass option.

`-v` retains concise command/completion metadata on stderr. `-vv` also reports
Session stages, clock offset and service URL sources, actual operation attempts,
retry classes and delay. These are SOAP/operation attempts, not Digest HTTP
exchange counts. Diagnostic, whole-Health, enrichment and maintenance-stage retry
units remain separate; maintenance now shares the bounded exponential delay and
deterministic jitter. Detailed entries are buffered until execution finishes,
sorted by device identity and labeled with anonymous indices. Each device retains
at most 128 entries, and at most 1,024 devices are retained; omissions are explicit.
Raw URLs, bodies and Fault text are excluded from these diagnostic lines.
JSON/JSONL stdout and its closed v3 metadata schema remain unchanged.

## Quick start

For a one-time read by IP address, hostname, or ONVIF device-service URL, run:

```sh
oxvif inspect 192.168.1.100 --username admin
```

In a terminal, the CLI prompts for the password without echo. With no
credentials supplied, it tries anonymous access. The default read returns
device information. Use `--read profiles`, `--read capabilities`, or
`--read services` for other data. The command does not open the local
registry or use the credential store.

Use `oxvif inspect 192.168.1.100 --username admin --password EXAMPLE` to
query in one line. Use `--password=VALUE` if the password starts with a
hyphen. An inline password may be visible in shell history and process
arguments.

To get a live RTSP URL, reuse a token returned by `--read profiles`:

```sh
oxvif inspect 192.168.1.100 --username admin --password EXAMPLE --read stream-uri --profile PROFILE_TOKEN
```

To script the same operation, pipe a password line from your secret provider
into `oxvif inspect 192.168.1.100 --read profiles --username admin
--password-stdin --output json --non-interactive`. You can also inject
`OXVIF_USERNAME` and `OXVIF_PASSWORD` into the command's environment.

Securely register, authenticate, verify, and select a device in one command:

```sh
oxvif setup 192.168.1.100 --name "Front Door"
```

`setup` suggests `front-door` as the immutable ID, then prompts for the ONVIF
username and a password without echo. It verifies the ONVIF connection before
writing local state, stores the secret in the native credential store, and
makes the device current. Daily operations are then concise:

```sh
oxvif info
oxvif test
oxvif health
oxvif profiles
oxvif stream
oxvif list
```

`front-door` remains the canonical ID even if its display name, target, tags,
or cached metadata later change. Passwords are never written to `devices.toml`.
Use `--no-verify` only when intentionally saving an unreachable device, and
`--no-use` when setup must not change the current selection.

With no target, setup discovers the local network and opens the interactive
device browser:

```sh
oxvif setup
```

Agents and unattended scripts must provide both the target and immutable ID:

```sh
oxvif setup 192.168.1.100 --id front-door --username admin --password-stdin --output json --non-interactive
```

The fully explicit canonical workflow remains available for scripts and
advanced composition:

```sh
oxvif device add front-door --target 192.168.1.100 --name "Front Door" --tag entrance
oxvif device credential set front-door --username admin --password-stdin
oxvif --device front-door device test --output json --non-interactive
```

## Device inventory

List and inspect saved devices:

```sh
oxvif list
oxvif devices
oxvif device show front-door
```

`list` is the concise human form of `device list`; `devices` remains a
compatible alias. Its table includes the current marker, immutable ID, display
name, address, cached manufacturer/model, firmware, and serial number. It reads
only the local registry and never waits for camera connections. Missing
identity fields are shown as `-`; run `oxvif device refresh <ID>` to update the
cache from a reachable camera. Agents should use the same complete structured
records through:

```sh
oxvif device list --output json --non-interactive
```

Interactive operators may select an ambient current device:

```sh
oxvif use front-door
oxvif current
```

Agents and unattended jobs should not rely on ambient state. They should pass
an explicit selector for every operation.

Set `OXVIF_CONFIG_DIR` to use an isolated registry, for example in tests,
containers, or independent Agent sessions. Registry updates are process-locked
and atomically replaced. Discovery records are stored separately under the
registry's `snapshots` directory.

Without an override, the configuration directory is:

| Platform | Directory |
| --- | --- |
| Windows | `%APPDATA%\oxvif` |
| Linux | `$XDG_CONFIG_HOME/oxvif`, or `$HOME/.config/oxvif` when `XDG_CONFIG_HOME` is unset |
| macOS | `$HOME/Library/Application Support/oxvif` |

The directory contains `devices.toml`, `devices.lock`, and retained records
under `snapshots/`. To back it up, first stop every oxvif process that may write
the registry, then copy the **entire directory** while preserving permissions.
Restore only while no oxvif process is running, and keep the failed/current
directory as a separately named rollback copy. `oxvif config path` reports the
resolved paths without writing them. After restore, run `oxvif config validate
--output json --non-interactive`; it parses the registry and every indexed
snapshot, and returns their counts. oxvif refuses to overwrite a registry whose
version or TOML structure it cannot validate. Unindexed `snapshots/*.json`
files produce an `ORPHANED_SNAPSHOT_FILE` warning and are never deleted
automatically; review backup and registry history before any manual cleanup.

## Network discovery

Run an ephemeral WS-Discovery scan:

```sh
oxvif discover
```

Bare `discover` is equivalent to an ephemeral `discover scan`; it never saves
a snapshot or registers a device automatically. In an interactive terminal it
opens a paged browser; redirected output and `--non-interactive` print the
deterministic Unicode-aligned table instead.

Discovery list, device details and onboarding screens use horizontal rules to
separate context, content and operation hints. Rules fit the terminal width.

While an interactive scan is running, oxvif updates one elapsed-time status
line once per second. The browser uses synchronized terminal frames and
line-level replacement to reduce flicker during navigation and filtering.

The browser starts at 12 devices per page, then sizes each page to the terminal
height on every redraw rather than using a fixed 12-row cap. Its key bindings are:

| Keys | Action |
| --- | --- |
| `j` / `k`, Down / Up | Move the selection. |
| `h` / `l`, Page Up / Page Down | Move one page backward or forward. |
| Ctrl+D / Ctrl+U | Move down/up half a page in the list or details (rounded down, at least one item or line). In live search, Ctrl+U still clears the query. |
| `gg` / `G`, Home / End | Jump to the first or last match (0.17 replaces the old single `g`). |
| `7j`, `3k`, `21G` / `21gg` | Counted movement or an absolute ordinal in the filtered list. |
| `/` | Enter live search mode across identity, addressing, registration, types, and scopes. |
| `c` | Clear the active filter. |
| `r` | Toggle a saved-device-only view. |
| `n` | Toggle an unregistered-device view, including incomplete records. |
| `A` | Restore all registration states. |
| `i` | Open the selected device's scrollable detail view; use the same navigation keys and press `i` or Esc to return. |
| Enter / `a` | Onboard the selected unregistered device through secure setup. |
| `q`, Esc, Ctrl-C | Leave the browser without changing the registry. |

Version 0.17 shares relative numbering, pending-sequence handling and a compact
mode/status line with manage and profile selection. See [Vim-style navigation](cli-maintenance.md#vim-style-navigation)
for the full contract, input-mode exceptions and Windows paste limitations; the new
bindings are not part of published 0.16.0 packages.

Onboarding opens an inline form in the same terminal screen for the device ID,
username, and masked password. Use Tab or Up/Down to change fields, Enter to
advance or submit, Ctrl-U to clear the active field, and Esc to return to the
discovery list without saving.

In 0.17, successful setup returns to the same list for another
addition. Verification errors are shown inline; retry retains ID/username but clears
the submitted password. Registration labels and active filters update without a new
scan. Manage uses Enter to select and `a` to add, without changing the global current
device. See [guided workspace](cli-maintenance.md#guided-workspace) for per-camera
state, saved-list search, retained error reports and export/compare continuity.

Registration is always explicit. Each row is `SAVED`, `NEW`, or `INCOMPLETE`
and shows the saved device ID when present. Already registered records and
records without a usable XAddr cannot be added from the browser. oxvif projects
manufacturer, hardware/model, firmware, and serial values advertised in ONVIF
scopes without authenticating. A missing value is shown as `Not advertised`;
snapshot enrichment obtains authoritative identity through authorized ONVIF
credentials.

Agents receive the same information as explicit fields rather than terminal
decoration: each record contains `registration_status` and, for saved devices,
`registered_device_id`. The `summary` object reports total, matched, saved, new,
and incomplete counts. `discover scan`, `discover list`, and `discover refresh`
accept `--query <TEXT>` with the same case-insensitive matcher as the browser's
`/` search. It covers endpoint UUID, types, scopes, all XAddrs, manufacturer,
model, firmware, serial number, registration aliases, and saved device ID:

```sh
oxvif --timeout 3s discover scan --filter registration=unregistered --output json --non-interactive
oxvif discover list factory-scan --filter registration=saved --query loading-dock --output json --non-interactive
```

Registration values accept `saved`/`registered`, `new`, `unregistered` (new plus
incomplete), and `incomplete`. Scan and refresh filters affect returned records;
a snapshot requested with `--save`, or replaced by refresh, still retains the
complete scan. `--query` likewise affects only the returned view, not the saved
snapshot. Registration is query-time registry state and is not accepted by
`device import`; import plans already expose `already_present` dispositions.

Retain a named snapshot for later inspection:

```sh
oxvif --timeout 3s discover scan --save factory-scan
oxvif discover snapshots
oxvif discover list factory-scan
```

Limit discovery to one or more local interfaces. An interface value may be a
local interface name or IPv4 address:

```sh
oxvif --timeout 3s discover scan --interface Ethernet --interface 192.168.1.20 --save factory-scan
```

Filter a retained snapshot or replace its records with a new scan:

```sh
oxvif discover list factory-scan --filter ip-cidr=192.168.1.0/24
oxvif --timeout 3s discover refresh factory-scan
```

Each snapshot has a monotonically increasing `generation`. Refresh atomically
replaces the record set and increments the generation. A scan or refresh never
registers devices automatically.

### Snapshot enrichment

Discovery normally identifies endpoints without authenticating. Enrichment
uses ONVIF credentials to add identity metadata such as manufacturer, model,
firmware, and serial number:

```sh
oxvif credential profile set factory-admin --username admin --password-stdin
oxvif discover enrich factory-scan --credential-profile factory-admin --filter ip-cidr=192.168.1.0/24 --jobs 16
```

Enrichment uses bounded concurrency and writes only identity metadata back to
the snapshot. It does not register devices.

Discovery filters support `registration`, `endpoint`, `uuid`, `type`, `scope`,
`xaddr`, `ip-cidr`, and advertised or enriched identity fields. The filter grammar is:

```text
field=value
```

Discovery filters, including `device import --filter`, accept no operator.
Repeated filters must all match. Operators apply only to [View filters](#dynamic-views).

## Fingerprinted bulk import

Bulk registration is a two-step plan/apply operation. Planning is read-only and
returns a fingerprint for the exact proposed change:

```sh
oxvif device import --from factory-scan --filter manufacturer=GeoVision --group taipei-f1 --credential-profile factory-admin --tag discovered --plan --output json
```

After reviewing the plan, apply the same inputs and supply its complete
fingerprint:

```sh
oxvif device import --from factory-scan --filter manufacturer=GeoVision --group taipei-f1 --credential-profile factory-admin --tag discovered --apply --expect-plan sha256:...
```

Always copy `sha256:...` from a fresh structured plan result. A changed
snapshot generation, filter, Group, tag, credential profile, or override file
invalidates the previous fingerprint. A mismatched apply is rejected before
the registry is modified.

Exceptional device IDs and Group-local aliases may be supplied in a versioned,
secret-free JSON document:

```json
{
  "version": 1,
  "devices": [
    {
      "endpoint": "urn:uuid:...",
      "id": "loading-bay",
      "alias": "cam-042"
    }
  ]
}
```

Pass the same document to both plan and apply:

```sh
oxvif device import --from factory-scan --overrides overrides.json --plan --output json
```

## Groups and Views

### Static Groups

A Group has explicit membership and is appropriate for physical sites, floors,
ownership boundaries, or maintenance batches:

```sh
oxvif group create taipei-f1 --name "Taipei F1"
oxvif group member add taipei-f1 front-door --alias cam-023
oxvif device show taipei-f1/cam-023
```

The qualified selector `taipei-f1/cam-023` resolves to exactly one canonical
device. Group-local aliases provide concise, unambiguous addressing in large
fleets.

### Dynamic Views

A View evaluates saved filters against current device metadata:

```sh
oxvif view create outdoor-geovision --filter tag=outdoor --filter manufacturer:contains=GeoVision --match all
oxvif view evaluate outdoor-geovision --explain --output json
```

Device filters support `id`, `name`, `target`, `uuid`, `manufacturer`, `model`,
`firmware`, `serial`, `tag`, and `ip-cidr`. The filter grammar is:

```text
field[:operator]=value
```

Supported operators are `eq` (the default), `neq`, `contains`, `prefix`, and
`in`. `in` takes a CIDR and applies only to `target` and `ip-cidr`; `ip-cidr`
accepts only `eq`, `neq`, and `in`. Multiple clauses use `--match all`
by default; use `--match any` for disjunction. `--explain` reports why each
device did or did not match.

Groups never imply credential inheritance. Assign credentials explicitly to a
device or through a credential profile.

## Credentials

Store a device credential without placing the password in command arguments:

```sh
oxvif auth front-door --username admin
oxvif device credential set front-door --username admin --password-stdin
oxvif device credential delete front-door
```

`auth` uses a no-echo prompt in an interactive terminal. Under
`--non-interactive`, supply `--password-stdin` or inject `OXVIF_PASSWORD` from a
trusted execution environment; the CLI never falls back to a prompt.

Create one reusable native secret and explicitly assign it to devices:

```sh
oxvif credential profile set factory-admin --username admin --password-stdin
oxvif device credential use-profile front-door factory-admin
oxvif credential profile list
```

Secrets are stored in Windows Credential Manager, macOS Keychain, or a Linux
Secret Service provider in the current D-Bus session. The registry contains
only non-secret references. Native-backend errors are mapped to
`CREDENTIAL_UNAVAILABLE` without forwarding backend text that could contain an
account identifier. A missing, locked, or denied backend never causes a
plaintext fallback. On a host without a credential store, `oxvif serve` can read
a directory of secrets that you name explicitly; see
[camera credentials](http-service.md#camera-credentials).

`OXVIF_USERNAME` and `OXVIF_PASSWORD` may be used for ephemeral automation and
direct targets when a trusted execution environment injects them. This is the
recommended non-persistent path for headless Linux/container sessions that do
not provide an unlocked Secret Service. The native credential lifecycle contract
passes in CI on Windows x64, macOS Intel/Apple Silicon, and Linux x86_64/aarch64;
Linux CI also verifies that a missing D-Bus session fails safely with
`CREDENTIAL_UNAVAILABLE`.

Owned password buffers created by the CLI and loaded from the credential store
are zeroized when dropped. This reduces ordinary process-memory lifetime but is
not a guarantee that every copy disappears immediately: environment blocks,
operating-system APIs, allocator internals, crash dumps, and protocol-library
copies can retain secret bytes. Treat the running process and diagnostic dumps
as sensitive, disable unnecessary dumps, and prefer short-lived least-privilege
camera accounts.

Never place a password in a command argument, target URI, log, override file,
or version-controlled configuration.

## Read-only diagnostics

### Device

```sh
oxvif info front-door
oxvif test front-door
oxvif --device front-door device test
oxvif --device front-door device info --output json
oxvif --device front-door device capabilities --output json
oxvif --device front-door device services --output json
```

### Media

```sh
oxvif profiles front-door
oxvif stream front-door
oxvif snapshot front-door
oxvif --device front-door media profiles --output json
oxvif --device front-door media stream-uri --profile Profile_1 --output json
oxvif --device front-door media snapshot-uri --profile Profile_1 --output json
```

Returned stream and snapshot URIs have URI userinfo removed.

If a quick `stream` or `snapshot` command omits `--profile`, the only available
profile is selected automatically. Multiple profiles produce a terminal choice
for an interactive human; `--non-interactive` fails and lists the accepted
tokens instead of guessing. Canonical media commands continue to require an
explicit profile.

### PTZ

```sh
oxvif --device front-door ptz status --profile Profile_1 --output json
oxvif --device front-door ptz presets --profile Profile_1 --output json
```

These commands inspect PTZ state; they do not move the camera.

### Health

```sh
oxvif health front-door
oxvif health front-door --details
oxvif --timeout 20s --device front-door health check --output json
```

`--details` shows every check, including passes and skips, its reason/detail and
elapsed milliseconds. It works for a single camera and Group/View results.
Without it, human output retains its compact summary and issues. `-v` remains
diagnostic logging; JSON/JSONL always retain the complete health report, and
`--details` changes neither their fields nor exit codes.

The default health check does not perform a write round-trip, media liveness
fetch, or raw exchange capture.

### Ephemeral targets

Use `inspect` for the quick-start reads. Other live commands that accept
`--target` can also connect directly with securely injected
`OXVIF_USERNAME` and `OXVIF_PASSWORD`:

```sh
oxvif device info --target 192.168.1.100 --output json --non-interactive
oxvif media profiles --target 192.168.1.100 --output json --non-interactive
```

## Maintenance workflows

Snapshot HTTP/1.1 header compatibility and bounded Digest handling are shared
with library health probes. Authentication is not downgraded after failure;
non-image responses remain explicit failures. See
[snapshot download limits](cli-maintenance.md#snapshot-download).

Version 0.17 provides `snapshot --save` / `media snapshot-save`,
`diagnose`, and `config export` / `config diff`. They use the shared human/Agent application layer
and do not modify camera configuration. See the [maintenance guide](cli-maintenance.md)
for examples, download/authentication limits, baseline format and manual acceptance.
Diagnosis offers a paginated name/token selector in interactive terminals and
summary-first reports (`-v` expands stages). JSON/JSONL and redirected calls never
prompt. The Agent guide describes additive selection reasons and
untested-stage reasons without changing schema v3. Maintenance root selectors and
execution options are accepted before or after the command.
Use `oxvif manage` for a [guided workspace](cli-maintenance.md#guided-workspace)
that retains device/profile context across operations. It requires a human terminal;
Agents continue to use individual commands and receive the same diagnostic assessment
and device-reported profile settings through structured output.

`diagnose` verifies ONVIF and snapshot delivery, not RTSP playback. Failed or
incomplete workflows can return exit `20` with retained `data.result` and
`ok=false`, without a top-level error. Complete configuration differences return
exit `0`; inspect `matches` and `changes`. File workflows require one device.

## Shareable diagnostics

```sh
oxvif diagnose --device front-door --share > diagnose.json
oxvif config validate --share > config-validation.json
```

`--share` writes one non-interactive JSON report. Diagnose one explicit
saved device or pass `--target`. Start with `primary_issue` and its
`next_step`, then review `checks`. A blocked check depends on an earlier
failure. A disabled check was outside the selected probe mode.
`complete` describes coverage, while `outcome` and `exit_code` report the
result. A nonzero exit can still produce valid JSON. Use a new filename
for shell redirection and check that the file parses before sharing it.

The report omits credentials, addresses, local paths and raw device
responses. Verbose logs are suppressed. Share-mode config validation
reads up to 16 MiB per file, 64 MiB across external snapshots, and
4,096 indexed or directory entries. It reports `scan_limit` on overflow.
See the [report schema](../crates/oxvif-cli/schema/shareable-diagnostic-v1.schema.json).

## Event watch

```sh
oxvif --device front-door events watch --duration 30s --topic VideoSource/MotionAlarm
oxvif --device front-door events watch --duration 1m --output jsonl --non-interactive
```

Watch one camera by saved ID or `--target`. The observation runs for 30 seconds
by default and accepts durations up to 60 minutes. The timer starts after the
device grants the subscription. Ctrl+C requests cleanup and ends the watch.
`--topic` selects one exact ONVIF topic path with an optional `tns1:` prefix.
The CLI requests that filter from the camera and checks the qualified topic on
received events.

Applications that start the CLI with a dedicated stdin pipe can opt in to
`--control-stdin`. Send a line containing `stop` or close the pipe to request
the same cleanup as Ctrl+C. Keep the pipe open for a timed observation. Read
the final summary and process exit status to confirm the outcome.

The terminal prints cumulative counts about once per second for up to 12 topic
groups. `--quiet` suppresses periodic counts. JSON prints the final summary.
JSONL emits `event_notification`, `event_gap`, and a final
`event_watch_summary` using envelope v3. Notifications carry a local sequence
number, device UTC time, and ordered Source, Key and Data items. A gap identifies
where continuity became uncertain. `device_loss_count: null` means the number
lost on the camera is unknown.

The client bounds each pull to 32 notifications and the local queue to 128
entries and 1 MiB of accounted notification bytes. If output falls behind,
pulling pauses while renewal continues. Output has a two-second write budget.
At the end of the observation, up to four seconds are available for draining
accepted events. If the output pipe cannot accept the summary, the CLI attempts
to report the outcome on stderr and exits 20. Exit 6 indicates partial delivery or
unconfirmed subscription cleanup. `complete` reflects locally observed gaps,
the stop reason and undelivered events. Camera-side loss can remain unknown.

## Fleet diagnostics

Use a Group or View selector to execute a diagnostic across multiple devices:

```sh
oxvif health --group taipei-f1 --jobs 16
oxvif health --view outdoor-geovision
oxvif --group taipei-f1 --jobs 16 health check --output jsonl --non-interactive
oxvif --view outdoor-geovision media profiles --output json --non-interactive
```

Fleet execution has bounded concurrency and always sorts results by canonical
device ID. JSONL emits one `fleet_item` record per device followed by one
`fleet_summary` record.

Fleet completion is represented as follows:

| Outcome | Exit code | Behavior |
| --- | ---: | --- |
| All items succeeded | `0` | Every result is successful. |
| Some items succeeded | `6` | Successful results are retained; inspect failed items and the final summary. |
| All items failed | `20` | The CLI emits the typed `FLEET_FAILED` error. |

Fleet selection never falls back to the ambient current device.

The `diagnose` workflow retains per-device reports even if all items
fail (exit `20`); the all-failed `FLEET_FAILED` rule above describes existing
diagnostics. See the [maintenance automation contract](cli-maintenance.md#automation-contract).

## Agent and automation contract

Root help contains a short Agent onboarding notice. Before operating devices,
an Agent should read the version-matched guide and command descriptors embedded
in the installed executable:

```sh
oxvif agent guide --output json
oxvif describe --output json --non-interactive
oxvif describe media.stream-uri --output json --non-interactive
oxvif describe --grammar --output json --non-interactive
```

The opt-in `--grammar` form returns `data.kind: command_grammar`. Clients can
check `grammar_version`, walk the command tree for completion and help, and
use the advertised console capabilities for direct targets and watch control.

The 0.17 structured output contract uses schema version 3. Automated callers
should:

1. discover the installed command surface with `describe`;
2. use an explicit device, Group, View, or direct target selector;
3. request `json` or `jsonl` and set `--non-interactive`;
4. enforce a suitable timeout and bounded fleet concurrency;
5. inspect both the process exit code and the structured error `code`; and
6. treat fleet exit `6` as partial success rather than discarding valid items.

`agent prompt` provides a compact prompt suitable for inclusion in Agent
instructions:

```sh
oxvif agent prompt
```

## Output formats

In 0.17, human table reports, verbose details and errors
render terminal control and bidirectional formatting characters as visible
escapes, such as `\u{1b}`. Line-oriented profile menus also escape embedded
newlines and tabs. Report layout retains newlines and tabs; this is not a
single-line guarantee for every data field. JSON/JSONL retain the original
values: parse structured output for automation, rather than copying display
escapes into profile tokens or device identifiers.

Full-screen menu and text rendering also escape directional formatting controls
before width measurement, truncation and wrapping; selection keeps the original data.

Schema version 3 is published with the CLI crate under `schema/` and attached
to release artifacts as `oxvif-envelope.schema.json` and
`command-descriptor.schema.json`. CI validates representative JSON and every
fleet JSONL line against the envelope schema, and validates all command
descriptors against the descriptor schema. Adding optional fields is
compatible; removing/renaming fields, changing their meaning/type, or changing
tag/exit semantics requires a new `schema_version`.

| Format | Intended use |
| --- | --- |
| `table` | Compact interactive terminal output. This is the default. |
| `json` | One stable structured success or error envelope. |
| `jsonl` | Streaming fleet output with one record per line and a final summary. |

Machine-readable stdout remains valid JSON or JSONL. Automation must consume
the structured fields rather than parse human-readable messages.

## Shell completion

Generate a completion script on stdout for installation by the user's shell or
package manager:

```sh
oxvif completion bash
oxvif completion zsh
oxvif completion fish
oxvif completion powershell
```

Completion generation performs no network or registry operation.

## Exit codes

| Code | Meaning |
| ---: | --- |
| `0` | Success. |
| `2` | Invalid argument. |
| `3` | Command, device, or resource not found. |
| `4` | Resource conflict, existing resource, resource in use, or import plan mismatch. |
| `5` | Missing target selector. |
| `6` | Fleet partial success or partial event delivery or cleanup. |
| `10` | Configuration or registry unavailable, corrupt, or unsupported. |
| `11` | Credential unavailable. |
| `20` | Device connection, discovery, complete fleet failure, incomplete maintenance checks, or event watch failure. |
| `70` | Serialization or internal failure. |

These numeric values are stable automation interfaces. Structured errors also
contain a stable symbolic code such as `DEVICE_NOT_FOUND`,
`IMPORT_PLAN_MISMATCH`, or `FLEET_FAILED`.

## Environment variables

| Variable | Purpose |
| --- | --- |
| `OXVIF_CONFIG_DIR` | Override the local registry directory for isolation or testing. |
| `OXVIF_DEVICE` | Supply a default device for interactive use; explicit selection remains preferable for automation. |
| `OXVIF_USERNAME` | Supply a username for ephemeral automation or direct targets. |
| `OXVIF_PASSWORD` | Supply a password from a trusted execution environment. |

## Further reference

The installed executable is the authoritative reference for its version:

```sh
oxvif --help
oxvif device --help
oxvif describe --output json
oxvif describe health.check --output json
oxvif agent guide --output json
```

See the [`oxvif-cli` package README](../crates/oxvif-cli/README.md) for
package-level details. Switch to the [Traditional Chinese guide](oxvif-cli_zh.md)
for this document in Traditional Chinese.
