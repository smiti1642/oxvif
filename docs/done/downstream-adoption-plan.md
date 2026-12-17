# Downstream adoption plan (candidate 0.19)

[English](downstream-adoption-plan.md) | [繁體中文](downstream-adoption-plan_zh.md)

Status: DONE — written 2026-12-16; delivered 2026-12-16: A1 (`6b6f1c3`), A2
(`ae59894`), A3 (`bc6fe4d`, with `8a3c8d5` and `26dfcec`), A4 (`e5ba41e`, with `cc5f4cd`),
A5 (`b4344a6`) and A6 (`713e64a`); delivered 2026-12-17: A7 (`e94b870`), with Docker taken
out of its scope by the maintainer. The checks under [Acceptance](#acceptance) ran
on the 0.19.0 candidate on 2026-12-17 (see the last evidence entry), and this file
moved to `docs/done/` with it. Tagging, release staging and publication are separate steps.
Source baseline: `master` `13ac56efb88b4c185ba3e0ca2393b457f7f572b2`, workspace 0.18.0.
This plan authorizes no version change, publication, push, or comment or issue
on another project's repository.

An external usage survey shows that downstream projects re-implement several
things 0.18 already ships, but they sit on 0.8, 0.12 or 0.17 and cannot reach
them. The main line of this release is therefore **letting existing users
upgrade and reach what is already delivered**, not adding ONVIF services.

| Section | Purpose |
| --- | --- |
| [Evidence and limits](#evidence-and-limits) | Survey source and what this plan verified itself |
| [Downstream observations and current state](#downstream-observations-and-current-state) | Each observation against 0.18 source |
| [Work packages](#work-packages) | A1–A7 direction and completion criteria |
| [Delivery order](#delivery-order) | Dependencies, version number and release gate |
| [Decisions](#decisions) | Items the maintainer must decide |
| [Out of scope](#out-of-scope) | Deliberate omissions and why |
| [Acceptance](#acceptance) | Quality gate and perturbation checks |
| [Relation to existing plans](#relation-to-existing-plans) | No rescheduling of delivered work |

## Evidence and limits

- **Survey**: GitHub public code search by another Agent on 2026-12-16. It found
  11 external projects using oxvif in code, forks excluded, on versions 0.8 to
  0.18. crates.io downloads: 13,490 total, 7,386 in the last 90 days.
- **Verified by this plan**:
  - `dmm/exopticon` pins oxvif 0.17.0 in both `Cargo.toml` and `Cargo.lock`;
    `exopticon/src/api/cameras/onvif_probe.rs` disables oxvif logging with
    `NoSubscriber` and a comment giving the reason.
  - The state of PRs #16 and #17 and their integration commits.
  - Every `path:line` in the "0.18 state" column below, at the baseline above.
- **Not verified**: the other projects' usage details and counts such as
  "about 7 projects use the main flow"; these are quoted from the survey.
- **Limits of the survey itself**: it sees only the default branch of public
  repositories; downloads include CI and mirrors; GitHub's Dependents page
  lists fewer projects than actually exist.

## Downstream observations and current state

| # | Downstream observation (survey) | 0.18 state (verified) | Gap |
| --- | --- | --- | --- |
| U1 | The main flow is `OnvifSession` → `get_profiles` → `get_stream_uri`, about 7 projects | The README quick start ([README.md:73](../../README.md), [README_zh.md:71](../../README_zh.md)) and the crate front page ([src/lib.rs:209](../../src/lib.rs)) both teach this path; [session.rs:674](../../src/session.rs) and `:704` use the Media1 URL only | The most-used path does not go through automatic selection |
| U2 | Hand-written "try Media2, fall back to Media1" (dmm, loren2018tw) | [media_workflow.rs:323](../../src/media_workflow.rs) `media_catalogue(MediaSelection::Auto)` already ships. But `select(None)` at `:153` accepts exactly one profile only, and `MediaCatalogueError` at `:184` is returned boxed with no `From` conversion to `OnvifError`, so `?` does not work | Ergonomics |
| U3 | Hand-written event renewal and rebuild (nevi-me, irisd, jthope) | [events/managed.rs:328](../../src/events/managed.rs) `managed_events_recovering()` already ships, but is documented only in [releases/0.18.0.md:110](../releases/0.18.0.md); [LIBRARY_GUIDE.md:1221](../../LIBRARY_GUIDE.md) shows only `managed_events` | Documentation visibility |
| U4 | Calling `probe_unicast` per IP to scan a subnet (dmm, ArgusCapture, jthope) | [discovery.rs:265](../../src/discovery.rs) accepts one IP; `:371` binds a new socket per call; any I/O error becomes an empty `Vec` | A real gap |
| U5 | Turning off oxvif logs with `NoSubscriber` so camera traffic stays out of logs (dmm, 0.17.0) | The code that writes whole SOAP requests and responses to `trace` (`cd8c6f7`) first shipped in v0.9.4 (corrected from v0.10.0; see A4's evidence); 0.18.0's `bfe82a4` logs metadata only ([client/mod.rs:297](../../src/client/mod.rs)) | Fixed, but downstream does not know |
| U6 | Mapping `OnvifError`'s 401, HTTP errors and SOAP Faults into its own error type (jthope) | `OnvifError` ([error.rs:39](../../src/error.rs)), `SoapError` ([soap/error.rs:32](../../src/soap/error.rs)) and `TransportError` ([transport.rs:63](../../src/transport.rs)) are not `#[non_exhaustive]`. Their variants did not change from 0.12 to 0.17; 0.18 added four at once: `RecordingSearchIncomplete`, `ResourceLimit`, `Deadline`, `ResponseTooLarge` | The next new variant is still a breaking change |
| U7 | Pinned to `=0.12.0` because of a single maintainer, bus factor 1 (TOTHTOT); another project is still on 0.8 | [SECURITY.md](../../SECURITY.md) states 0.15 and older receive no security fixes; [docs/releases/](../releases/) starts at 0.15.0 | No migration guide spanning several releases |
| U8 | The survey says PRs #16 and #17 were "closed without merging" | Both were integrated: #16 (dmm) as `f9448e5`, #17 (luca-seemann) as `563bbcf`, both released in 0.17.0. [CHANGELOG.md:255](../../CHANGELOG.md) says only "contributor attribution retained" without naming anyone | How it looks from outside |
| U9 | Building a runtime and calling through `block_on` (jthope) | No synchronous API | Not doing; see [Out of scope](#out-of-scope) |
| U10 | A custom `Transport` adding its own TLS certificate checks (irisd) | The `soap_post` signature at [transport.rs:126](../../src/transport.rs) is unchanged from 0.12 to 0.18, and every added method has a default | None; keep it that way |
| U11 | Downstream projects are mostly NVR and server software, likely run on Linux (maintainer's observation, 2026-12-16; the survey recorded no platforms, so this is unverified) | No document mentions Docker or a firewall; development and lab validation run on Windows, and Linux behaviour is known only from CI tests on x86_64 and aarch64 | Linux deployment of discovery is undocumented and unmeasured |

## Work packages

### A1 — The last break for error enums (required, breaking)

Goal: future error variants no longer break downstream exhaustive `match`es (U6).

- Add `#[non_exhaustive]` to `OnvifError`, `SoapError` and `TransportError`.
  The other public enums that are still exhaustive go to [D1](#decisions):
  - `HttpTransportBuildError` ([transport.rs:156](../../src/transport.rs), new in 0.18)
  - `health::ErrorClass` ([health/report.rs:126](../../src/health/report.rs))
  - `stream_probe::talkback::InputError` ([talkback.rs:59](../../src/stream_probe/talkback.rs))
- Mark the enum only. Variant construction and `match`es inside the crate are unaffected.
- Fix the exhaustive `match`es in the workspace that stop compiling, across
  `crates/oxvif-cli`, `tests/` and `examples/`. Each gets an explicit wildcard
  arm and keeps the arms it already lists; no drive-by behaviour change.
- Each enum's `///` states that minor releases may add variants; the CHANGELOG
  migration section shows the one-line fix: downstream adds a `_ =>` arm.

Completion:

- [x] The three core enums carry the attribute, plus the enums D1 selects.
- [x] Each marked enum has a `compile_fail` doctest containing an exhaustive
      `match`. Doctests compile as an external crate, so this is a standing
      proof that the attribute is present.
- [x] Perturbation: removing one attribute turns its `compile_fail` doctest red;
      restoring it turns it green.
- [x] oxdm builds against a temporary path dependency; nothing is committed in
      the oxdm repository. Checked: it needs the one-line migration itself, see
      [Delivery evidence](#delivery-evidence).

### A2 — Automatic selection on the main flow (additive)

Goal: the most-used path gets Media2-first, Media1-fallback selection by default (U1, U2).

- Remove `media_catalogue`'s two friction points as [D2](#decisions) decides:
  1. Let `Box<MediaCatalogueError>` convert into `OnvifError` with `?`. The
     recommended form is `impl From<Box<MediaCatalogueError>> for OnvifError`,
     taking `cause`. Callers who need the attempt record can match before `?`.
  2. Taking the first of several profiles: `profiles` and
     `NativeMediaProfile::handle()` are already public, so
     `catalogue.profiles.first().map(NativeMediaProfile::handle)` already works.
     The recommendation is documentation, not a new API. If D2 adds a helper,
     its name must say that it makes a choice, per the multi-sensor rule: a
     caller must not read profile 0 as the whole device.
- Change the quick-start example to `session.media_catalogue(MediaSelection::Auto)`
  plus `session.media_stream_uri(&profile, StreamRequest::Rtsp)`, in all of:
  - `README.md` and `README_zh.md`
  - the `//!` front page in `src/lib.rs`
  - `LIBRARY_GUIDE.md` and `LIBRARY_GUIDE_zh.md`

  The direct `OnvifClient` example stays on Media1, because that is the
  protocol-level interface.
- Do not change the semantics of `OnvifSession::get_profiles` or
  `get_stream_uri`. Changing them is a silent behaviour change with no benefit
  to code that already works.

Completion:

- [x] The README example matches a `no_run` doctest in `src/lib.rs`, so it is compiled every run.
- [x] Positive test: `Auto` against the mock selects Media2, asserting `catalogue.service` and the token.
- [x] Negative tests: fallback to Media1 when Media2 is not advertised,
      asserting `attempts`; selection stops on an authentication failure,
      asserting the concrete error payload, not `is_err()`. Where
      `tests/interoperability/media.rs` already covers one of these, cite it
      and fill only what is missing; do not rewrite it.
- [x] The `OnvifError` produced by `?` keeps the original error, with a test asserting its concrete payload.

### A3 — Multi-target unicast probe (additive)

Goal: a bounded, error-reporting multi-target probe that replaces downstream per-IP loops (U4).

- Add:
  - `discovery::probe_unicast_result(ip, timeout) -> io::Result<Vec<DiscoveredDevice>>`
  - a multi-target form taking an explicit `IpAddr` list, its exact shape per [D3](#decisions).
- Contract:
  - Probe only targets the caller lists. **Do not derive a subnet from the
    interfaces**; the caller decides the scan's scope.
  - One socket per address family; a bounded send rate; a total deadline.
  - Deduplicate by endpoint, using the rule the existing `probe_unicast` uses.
  - The `_result` forms return I/O errors instead of an empty list.
- The existing `probe_unicast` is unchanged.
- No CLI change; a CLI subnet scan is a separate item if wanted later.

Completion:

- [x] Positive test: two loopback responders are both found; one endpoint answering twice counts once.
- [x] Negative tests: a silent target yields an empty result within the total
      deadline; a bind failure makes `_result` return `Err`, asserting its kind.
- [x] The send-rate bound is tested by asserting send timestamps or counts, not by guessing sleep times.
- [x] [OPERATIONS.md](../../OPERATIONS.md), its Chinese counterpart and both `LIBRARY_GUIDE`s are updated.

### A4 — Put 0.18's delivered capability where users look (documentation)

Goal: U3, U5 and U9 need no new code, only visibility.

- `LIBRARY_GUIDE` (both languages): a `managed_events_recovering()` section
  covering recovery behaviour, how possible event gaps are reported, and cleanup.
- `LIBRARY_GUIDE` (both languages): a "Logging and privacy" section:
  - Since 0.18 the client logs only operation, timing, byte counts and error class.
  - 0.9.4–0.17.1 logged whole SOAP messages at `trace` level, including the
    WS-Security header and URLs the camera returned.
  - For wire content, use explicit captures and review them before sharing.
- How this is disclosed follows [D4](#decisions).
- `LIBRARY_GUIDE` (both languages): a short "Calling from synchronous code"
  example: build a runtime and use `block_on`, stating that this is the
  recommended way and why the project has no synchronous API.

Completion:

- [x] All three sections are synchronized in English and Chinese, and both quick-navigation tables are updated.
- [x] Every code block has a matching `no_run` doctest or example that compiles.

### A5 — Cumulative migration guide (documentation)

Goal: projects on 0.8, 0.12 or 0.17 learn what an upgrade changes and which of
their own workarounds they can delete (U7).

- Add `docs/migration.md` and `docs/migration_zh.md`. These are public docs that
  ship with the package; link them from the README documentation table.
- Organize by API area, not by release chronology:
  - error handling
  - Media2 frame rate becoming `f32` (0.17)
  - network interface configuration
  - events
  - logging
  - recording search
- Add a section "You wrote X; now use Y":
  - Media fallback → A2
  - event reconnection → `managed_events_recovering`
  - subnet scanning → A3

Completion:

- [x] Every CHANGELOG item from 0.9.0 to 0.19 that says "source-breaking",
      "exhaustive" or "migration" has a section in the guide, or is marked
      "does not affect ordinary users" with the reason. The inventory method
      and result are recorded in this plan's delivery evidence.
- [x] Every "after upgrade" code block in the guide compiles.

### A6 — How external contributions look (documentation and process)

Goal: make it visible in the repository that external contributions were accepted (U8).

- Add the contributors to the CHANGELOG 0.17.0 entry: #16 by @dmm, #17 by
  @luca-seemann, with PR links.
- From 0.19 on, integrated external PRs are credited by handle and PR link in
  the CHANGELOG and release notes.
- `CONTRIBUTING.md` and its Chinese counterpart explain that a PR integrated by
  re-implementation is closed with a comment citing the integration commit,
  and that closing it does not mean it was rejected.

Completion:

- [x] The CHANGELOG 0.17.0 entry names both contributors with links.
- [x] CONTRIBUTING is synchronized in both languages.
- Adding GitHub labels is an outward-facing action; see [D5](#decisions).

### A7 — Discovery on Linux servers and in containers (documentation)

Goal: a user whose multicast discovery finds nothing on a Linux server or in a
container learns why and what to use instead (U11).

**Scope change (maintainer, 2026-12-17):** Docker is out of A7's scope. The
Docker bullet and the Docker cases below stay as written but were not measured,
and the guide says Docker was not measured. The firewall and WSL2 cases were
measured in WSL2 against a stand-in camera, not on a Linux host on the camera
LAN, by the maintainer's choice on 2026-12-16; see A7's delivery evidence.

Expected failure modes, to be confirmed by measurement before anything is
written as fact:

- **Docker bridge network**: the multicast Probe does not leave the container's
  network, so no camera receives it. `--network host` avoids this.
- **Host firewall with default-deny inbound** (ufw, firewalld): replies come
  from the camera's address and port 3702 to the probe's ephemeral port.
  Connection tracking does not match them to a send addressed to the multicast
  group, so they are dropped as new inbound traffic.
- **Unicast probes avoid both**: the reply comes from the address the probe was
  sent to, which connection tracking matches and NAT routes back. A3's
  `probe_unicast_targets` is the alternative to document.

Work:

- Measure first, on a Linux host on the camera LAN that the maintainer names.
  Changing its firewall or running Docker on it needs the maintainer's consent.
  Unicast probes go only to addresses the maintainer lists. For each case
  (firewall off/on; Docker bridge/host network), run the multicast `probe` and
  `probe_unicast_targets` against the same camera and record what each returns.
  WSL2 in its default NAT mode is one more data point, not a substitute.
- `LIBRARY_GUIDE` (both languages): a subsection under WS-Discovery covering
  the measured symptoms, the cause, and the fixes: host networking, a firewall
  rule admitting UDP from source port 3702 on the camera subnet, and
  `probe_unicast_targets`. Show only commands that were run in the measurement.
- The `///` of the multicast probe functions: an empty result can mean the
  replies were filtered, not that no device answered.
- Not in scope: changing discovery behaviour, detecting a firewall, or a CLI
  change.

Completion:

- [x] Every case above measured on Linux and recorded in delivery evidence:
      distribution, firewall state, Docker network mode, call, and result.
      Docker excepted, per the scope change above.
- [x] The guide subsection is synchronized in both languages, and states only
      measured behaviour.
- [x] The probe functions' docs name the empty-result ambiguity; the code gate
      and both `cargo doc` forms under `RUSTDOCFLAGS="-D warnings"` pass.

## Delivery order

1. **A1** first: it is the only breaking change, and the other packages' examples are final only after it.
2. **A2** after A1: the new `From` impl and error examples build on `non_exhaustive`.
3. **A3** and **A6** are independent of the first two and can run in parallel.
4. **A4** and **A5** last: they describe the final API from A1–A3.
5. **A7** is independent of the others, but needs a Linux host on the camera LAN first.
   It was measured in WSL2 instead; see the scope change in A7.

A1 is breaking, so the version is **0.19.0**. Each work package is its own
commit, following CLAUDE.md's commit discipline and its Before every commit rules.

**Release gate** (maintainer decision, 2026-12-16): 0.19.0 is released only after
all of A1–A7 are complete (A7 added to the plan, and so to the gate, on
2026-12-16). A1 does not ship on its own in an interim release.
Publishing still needs its own authorization, as stated at the top of this plan.

## Decisions

| # | Question | Recommendation |
| --- | --- | --- |
| D1 | Besides the three core error enums, which get `#[non_exhaustive]`? | `HttpTransportBuildError` yes: new in 0.18 and likely to gain validations. `health::ErrorClass` yes: a classification that keeps growing. `InputError` no: its two states, `Full` and `Closed`, map one-to-one onto channel semantics. |
| D2 | How far do `media_catalogue` ergonomics go? | Add only `From<Box<MediaCatalogueError>> for OnvifError`; document taking the first profile instead of adding a helper. |
| D3 | Shape of the multi-target unicast API | Accept `IntoIterator<Item = IpAddr>` and an options struct (per-target timeout, total deadline, send rate). Return the responder address? `DiscoveredDevice` is not `non_exhaustive`, so adding a field breaks downstream struct literals; prefer a wrapper type. |
| D4 | How to disclose what 0.9.4–0.17.1 wrote to `trace` | At minimum, state it in the migration guide and LIBRARY_GUIDE. Whether to publish a GitHub Security Advisory is the maintainer's call: the output appears only when a user enables `trace`, but includes WS-Security digests that can be replayed within their validity window. |
| D5 | Notify downstream proactively, e.g. tell exopticon the trace is fixed, or TOTHTOT the current support window? | Outward-facing speech; each message needs the maintainer's explicit consent. This plan does not act on it. |

## Out of scope

- **Synchronous API** (U9): a parallel API is a second surface to maintain;
  `block_on` takes three lines and A4's documentation covers it.
- **Changing `OnvifSession::get_profiles` semantics**: a silent behaviour change; see A2.
- **`#[non_exhaustive]` on public structs**: it stops downstream from building
  them with struct literals, e.g. `NetworkInterfaceConfig`. Decide that
  separately before 1.0.
- **A 1.0 commitment**: this plan is one of its preconditions but does not make that decision.
- **CLI subnet scanning**: the CLI is a read-only diagnostic tool; active
  subnet scanning needs its own safety boundary.
- **Mock fidelity F01–F07**: continues under its own plans but is not a 0.19
  precondition. In the survey, external users use `MockTransport` or
  `mock-server` only for simple tests.

## Acceptance

- Every code commit runs what CLAUDE.md's Before every commit requires: `fmt`,
  both `clippy` lines and the tests covering the change. A1 is a public enum
  change and A2 adds a public conversion, so both have no small test set and
  run the full gate. The full gate runs again before the 0.19.0 release.
  A4 and A5 add compiled examples, so they run the doc tests or examples they
  add. A6 changes prose only and runs no cargo command. A7's guide text is prose;
  its `///` changes run the code gate and both `cargo doc` forms.
- A1 affects every feature combination: run the per-feature warning sweep
  before release; every feature must report 0.
- When intra-doc links are added, `cargo doc --no-deps --all-features` and
  `cargo doc --no-deps` both pass under `RUSTDOCFLAGS="-D warnings"`.
- Negative tests assert payloads (CLAUDE.md "No hollow tests"), and each new
  assertion is perturbation-checked first.
- When items complete, record delivery evidence at the end of this document:
  commit hashes, gates actually run, perturbation results, and what was
  deliberately left out. Move the whole file to `docs/done/` once complete.

## Relation to existing plans

- I01–I10 of the [ONVIF interoperability plan](../active/onvif-interoperability-plan.md)
  delivered `media_catalogue`, managed event subscriptions and authentication
  selection. This plan **does not redo** them; it handles their ergonomics,
  documentation visibility and upgrade path.
- F01–F15 in the [post-0.17 backlog](../active/post-0.17-backlog.md) keep their
  dispositions. This plan is a separate, downstream-user-centred line; it
  neither closes nor replaces any of them.
- P5 hardware acceptance in the [next-version plan](../active/next-version-plan.md) is
  still waiting for evidence and is unrelated to this plan.

## Delivery evidence

### A1 — `6b6f1c3` (2026-12-16)

- `#[non_exhaustive]` on `OnvifError`, `SoapError`, `TransportError`,
  `HttpTransportBuildError` and `health::ErrorClass`. `InputError` stays
  exhaustive per D1.
- Each enum has a passing wildcard example and a `compile_fail,E0004`
  exhaustive-match doctest. Removing the attribute from each enum in turn failed
  exactly that enum's `compile_fail` doctest (5/5). Restoring it turned the
  doctest green.
- Exhaustive matches fixed with a wildcard arm and no other change:
  `crates/oxvif-cli/src/retry.rs` (unknown variant is not retried) and
  `tests/mock_action_snapshot.rs`.
- Full gate, all exit 0: fmt, both clippy lines with `--workspace`, `cargo test
  --all-features`, `cargo test`, `cargo test -p oxvif-cli`, and both `cargo doc`
  forms under `RUSTDOCFLAGS="-D warnings"`.
- oxdm, checked through a temporary `--config patch` to the local path, does
  **not** compile as is. `src/views/health_overview.rs:1711` matches `ErrorClass`
  exhaustively. With one `_ =>` arm, `cargo check --all-targets` passes, and that
  is the only break. oxdm was restored, with nothing committed. oxdm needs that
  line when it moves to 0.19.
- Left for the release: the `Cargo.toml` bump to 0.19.0 and the per-feature
  warning sweep.

### A2 — `ae59894` (2026-12-16)

- `impl From<Box<MediaCatalogueError>> for OnvifError` returns `cause` and drops
  `attempts`, per D2. No profile-choosing helper was added; the examples take
  `catalogue.profiles.first()` and say a multi-sensor camera's first profile is
  one stream. `media_catalogue` gained an `# Errors` section.
- The quick start in `README.md`, `README_zh.md`, both `LIBRARY_GUIDE`s and the
  `src/lib.rs` front page uses `media_catalogue(MediaSelection::Auto)` and
  `media_stream_uri`. The README body was compared line by line with the
  doctest body: identical. The old example's `ptz_get_status(&profiles[0].token)`
  was dropped, since a Media2 token is not guaranteed to be a PTZ profile token.
  The `OnvifClient` example and `get_profiles` / `get_stream_uri` are unchanged.
- Tests: `quick_start_auto_selects_media2` (`tests/mock_workflow.rs`) asserts
  service Media2, one Succeeded attempt, token `Profile_1` and the Media2 URI.
  `question_mark_keeps_the_original_error_and_auth_failure_stops_auto`
  (`tests/interoperability/media.rs`) asserts the exact `HttpStatus { 401,
  "fixture-status-body" }` after `?` and that Media1 was never asked. The
  fallback-with-attempts case was already covered by
  `auto_falls_back_only_after_missing_or_qualified_unsupported` and was not
  rewritten.
- Perturbations, each red on the intended test: `From` returning another error;
  Auto trying Media1 first; Auto not stopping on a failed attempt.
- Full gate, all exit 0: 1592 passed with all features, 1437 without, and both
  `cargo doc` forms under `RUSTDOCFLAGS="-D warnings"`.

### A3 — `bc6fe4d`, with `8a3c8d5` (2026-12-16)

- `8a3c8d5` fixes an older defect found while reading the code: `probe_unicast`
  wrote an IPv6 target as `::1:3702`, so every IPv6 probe silently returned
  nothing. Its own commit and CHANGELOG Fixed entry.
- `probe_unicast_targets(targets, &UnicastProbeOptions)` and
  `probe_unicast_result(ip, timeout)`. Options follow D3: send interval, reply
  timeout and a total deadline, with defaults of 20 ms, 2 s and 30 s. The
  responder addresses are in the wrapper `UnicastProbeMatch`, not in
  `DiscoveredDevice`.
- Two choices beyond the plan's text. `UnicastProbeReport` also carries
  `send_failures`: aborting a whole scan because one listed address (say a
  broadcast address) refuses a send would be worse than reporting it. The two
  new output types are `#[non_exhaustive]`; the out-of-scope item concerns
  existing structs that downstream builds with literals, and these are never
  built by callers.
- A receive error that is an ICMP "port unreachable" (Windows delivers it as a
  connection reset) is skipped, as a closed port says nothing about other
  targets. Other receive errors and bind errors return `Err`.
- Nine tests over loopback responders, including the send rate measured by
  counts (10 addresses, 100 ms interval, 250 ms deadline: at most three probed,
  the rest in `not_probed` and receiving nothing) and a bind failure on
  192.0.2.1 asserting `AddrNotAvailable`. The bind test drives the engine both
  `_result` forms share, since the public functions bind the unspecified address.
- Nine perturbations, each red on its intended tests only. The nine tests
  passed five consecutive runs.
- Checks: fmt, both clippy lines, `--lib discovery` (56 passed), discovery doc
  tests with and without features, both `cargo doc` forms under
  `RUSTDOCFLAGS="-D warnings"`. No CLI change.

### A6 — `713e64a` (2026-12-16)

- CHANGELOG 0.17.0 names @luca-seemann ([#17](https://github.com/smiti1642/oxvif/pull/17))
  and @dmm ([#16](https://github.com/smiti1642/oxvif/pull/16)); authors and
  closed state re-checked with `gh pr view`.
- `CONTRIBUTING.md` and `CONTRIBUTING_zh.md` describe integration by
  re-implementation, the `Co-authored-by:` credit, the closing comment citing
  the commit, and crediting by handle and link from 0.19 on.
- Prose only; no cargo command. No labels or comments were added on GitHub (D5).

### Outside the work packages

- `4365866` (pushed to `develop`): lockfile moves for RUSTSEC-2026-0592, -0649,
  -0650 and -0659, published after 0.18.0, which failed CI's `cargo audit`. CI
  passed at that commit.
- 2026-12-17, an audit of every example in the guides: `8cacf75` (camera's
  `--auth` takes `user/pass`), `e040d15` (seven camera subcommands missing
  from the guide, two from `camera.rs`'s header), `edfbb92` (the serde axum
  handler named an undeclared `session`). Then `LIBRARY_GUIDE_zh.md` brought
  to parity with the English guide (`deeb3a5`, merged in `aed2da3`); the
  guides' Rust blocks compiled as doctests and every documented `oxvif`
  command parsed by the CLI tests (`29e4458`, `5dbaf3b`, merged in `a7aaa71`);
  and `334358c`, which made the Chinese guide's two capability listings valid
  Rust after both merges.

### A3 addendum — `26dfcec` (2026-12-16)

- CI run 49733341576 at `7e60c10` failed two A3 tests on macos-15 and
  macos-15-intel. A send to 255.255.255.255 from a socket without
  `SO_BROADCAST` fails there with `HostUnreachable`; Windows and Linux report
  `PermissionDenied`, which was all the tests expected. The library behaved
  correctly on every OS: the send failed, was recorded and the scan went on.
  The tests now take the kind per OS from a measured constant. macOS is
  confirmed by the next CI run only.

### A4 — `e5ba41e`, with `cc5f4cd` (2026-12-16)

- Three sections in both `LIBRARY_GUIDE`s: event monitoring across
  interruptions, logging and privacy, and calling from synchronous code. Both
  quick-navigation tables gained two rows and an updated Events row. The README
  feature list names event recovery.
- Every code block is a compiled `no_run` doctest: the event example on
  `OnvifSession::managed_events_recovering`, the synchronous example on the
  crate front page. A script confirmed the guide blocks equal the doctest
  bodies in both languages; breaking a name in each doctest failed it.
- The event section's claims were read off `src/events/managed.rs`. One that
  matters for long-running users: `max_recoveries` (default 2) counts every
  replacement attempt over the subscription's lifetime, so a monitor must
  restart on `RecoveryExhausted`.
- Correction: the body trace shipped from **0.9.4** through 0.17.1, not from
  0.10. `git show <tag>:src/client/mod.rs` shows no body trace at v0.9.3, the
  request and response trace at every tag from v0.9.4 to v0.17.1, and none at
  v0.18.0. Logged requests include the plaintext `tt:Password` that
  `create_users` and `set_user` send. No tag's CLI or examples installs a
  tracing subscriber. The guide, `SECURITY.md` and a CHANGELOG Security entry
  state this. The U5 row, the A4 text and D4 above are corrected.
- `cc5f4cd` makes the guide's "only log statement" claim checkable:
  `tests/soap_trace_privacy.rs` lists every log or print site in library code
  outside the mock and tests, today one. Adding an `eprintln!` or a
  `tracing::debug!` to library code, or removing the trace call, each failed it.
- Found here and fixed afterwards: capture redaction (`CapturingTransport`,
  `HealthCheck::with_capture`, metamorph recording) blanked the WS-Security
  password and nonce but not the `tt:Password` in a `create_users` or
  `set_user` body. Fixed in `7892e24`, merged into `develop` as `8d852e8`,
  which also updated the guide paragraph. Rerun on `develop` after the merge:
  fmt, both clippy lines, `--lib` `redact` (10), `fixtures` (10),
  `health::capture` (2) and `metamorph` (70), the 18 integration files that
  use capture or recording plus `mock_roundtrip`, the crate front page's
  doctests, and both `cargo doc` forms under `RUSTDOCFLAGS="-D warnings"`; all
  exit 0. Removing the `tt:Password` entry turned the two new `redact` tests
  and the `fixtures` capture test red.
- Checks: fmt, both clippy lines, the touched doctests with and without
  features, the privacy tests, both `cargo doc` forms under
  `RUSTDOCFLAGS="-D warnings"`. No version change.

### A5 — `b4344a6` (2026-12-16)

- `docs/migration.md` and `docs/migration_zh.md`, linked from both READMEs'
  documentation tables and shipped in the package (`cargo package --list`).
  Sections follow API areas; a table at the top gives every change's release.
- Inventory: a script read `CHANGELOG.md` from `[Unreleased]` down to, not
  including, `[0.8.6]`, and listed every line matching `source-breaking`,
  `exhaustive` or `migration`, case-insensitive. 16 lines, 14 items. Line
  numbers are at `0468d96`, before this package's own entry.

  | Line | Release | Item | In the guide |
  | --- | --- | --- | --- |
  | 27 | 0.19 | Five error enums `#[non_exhaustive]` | Error handling |
  | 41 | 0.19 | `talkback::InputError` stays exhaustive | Error handling |
  | 157 | 0.18 | `RecordingSearchIncomplete` | Recording search; Error handling |
  | 172 | 0.18 | `SoapError::ResourceLimit` | Error handling; HTTP transport and response limits |
  | 178 | 0.18 | Transport and build error variants | Error handling |
  | 229 | 0.18 | `TransportError::Deadline` | Error handling |
  | 306 | 0.18 | keyring kept "pending a separate migration review" | Does not affect ordinary users: a dependency choice inside the CLI's credential store; no API changed |
  | 346 | 0.17 | Link to the full changelog and migration | Every row of its migration table: Media2 frame rates, Media configuration, Mock, Metamorph, CLI library |
  | 538 | 0.16 | "exhaustive" `CommandId`/`CommandSpec` catalogue | Does not affect ordinary users: "exhaustive" means the CLI lists every command; no Rust API changed |
  | 1400 | 0.14 | `ParseStatus::Faulted` | Metamorph |
  | 1770 | 0.12 | Health report JSON migration | Health checks |
  | 1799 | 0.11 | `SoapError::Fault` gained fields | Error handling |
  | 1876–1879 | 0.10 | `health::Category` | Health checks |
  | 1993 | 0.9.8 | `set_network_interfaces` takes a struct | Network interface configuration |

- The three words miss most breaks, so a second pass read every `### Breaking`,
  `Changed (breaking)`, `Compatibility` and `**Breaking` bullet in the same
  range (0.9.0, 0.9.8, 0.10, 0.11, 0.12, 0.14, the eighteen of 0.15, 0.17 and
  Unreleased), 0.13's `HealthReport.captured`, and the migration notes the
  entries link to: `docs/releases/0.17.0-changelog.md` "Breaking changes and
  migration" and `docs/releases/0.18.0.md` "Rust upgrade notes". Each is in the
  guide. Two 0.17 statements are limits, not source changes, and are left out:
  configuration exports are not restorable backups, and mock receipts are not
  evidence of physical effects.
- Found: the 0.9.8 entry's migration snippet never compiled. It names `v4` and
  `v6` and puts the token in the struct; the struct added in `6671f86` has
  `ipv4`/`ipv6: Option<IpStackConfig>`, `manual: Vec<ManualAddress>` and the
  token as an argument. The entry is left as written. The guide has a compiled
  example and says the snippet does not compile.
- Every Rust block in both guides is a doctest, through two `#[cfg(doctest)]`
  items in `src/lib.rs`: 20 compile, and the before-snippet in each language is
  `rust,ignore`. They pass with and without `--all-features`. Renaming a field
  one block reads failed that block with E0609. `CLAUDE.md` now lists the two
  guides among the docs compiled code reads.
- Each API claim was read off the current source: signatures, field names, the
  fixed XML limits in `src/soap/complete.rs`, the `MediaSelection::Auto`
  fallback rule, and that a transport installed with `with_transport` handles
  HTTP Digest itself.
- Checks: fmt, both clippy lines, the guide doctests with and without features,
  and a link and anchor check over both guides, both READMEs and `CHANGELOG.md`
  that caught an anchor planted wrong to test it. No version change.

### A7 — WSL2 measurement (2026-12-16, partial)

- Host: Ubuntu 20.04.6 LTS under WSL2 on Windows 10 19045, kernel
  6.18.54.1-microsoft-standard-WSL2. Windows 10 offers WSL only in NAT mode.
- Tools, built from this tree at `8864f34` with Rust 1.99.1 and deleted
  afterwards: a program printing what `discovery::probe_result(3 s)` and
  `probe_unicast_targets(.., &UnicastProbeOptions::default())` return, and a
  stand-in camera built on `mock::DiscoveryResponder::spawn_many("0.0.0.0:3702",
  Some(interface), ..)`.
- **WSL2 NAT**: `probe_result` inside WSL returned `Ok` with 0 devices. The
  same call on the Windows host, on the same LAN, returned 181. Unicast from WSL
  to a LAN camera was not measured, at the maintainer's choice.
- **Firewall**: the stand-in ran in a network namespace behind a veth pair
  (camera 10.77.0.2, WSL side 10.77.0.1), so no packet reached the LAN.

  | ufw | `probe_result` | `probe_unicast_targets` | Observed |
  | --- | --- | --- | --- |
  | inactive | 1 device | 1 device | replies on the wire |
  | active, default deny incoming | `Ok`, 0 devices | 1 device | the multicast reply was on the wire; one `UFW BLOCK` kernel line for `SRC=10.77.0.2 SPT=3702` |
  | active, plus `ufw allow proto udp from 10.77.0.0/24 port 3702` | 1 device | 1 device | |

  This confirms the firewall hypothesis on this kernel: the camera answered,
  ufw dropped the reply to the multicast probe, and `probe_result` reported
  success with an empty list. The unicast reply passed because it matches the
  connection-tracking entry of the probe. The `ufw allow` line above is a
  command the guide may show.
- Not measured: Docker (deferred by the maintainer to a Linux host), firewalld,
  hand-written nftables rules, and unicast across the WSL NAT. A7's first box
  stays open until Docker is measured.
- Teardown checked: ufw inactive again (`ENABLED=no`), no rule naming 3702 in
  `/etc/ufw/user.rules`, namespace and veth gone. `ufw default` rewrote
  `/etc/default/ufw` as DROP/ACCEPT/DROP. The earlier values were not recorded;
  these are the package defaults, and they have no effect while ufw is inactive.
- Deleted: the WSL build directory (402 MB) and the Windows one (486 MB). The
  crates fetched into WSL's `~/.cargo/registry` stay in that shared cache.

### A7 — `e94b870` (2026-12-17)

- Scope: the maintainer took Docker out of A7 on 2026-12-17. The first box is
  ticked on the cases measured in WSL2 (the partial entry above): ufw
  inactive, ufw default deny, ufw with the allow rule, and WSL2 NAT. No Linux
  host on the camera LAN and no real camera were used, by the maintainer's
  choice on 2026-12-16.
- `LIBRARY_GUIDE.md` and `LIBRARY_GUIDE_zh.md`: a subsection "When multicast
  discovery finds nothing" after "Unicast probes". Each statement maps to a
  row of the measurement: `Ok` with no devices under default deny, the
  `UFW BLOCK` line with source port 3702, the allow rule (shown exactly as it
  was run, with the subnet to replace), unicast finding the stand-in without
  the rule, and WSL2 NAT 0 against the Windows host's 181. It names what was
  not measured: Docker, firewalld, nftables, and unicast across the WSL2 NAT.
  The fix "host networking" the work list proposed was left out, because it
  is the Docker case.
- `src/discovery.rs`: `probe` gained an `# Empty results` section;
  `probe_result`, `probe_result_on` and `probe_rounds` link to it.
- Checks: fmt, both clippy lines, `--lib discovery` (56 passed), the
  doc-example guard (`tests/doc_examples.md` regenerated: the subsection moved
  later blocks' line numbers), all doctests (217 passed, 4 ignored, plus 5),
  and both `cargo doc` forms under `RUSTDOCFLAGS="-D warnings"`. The rendered
  `fn.probe_result.html` links to `fn.probe.html#empty-results`.
- Not done: no discovery behaviour changed, nothing detects a firewall, and
  the CLI is unchanged, as A7's work list says.

### Release candidate — `5530cae`, `5b38e12`, `36926c9` (2026-12-17)

- `5530cae` sets the workspace to 0.19.0 and updates the version references;
  `5b38e12` moves the lockfile off four crates `cargo audit` reported as
  yanked (`serde`, `serde_core`, `serde_derive` 1.0.229 -> 1.0.230,
  `pin-project-lite` 0.2.17 -> 0.2.19); `36926c9` adds the bilingual release
  notes.
- The full gate ran twice, on the version bump and again after the lockfile
  change, with the same result both times: fmt; both workspace clippy lines
  with `-D warnings`; `cargo test --workspace --all-features
  --no-fail-fast` (1779 passed, 0 failed, 9 ignored) and the no-feature form
  (1479 passed, 0 failed, 9 ignored); both `cargo doc` forms under
  `RUSTDOCFLAGS="-D warnings"`; and `cargo +1.88.0 check --workspace
  --all-features`.
- Per-feature warning sweep, as this plan's A1 requires: all eleven entries
  report 0.
- Schema-shape check: the pinned set from `packaging/verify_schemas.py fetch`
  (23 files, SOAP 1.2 envelope included, flattened into one directory
  outside the tree, deleted afterwards). 171 responses, 0 findings. The
  corpus is the seven `src/client/` services, so it does not reach the 35
  newly routed scoped operations.
- `cargo audit`: 0 vulnerabilities; after `5b38e12`, 3 allowed warnings, all
  `unmaintained` (zbus_names, zvariant, zvariant_derive). `cargo publish
  --dry-run -p oxvif` and `cargo package -p oxvif-cli --list` pass;
  `oxvif agent guide` reports cli_version 0.19.0.
- `cargo outdated --depth 1`: patch versions behind (tokio 1.54.2, tracing
  0.1.45, socket2 0.6.7, clap 4.6.10 and others) and breaking versions behind
  (digest_auth 0.4, if-addrs 0.16, rtsp-types 0.2, keyring 4, the dev-only
  jsonschema 0.66). None has an advisory; left to the routine dependency
  batch.
- Not done: dating the release, the tag, release staging and publication.
