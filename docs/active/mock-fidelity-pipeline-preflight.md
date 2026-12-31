# Mock request pipeline preflight

[English](mock-fidelity-pipeline-preflight.md) | [繁體中文](mock-fidelity-pipeline-preflight_zh.md)

## Current calibration (2026-09-22)

Source baseline: `80bcf14`. Use this section as the current work entry; older dated statuses/counts below remain historical evidence. Historical evidence retains its recorded revision; fresh calibration checks are summarized in the follow-up backlog. Scheduling belongs to the [follow-up backlog](post-0.17-backlog.md).

| Category | Disposition and evidence |
| --- | --- |
| Confirmed | Parsed request boundary, exact synthetic Actions, scoped auth, committed profile/catalogue effects and K27 retention are delivered; see [request.rs](../../src/mock/request.rs), [effect.rs](../../src/mock/effect.rs) and [fixture.rs](../../src/metamorph/fixture.rs). |
| Remaining | W02 transitive paths, W06 broader error consumers, W07 full HTTP binding and W19 remaining mutation/read dependencies, standalone replay observation, concurrent visibility and any future key-format redesign remain open. |
| Next step / exit criteria | Choose a mutation/read pair and define commit, refusal, rollback and replay visibility; test in-process, HTTP and replay paths. Preserve collision buckets and legacy loading. A current key collision is not evidence that the repaired store still overwrites requests. |

2026-09-11 K27 follow-up: collision retention and request-aware lookup are
implemented; see [storage migration](../replay-storage.md) and
[release evidence](../done/release-0.17-cut.md#evidence). Earlier overwrite reproductions
and containment records below are historical evidence, not the current storage
behavior. The remaining W19 work is not complete.

2026-09-12 evidence reconciliation: dated sections below preserve their original
source/test checkpoints; their counts, mutation logs and external runs are reused
historical evidence, not fresh gates. Current selected R03–R05 work additionally
includes scoped auth, P2/K30 identity, PA1 profile assembly/reference counts and
source/encoder/audio/metadata committed effects. The original three-profile-read
effect lists below are not the complete current lists. See the
[release review](../done/release-0.17-review.md), [profile assembly](../done/mock-fidelity-profile-assembly.md)
and linked service cards. This does not close all W00–W26, standalone downstream
commit observation, concurrent replay visibility, broad HTTP conformance or hardware behavior.

W02/W03/W06/W19 engineering checkpoint, 2026-09-10. Source baseline `9978220`.
This is a source-derived dependency map, not a normative protocol catalogue.
W02 and W03 remain PARTIAL across the programme; common synthetic validation is
implemented, while broad W06 service-error migration is not. Completed foundations are appended
below. No new product decision is required here.

| Section | Purpose |
| --- | --- |
| [Current calibration](#current-calibration-2026-09-22) | Delivered scope, remaining work and next step |
| [Entry points and ownership](#entry-points-and-ownership) | Trace inputs through shared code |
| [Profile dependency closure](#profile-dependency-closure) | Parsing, rendering and side effects |
| [Compatibility constraints](#compatibility-constraints) | Preserve intentional raw behavior |
| [Implementation order](#implementation-order) | Prerequisites and concrete next slices |
| [Evidence and remaining work](#evidence-and-remaining-work) | Tests versus unverified findings |
| [Parsed-node implementation](#parsed-node-implementation) | P-A delivered scope and remaining W04 work |
| [Structured fault foundation](#structured-fault-foundation) | P-C serializer slice and consumer boundaries |
| [Committed deletion effects](#committed-deletion-effects) | Selected K17 repair and remaining replay boundaries |
| [Committed creation effects](#committed-creation-effects) | K18 create/read dependencies and refusal preservation |
| [Committed binding effects](#committed-binding-effects) | Profile refresh and cross-service recording isolation |
| [Exact Action routing](#exact-action-routing) | K06 routing slice and remaining W03/W07 work |
| [Parsed synthetic boundary](#parsed-synthetic-boundary) | P-D implemented checks, evidence and exclusions |
| [State hook snapshot work](#state-hook-snapshot-work) | W18 bounded lock and observation policy |
| [Replay key credential boundary](#replay-key-credential-boundary) | K28 cleanup, migration and exclusions |
| [Replay key collision reproduction](#replay-key-collision-reproduction) | K27 six-case known-gap evidence |
| [Authentication preflight](../done/mock-fidelity-auth-preflight.md) | W08 scoped credentials, limits and verification |
| [Acknowledgment policy](../done/mock-fidelity-ack-policy-preflight.md) | W16 selected default refusals, opt-ins and effect boundaries |

## Replay key collision reproduction

At `2ecb557`, `tests/mock_replay_key_gaps.rs` reproduced six distinct-wire/same-Action pairs
that then collapsed to one stored key: leading and repeated scalar spaces,
different field namespaces, escaped text versus child structure, an escaped quote
crossing an attribute boundary, and a second root ignored by the compatibility
DOM. The last recording won and answered both requests. The companion control kept
ordinary distinct tokens and full Actions separate. These are intentionally
passing known-gap assertions at that checkpoint, not conformance acceptance.
Changing the second recorded response and collapsing the control Action made
both tests fail at payload/count assertions (RTK log 1789095344); both mutations
were restored. The later K27 repair replaces the baseline with distinct stored
request/response expectations while retaining the colliding legacy key; never
restore storage loss to satisfy an old assertion.

The [profile-token closure](mock-fidelity-profile-preflight.md#profile-token-dependency-closure)
now lists paired Media, PTZ, adapter and replay paths. K27 requires explicit key
version/legacy-load behavior, namespace identity, scalar whitespace, unambiguous
serialization, complete-document handling, masking scope and malformed-input
fallback review. Do not silently reinterpret or rewrite existing recordings.

Implemented bounded W19 containment: keep the public key/file shape unchanged, but
verify a matched recording's scoped decoded XML identity before serving it.
Distinct namespaces/scalars/structure must fall through to synthetic, not replay
another request's response. Preserve exact raw-fixture replay; retain reviewed
transport-ephemera masking and URL credential normalization. Unparseable or mixed
content that cannot be compared safely must not gain semantic equivalence merely
from a legacy key collision. This containment cannot recover overwritten fixtures
or complete the later persisted-key migration.

Historical `2ecb557` audit-only gate (2026-09-11): formatting, both workspace/all-target Clippy modes,
inventory controls, 1,206 all-feature tests and 1,112 default tests passed; each
test run had 5 ignored across 27 suites. These totals include the intentionally
passing K27 reproduction. No production identity containment is implemented by
this audit commit. The preceding `4220ec2` CI run 34556356514 completed successfully.

The secondary `request::recording_equivalent` check compares expanded element and
attribute names, scalar whitespace, child order/count and URL-normalized values.
It uses the bounded parser without synthetic operation validation or fault policy.
Ephemera masking is restricted to selected qualified WSA/WSSE/WSU fields under
the SOAP Envelope's Header; same-named Body fields remain significant. Exact raw
input bypasses semantic comparison intentionally. Other parse failures and mixed
content fall through; nonidentical documents carrying unresolved `xsi:type` also
fall through rather than comparing its unexpanded lexical QName. Other QName-valued
content and full SOAP/HTTP semantics still need their own audit.

The containment-stage in-process and HTTP controls covered nine colliding pairs
and exact-raw replay; a separate positive retains prefix aliases, entity/CDATA equivalence,
URL destination and WS-Security nonce/time changes. The old implementation failed
the corrected substitution assertion (RTK 1789096026); the initial guard failed
the additional xsi:type case (1789096304). Disabling qualified WSA masking made
the positive fail at its recorded-payload assertion (1789096245), then was restored.
The standalone ReplayResponder MessageID probe now supplies a qualified SOAP/WSA
request; unqualified lookalike Header fields are no longer considered ephemera.
At the containment checkpoint, FixtureStore::lookup was still key-only and the
tests checked synthetic fallback while retaining an unresolved index probe.
K27 subsequently replaced that probe: ten distinct-request pairs must coexist,
survive save/load and same-request replacement, retain report rows, and select
their own payload in both replay transports. Key-only lookup now returns None
for ambiguous buckets; ReplayResponder uses FixtureStore::lookup_request.
Exact sanitized requests can replay even when semantic comparison is unavailable.

Containment gate (2026-09-11, Windows isolated build): formatting, both workspace /
all-target Clippy modes, both strict workspace rustdoc modes and inventory controls
passed. All-features: 1,207 passed; default: 1,112 passed; both had 5 ignored across
27 suites. No new XSD instance validation or hardware mutation occurred. The prior
audit commit `2ecb557` CI run 34557140934 completed successfully; this local gate
does not claim whole-programme or release acceptance.

## Replay key credential boundary

W19/K28 checkpoint: `canonicalize` scrubs URL `user:pass@` pairs after both parsed
projection and raw fallback. Record, replay and value diff share this projection; decoded
entity delimiters are covered for parsed text/attributes. `FixtureStore::load`
scrubs legacy keys before indexing, and `lookup` accepts equivalently scrubbed
caller keys. The JSON shape is unchanged. Credential-only duplicate keys follow
the existing last-stored-entry rule. Loading does not write files or regenerate
keys from already redacted request text; explicit save persists the cleaned keys.

Synthetic controls failed against the previous implementation: both replay
entry-point tests at the retained-key credential assertion (RTK log 1789050592),
the projection test (1789050645), and legacy-load normalization (1789050655).
The corrected tests cover both transports, rotated/absent URL credentials,
different-host isolation, both projections, text/attribute/entity/CDATA/fallback
cases, disk immutability on load, legacy caller lookup and explicit resave.
These are project-authored privacy controls, not independent schema acceptance.

Limitations: raw envelopes retain the existing targeted redactor; malformed XML,
encoded raw credentials, custom fields, action/device labels and older files or
backups are not certified secret-free. No user recording was inspected or changed.
At this K28 checkpoint, K27 namespace, significant-whitespace and unescaped
serialization collisions still needed a storage design. The later K27 repair
retains distinct requests within legacy-key buckets, with replacement only for
equivalent sanitized requests; credential cleanup alone does not merge distinct
identities. Neither change is a key-v2 migration or complete W19 acceptance.

Verification (2026-09-11, isolated Windows build): formatting, both workspace /
all-target Clippy modes and both strict workspace rustdoc modes passed. Workspace
all-features: 1,204 passed; default: 1,112 passed; each had 5 ignored across 26
suites. The inventory checker retained 159 declaration sites / 157 routes / 255
reader occurrences and its rejection controls. No new external XSD instance,
native Linux/macOS or release acceptance is claimed by this local checkpoint.

## Entry points and ownership

The table is a historical source baseline. Current routing changes are recorded
under [Exact Action routing](#exact-action-routing).

| Source symbols | Baseline input/output and next dependency | Work owner |
| --- | --- | --- |
| `mock/transport.rs::soap_post` | Already a Rust String; URL ignored; builds `RequestCtx`, then `Chain::default_mock` | W03/W07 |
| `mock/server.rs::handle_soap` | `helpers::extract_action` reads only Content-Type; missing becomes empty; bytes become lossy UTF-8; constructs default or replay chain; every result returned as HTTP 200 | W03/W07; HTTP binding review remains required |
| `metamorph/replay.rs::MetamorphTransport::soap_post` | Builds `Chain::mock_with_extra` with ReplayResponder; no HTTP status layer | W03/W19 |
| `responder.rs::Chain::{mock_with_extra,respond}` | Fault → Auth → custom/replay responders → Synthetic; first Some(String) short-circuits; RequestCtx fields and Responder trait are public | W03/W06/W09/W19 |
| `FaultResponder::respond` | `FaultInjector::take_for_action` consumes a suffix-matched entry; `resp_soap_fault` escapes its code/reason, and `resp_soap_fault_with_subcode` those of an entry with a subcode | W05/W09; do not consume after auth accidentally |
| `AuthResponder::respond` | `auth::requires_auth` uses exact exemption URI; `validate_ws_security` reads four local names via legacy extract_tag; `auth_fault` has a separate raw reason formatter | W08/W05; not covered by ordinary Fault helper fix |
| `ReplayResponder::respond` | Action-tail write classification → family invalidation before synthetic execution; reads use canonicalize(Key), store.lookup(Action,key), response_raw | W19; K17 below |
| `canon::canonicalize` → `write_node` | Namespace-stripped XmlNode; mask_text/mask_attr; sorted attrs and collapsed text; parse failure falls back to collapsed raw string | W19; not a strict synthetic request reader |
| `SyntheticResponder::respond` → `dispatch` | Passes the original body; permissive Action routing; only migrated DeleteProfile handlers call required_text | W03/W04/W07 |
| `request::required_text` → `parse` | NsReader, scoped identities, bounded tree, one SOAP Body operation or standalone operation; direct scalar child | W04; attributes validated but discarded, no typed/repeated/subtree API yet |

No normal synthetic parse may silently become a validator for recorded responses
or all public custom responders. HTTP UTF-8/action extraction occurs before this
chain and needs its own acceptance; raw String preservation is not byte fidelity
for invalid HTTP encodings.

## Profile dependency closure

This extends the [13 profile cards](mock-fidelity-profile-preflight.md), not the
complete per-field audit of other services.

1. `extract_tag` → `find_open_tag/find_close_tag`: local-name scans, trimmed raw
   inner fragment, no entity decoding. `extract_all_tags` repeats this approach;
   `extract_attr` scans the first matching tag header and returns raw spelling.
2. `handle_create_profile` and `handle_create_profile_media2` now pass a decoded
   direct scalar Name to `create_profile_in_state`; both profile renderers escape
   this stored text once. P2 subsequently migrated Media1's optional Token and
   profile-token renderers; PA1 migrated selected binding references. Remaining
   configuration text migration must pair decoding with output escaping;
   decoding every legacy helper would corrupt subtree callers.
3. `resp_profiles/resp_profile` and `resp_profiles_media2` now collect profiles and
   catalogues in one `profile_snapshot` read guard; the former separate snapshots
   were reproduced as mixed revisions under concurrent writes. Both renderers read stored identity/text and
   call VSC/video/audio/PTZ renderers. Creation also reaches render_profile on
   Media1; Media2 returns the generated token. K15 fixes need both seeded literal
   state and client-created entity-looking text controls, not just one getter.
4. At baseline `apply_media2_configuration` synthesized per-entry XML and called
   bind/unbind repeatedly. The K16 state repair now passes an extracted-value
   plan into `apply_configuration_bindings`, validating the full plan under the
   write lock before changing slots. PA1 adds scoped configuration decoding; the
   shared writer no longer reinserts values into XML or reparses fragments.
5. `create_profile_in_state/delete_profile_in_state/bind_configuration` reach
   `MockState::modify[_returning]` → committed snapshot → `notify` → caller
   callback after releasing the state lock. Collection equality, callback counts,
   callback ordering and replay visibility are separate assertions; see the
   implemented hook slice below for its bounded guarantees.

**Initial K17 finding — built-in DeleteProfile repair below:** ReplayResponder inserts
the operation family into `invalidated` before SyntheticResponder can accept or
reject a write. A later fault therefore does not undo the invalidation. A new
strict synthetic rejection alone cannot guarantee unchanged replay visibility.
Owner W19/W03/W18; affected profile mutation cards: both CreateProfile/DeleteProfile,
Media1 Add/RemoveVideoSourceConfiguration and Add/RemoveVideoEncoderConfiguration,
Media2 Add/RemoveConfiguration. Other mutation families require the same audit.
Target regression: record a distinctive Media1 GetProfile read, reject a
DeleteProfile without state changes, read again and assert the recording still
wins; include a valid write control that retires it. No K17 fix is claimed by
the chain-order tests.

**K18 — initial create/list mismatch, now repaired for built-in creation below:** `replay::family` strips
only the leading verb; it does not model read/write dependencies. GetProfiles
maps to `Profiles`, but CreateProfile/DeleteProfile map to `Profile`. Binding
maps to `VideoSourceConfiguration`, `VideoEncoderConfiguration` or `Configuration`,
not to either profile read. Even a successful mutation can therefore leave a
recorded profile list active. Keys also omit service identity at invalidation
time (store lookup does include the full Action). Owner W19/W10; audit the same
13 cards' read/write edges before designing outcome-based invalidation. Target
tests: successful create/delete/bind → recorded GetProfiles must reflect the
changed profile state; unrelated service/instance recordings remain available.
Do not test only a naturally matching pair such as GetHostname/SetHostname.

The initial `metamorph`-gated K17/K18 tests in `mock_fidelity_known_gaps.rs` reproduced
both paths using project-authored raw identity markers, not schema fixtures.
K17 asserts the exact rejection, complete serialized device-state equality and
the unwanted switch from recording to synthetic. K18 asserts successful stored
creation, the stale list, retirement of the singular read, and independent-instance
preservation. At that checkpoint, binding/service dependency edges were source-only findings.
Temporarily suppressing DeleteProfile invalidation and additionally invalidating
Profiles on CreateProfile made the two baselines fail at their intended replay
assertions in a full all-feature `--no-fail-fast` run; both mutations were restored.
Those baseline assertions exposed defects, not an accepted invalidation design.
Both have since been converted to corrected invariants for built-in deletion and
creation. Binding effects are now covered below; full dependency acceptance remains open.
Restored local gate: formatting and both workspace Clippy modes passed; 1,169
all-feature and 1,087 default tests passed, with four ignored in each mode.
Inventory self-tests and source reconciliation passed unchanged. Hosted CI
[34458754641](https://github.com/smiti1642/oxvif/actions/runs/34458754641)
passed for the preceding authentication-Fault commit `e6145b3`, not this new slice.

## Compatibility constraints

- Keep `RequestCtx` and `Responder::respond` source-compatible while designing a
  private parsed request/outcome path. Do not add a required public struct field
  merely to cache parsing. Preserve original body for extensions and replay.
- Place normal synthetic validation at the synthetic boundary; fault injection,
  auth and replay ordering must be preserved or separately reviewed. Static
  handlers must eventually share validation, not bypass it by ignoring body.
- Resolve K17 with explicit successful-effect information before claiming failed
  writes are side-effect free. Do not guess success from XML text searches or
  retire all fixtures on any generic state hook. K18 needs explicit affected-read
  dependencies, not just a delayed verb-stripped family key. K16's selected
  binding atomicity is repaired separately; deferring invalidation is not rollback.
- Preserve `SoapError::Fault` code/subcode/detail meanings. `soap::find_response`
  exposes only the first Subcode. `health::CheckError::from` copies it;
  `CheckError::is_auth`, health assessment/JUnit, CLI application diagnostics,
  and `metamorph::parse::extract_fault` consume the result. Nested faults require
  tests of these consumers, not just the fault renderer. No public error field
  or CLI exit-code change is approved by this checkpoint.
- At this baseline auth had its own legacy parser and formatter. The later scoped
  auth slice is recorded in the linked authentication preflight; strict
  DeleteProfile and escaped `resp_soap_fault` alone do not establish auth security
  or authorization.

## Implementation order

| Slice | Exact next work and acceptance | Prerequisite |
| --- | --- | --- |
| P-A | Private parsed-node accessors for decoded text, scoped attrs and ordered repeated children; generic namespace/normalization/resource controls; keep standalone operation test entry | W04 selected dependencies above; no whole-program W02 completion claim |
| P-B | Review official per-field/Fault references externally; pin source closure/hash record; resolve the 13 cards' defaults, repeats, capacity/conflicts and state effects | W01; do not substitute this source table for WSDL/XSD evidence |
| P-C | Structured Fault foundation and selected DeleteProfile commit observer implemented; finish other mappings, effects and consumer review before broad defaults change | W05/W06/W19; no implicit public trait redesign |
| P-D | Route both synthetic entry points through one parsed request; reject Action/body mismatch and malformed input, including static reads, while retaining chain controls | P-A/P-C plus W07 binding review and K17 handling |
| P-E | Migrate profile read/create/delete/binding in bounded commits; decode on input and escape once on output; atomic validation and no rejected-write notifications | P-B/P-D; K13–K16 tests become corrected invariants |

These are sub-slices of existing work IDs, not replacement milestones. External
schema CI remains W20–W22; the newly wired inventory job checks source drift only.

P-D implementation contract (original target; delivered subset recorded below):

- Resolve one private route from the complete supplied Action and use that same
  route for operation QName validation and dispatch. Events Action suffixes and
  DeviceIO namespace casing must follow existing client request construction;
  source-wide client round trips must distinguish routing from payload acceptance.
- Build one owning request at the synthetic boundary, after fault/auth/raw/replay
  responders. Pass its borrowed operation to migrated handlers, starting with
  DeleteProfile, without reparsing. Keep public RequestCtx/Responder unchanged.
- Reject malformed XML and Action/body disagreement for static and stateful
  handlers alike. Explicitly test SOAP container multiplicity/text/order, prefix
  aliases and Header decoys. Standalone operation support in the private parser
  remains distinct from the pending HTTP envelope policy.
- Match typed errors to reviewed generic faults. Resource/policy limits need an
  explicitly documented mock-specific boundary, not a fabricated ONVIF hardware
  limit or a diagnostic-string classifier. Preserve public client error meanings.
- Exercise normal HTTP and in-process paths, exact fault payloads, complete state
  and notifications; keep malformed raw responder and committed-effect controls.
  Legacy replay's pre-write effects remain W19 and cannot be claimed fixed here.
- Repair test-only bare fragment producers before interpreting response coverage:
  dispatch source sweeps, the legacy structural corpus, and Metamorph quirk
  baselines need named disposition. Do not make all responses generic faults and
  count that as a passing success-payload namespace/schema sweep.

## Evidence and remaining work

Two `mock::responder::tests` controls guard the existing extension seam:

- `fault_precedes_auth_and_extras_even_for_malformed_input`: first response has
  the exact injected fault code/reason, second has the exact auth fault after
  one-shot consumption, and the custom responder was never called.
- `extras_preserve_raw_input_order_and_short_circuit_output`: first extra passes,
  second answers, third is not called; request text and response string remain
  exactly unchanged, including CRLF, entities, whitespace and intentional defects.

These are in-process ordering tests, not HTTP, real replay-store, schema or
conformance acceptance. Other services' transitive readers, field contracts,
and external validation remain open. K17/K18 runtime evidence is recorded below;
remaining mutation fixes remain open; the selected deletion repair is recorded below.

Local evidence: Windows, rustc 1.97.0, PowerShell 7.5.4, isolated
`target/mock-fidelity-build`. Both new tests passed, then failed at the intended
assertions after changing the injected code and trimming captured request text;
both changes were restored. Formatting, default/all-feature workspace Clippy and
tests passed: 1,148 all-feature / 1,068 default, 4 ignored each. The inventory
self-tests/reconciliation, 192 local file links and 10 new section anchors passed.
No runtime implementation, public API, installation, release or real-device
behavior changed in this checkpoint. Resume with P-A; P-B/P-C remain prerequisites
for broad handler migration. Do not repeat completed W00 inventory work.

## Parsed-node implementation

P-A now has a private owning `Request` and borrowed `Node` accessors in
`src/mock/request.rs`: unique direct child, ordered repeated children, scalar
text, required nonempty child text, and expanded-name attributes. `required_text`
uses this representation without changing the two DeleteProfile contracts.
The earlier source table describes baseline `9978220`; attributes are now retained
instead of discarded. The staged attribute accessor has a narrow non-test
dead-code allowance until handler migration; remove it when first used there.

Generic controls cover attribute identity/default namespace, XML whitespace and
character-reference normalization, repeated/subtree scope, absent versus empty
versus structured values, reuse of the same tree, normalized namespace aliases,
and accepted depth/node boundaries. Seven new tests were perturbed individually
within one run and each failed at its intended assertion, then restored.
References: [XML 1.0 §2.11/§3.3.3](https://www.w3.org/TR/REC-xml/) and
[Namespaces §6.2](https://www.w3.org/TR/xml-names/#defaulting).

This is not complete W04 or global parse-once dispatch: schema-specific types,
ranges, QName-valued content, extension policy and P-B/P-C remain open. Existing
resource bounds are retained, not newly justified as device capacity limits.
No new dependency, public API, schema table or service operation is introduced.

P-A local gate: formatting, both workspace Clippy modes, 1,155 all-feature and
1,075 default tests passed (4 ignored each); inventory remains 159 declaration
sites / 157 routes / 260 direct reader occurrences. These counts include the
existing known-gap assertions and do not close K13–K18.

## Structured fault foundation

The later P-D prerequisite replaces the private string-only `RequestError` with
28 explicit variants. Parsing and scoped accessors select variants at the point
of failure; `message()` preserves the existing static diagnostics used by the
two DeleteProfile handlers. No request payload is stored in an error. This is an
internal representation change, not global validation or a new SOAP fault mapping.
Future boundary policy must match variants rather than diagnostic substrings.

Sensitivity: temporarily returning `MissingField` for a structured scalar made
`absent_empty_scalar_and_subtree_are_distinct` and
`misleading_nested_fields_are_not_selected` fail at enum payload assertions in
the full workspace all-feature no-fail-fast run (log `1789042352_cargo_test.log`).
The mutation was restored. Existing malformed-input diagnostic and DeleteProfile
wire regressions remain in place. Formatting and both workspace Clippy modes
passed; restored suites passed 1,184 all-feature and 1,100 default tests (5
ignored each), and inventory self-tests/reconciliation passed unchanged. This
internal-only slice does not expand the externally validated instance corpus.

P-C has a private `Fault` representation with typed Sender/Receiver code,
ordered subcodes and reason. Trusted QName definitions are compile-time ASCII
NCNames; each Value carries its own namespace binding, so repeated prefixes with
different namespaces cannot contaminate one another. This is not an arbitrary
vendor/injection QName API. Literal reason text is escaped once, XML-invalid
characters become U+FFFD, and CR is serialized as a character reference.

Only `auth::auth_fault` and the empty-chain defensive Receiver response migrate
in this slice. K20 was reproduced before the fix: the auth QName was unbound,
and an XML-shaped reason inserted a child and changed text. Both tests failed at
their intended assertions. The fix keeps `s:Sender`, `wsse:FailedAuthentication`
and the existing credential-policy decisions. Fault injection and ordinary service
fault mapping remain on the legacy path. Authentication request parsing remains
the old local-name reader; this is not W08 security acceptance.

Nested generic Fault controls independently inspect QName scope/depth and assert
that the client and health consumers retain the FIRST subcode, not the deepest
one. Authentication remains classified as an auth failure; the generic nested
error does not. The CLI subprocess control uses a loopback auth-enforced mock,
JSON and plain-table modes: exit 20, DEVICE_CONNECTION_FAILED, exact reason and
non-retryable classification are preserved. No real camera or credentials are used.

The two auth controls failed before implementation. A subsequent full-workspace
mutation run changed the auth code and the two generic fixtures: the auth payload,
both generic Fault tests, existing chain-order control and CLI JSON control all
failed at the intended assertions. All mutations were restored. No narrowed test
filter hid the CLI target from this mutation run.

SOAP design reference: [SOAP 1.2 Part 1 §5.4](https://www.w3.org/TR/soap12-part1/#soapfault).
Optional structured Detail, complete ordinary code mappings, HTTP status,
remaining post-success replay outcomes and broad nested-consumer coverage are still open.
No public `SoapError` field is added or redefined; its docs now state the existing
first-level/prefix-preserving subcode and extracted-text Detail limitations.

Local acceptance: formatting, default/all-feature workspace Clippy, 1,167
all-feature and 1,087 default tests passed (4 ignored each); Rust 1.88 workspace
check passed. Inventory remains 157 routes / 159 Action sites / 260 direct readers.
Prior checker commit `9469bb6` passed all 23 jobs in CI run 34456850826; that hosted
run does not cover this subsequent Fault change.

## Committed binding effects

The four Media1 video source/encoder Add/Remove handlers and two Media2 generic
binding handlers now emit ProfilesChanged only after their atomic binding plan
returns Ok. Their exact Actions join built-in commit tracking; successful plans
retire the same three complete profile-read Actions as creation/deletion.
Idempotent removal remains a successful plan and conservatively retires reads.
Field parsing, ordinary Fault mappings and configuration-conflict semantics are
unchanged by this effect slice; it does not make every accepted binding conformant.

The two transport controls cover all six routes, same-sensor configurations,
missing-profile and late-missing-configuration refusal, complete expected state,
all three profile views, already-empty removal, independent instances, and an
unrelated service recording with the old binding-family spelling. The original
family invalidation retired that unrelated recording even for a refused write.
No host/device network or media effect is simulated. Standalone ReplayResponder,
configuration writes and additional dependencies were still open at this effect
checkpoint. Later selected source/encoder/audio/metadata writes and PA1 reference
reads have their own effects and tests; concurrent/callback visibility remains
open, and invalidation still occurs after the caller's state hook.

## Committed creation effects

Both CreateProfile route arms now pass the same private effect slot used by
deletion. Only `CreateOutcome::Created` sets `ProfilesChanged`; typed Name
refusals and duplicate-token refusals do not. Built-in replay defers legacy
invalidation for exactly those two additional Actions. Committed creation retires
Media1 GetProfile/GetProfiles and Media2 GetProfiles using complete Action
identities, rather than the singular `Profile` family. This conservatively retires
all recorded singular profile reads; it is not token-specific invalidation.

`tests/mock_replay_effects.rs` adds HTTP/in-process controls for both service
creations, Name and duplicate-token refusals, full state equality, all three read
views, unrelated service recordings and independent instances. K18's successful
creation/stale-list baseline is now a corrected state/list regression. The shared
chain's existing fault/auth/raw-response ordering is unchanged; its deletion
observer test remains the generic short-circuit control, not a new CreateProfile
authentication acceptance test. The observer still runs after the state hook;
callback/concurrent visibility is not made transactional. Standalone public
ReplayResponder and additional read dependencies remain W19 work. Binding effects
have since migrated in the slice above.

## Committed deletion effects

Initial deletion-effect slice: P-C/W19 carries an optional private `Effect` alongside synthetic XML.
The existing two DeleteProfile route arms pass a per-request effect slot; only
their `Deleted` branch sets `ProfilesChanged`. The terminal invokes its private
observer after the handler completes, not by scanning XML or subscribing to a
generic persistence hook. `RequestCtx` fields and `Responder::respond` are unchanged.
The ordinary `dispatch` wrapper still returns only XML for internal analysis users.

Built-in MetamorphTransport and HTTP replay clones defer invalidation for the two
exact DeleteProfile Actions. A committed deletion retires Media1 GetProfile and
GetProfiles plus Media2 GetProfiles by complete Action identity. Missing/fixed
refusals retain recordings; other-service lookalikes and independent instances
remain untouched. K17's old known-gap test is now a preservation regression.
`tests/mock_replay_effects.rs` exercises both service writes, both transport paths,
all three selected read views, full state equality and unrelated/instance controls.
`committed_effect_observer_is_not_a_request_or_fault_hook` checks injected Fault,
auth, raw custom response, invalid input, successful deletion and repeated refusal.

The public standalone ReplayResponder constructor retains its existing policy:
it cannot observe a caller-owned downstream responder. Built-in clones enable the
private commit-aware path only where the terminal is owned. This is a staged
migration, not a public configuration switch or whole W19 acceptance. Other
mutations outside the subsequently selected profile/source/encoder/audio/metadata
commit paths retain the legacy family policy; classified acknowledgment-only
operations never invalidate. The standalone constructor still lacks downstream
commit observation.
Additional profile-dependent reads, malformed Action handling, callback
ordering and concurrent linearizability remain open. The effect observer runs
after the existing state-change callback; this slice does not make that callback
and replay invalidation atomic or add rollback.

The inventory extractor now accepts multiline dispatcher parameter lists,
with an additional positive self-test and all prior rejection checks retained.
The two ledger argument lists include the effect slot; the route/Action/reader
counts remain unchanged. No schema-derived metadata or new runtime dependency
is introduced.

Deletion-effect verification: restoring early invalidation made K17 and both
transport regressions fail; suppressing committed-effect delivery made the
observer control and both transport regressions fail. Both full-workspace,
all-feature no-fail-fast mutation runs exited unsuccessfully at assertions; all
mutations were restored. Formatting, both workspace Clippy modes, narrow mock
Clippy, both warnings-as-errors documentation builds and all 24 packaging
controls passed. The restored suite passed 1,174 all-feature and 1,090 default
tests (5 ignored, 20 suites each). A fresh external corpus contained 34 XML
instances, all accepted by pinned strict Xerces XSD 1.1 validation; this is not
semantic conformance or whole-programme acceptance.

## Exact Action routing

K06 routing sub-slice, based on `4bcb024`: `respond_with_effect` now splits the
last separator and matches the whole preceding service/port identity. Events
operations additionally belong to their particular port; the shared dispatcher
is not permission to accept another port's operation tail. Public client/session
Action declarations and the 157 routed operations are unchanged.

The existing source Action inventory supplies the identity set; pinned Events
and WSN resources were checked externally. [Basic Profile 2.0 R2744 and R2900](https://docs.oasis-open.org/ws-brsp/BasicProfile/v2.0/BasicProfile-v2.0.html)
support equality of declared Actions. R2757 separately permits omission of the
Content-Type action parameter: this routing repair does **not** implement that
HTTP fallback. SOAP 1.2 status selection, media type/encoding, WSA consistency,
body identity, parse-once dispatch and generic fault mappings were open at this
routing checkpoint; the later P-D section records their implemented subset.

The source-wide `action_aliases_never_reach_a_service_handler` control mutates
every extracted client Action in five ways and asserts the exact existing
unsupported response, absent committed effect and complete unchanged state.
The two `*_action_identity_rejects_aliases_before_state_changes` controls add
wrong Events ports and an actual hostname write through HTTP/in-process entry
points, checking that only the canonical write notifies. All three failed at
payload assertions against the old routing in the full all-feature no-fail-fast
run (local log `1789041634_cargo_test.log`); the hostname probes exposed an actual
unwanted write. Existing source-wide positive routing and chain-order tests are
retained. Formatting, both workspace Clippy modes and both warnings-as-errors
documentation builds passed. Restored workspace suites passed 1,184 all-feature
and 1,100 default tests (5 ignored, 21 suites each). Inventory self-tests and
159 Action sites / 157 routes / 260 readers remain unchanged. Fresh external
corpus 07 passed strict Xerces XSD 1.1 validation for all 34 selected instances;
neither the corpus nor ignored tests imply whole-programme acceptance.

Scope: normal synthetic routing only. Public raw responders, suffix-based fault
injection and legacy replay invalidation remain separate work. The unknown-Action
fault retains its existing flat code/reason; it is not accepted as the final
normative fault contract. No public API or installed binary changes.

## Parsed synthetic boundary

P-D slice based on `4f04f3b`: a private source-derived `Route` owns service/port,
operation and body identity. Both normal synthetic entry points parse once after
fault/auth/custom/replay precedence, then check the identified operation before
either static or stateful dispatch. DeleteProfile borrows that operation rather
than reparsing; `required_text` is now test-only. Other handlers still use legacy
field readers. The source index is now 159 Action sites, 157 routes and 258 direct
reader occurrences (243 production, 15 test; 77 production enclosing symbols).

Checks cover bounded XML parsing, one operation, namespace identity, SOAP 1.2
Envelope with optional Header before Body, whitespace-only container text and
qualified header blocks. Qualified standalone operations remain supported by the
shared engine; this is not acceptance of standalone payloads as an HTTP SOAP
binding. Thirty typed diagnostics select generic faults without string matching.
Core generic faults are distinguished from the explicitly mock-specific
`urn:oxvif:mock:error` resource/DTD policies. Limits remain 2 MiB of UTF-8 text,
depth 64 and 16,384 nodes; these do not represent advertised hardware capacity.
See the public [request boundary](../mock-server.md#synthetic-request-boundary)
for the supported scope.

`mock_request_boundary` exercises static reads and hostname writes through HTTP
and in-process paths. It asserts full unchanged serialized state, no hook on
rejection, exact fault payloads and independently resolved Code/Subcode QNames;
valid prefix aliases and a committed write remain positive controls. The byte
limit has a separate in-process control; HTTP byte-limit mapping is not accepted.
The new quirk control proves malformed stored requests are not normalized and
the recorded request/response remain unchanged when the stricter baseline faults.
Normal source-routing and legacy shape probes now supply identified operation
XML instead of empty strings or bare fragments, avoiding generic-fault-only runs.

Evidence: both initial boundary controls failed against the old implementation
(`1789042812_cargo_test.log`). Disabling envelope-version/operation identity checks
failed five controls, including the quirk baseline and actual DeleteProfile
identity protection (`1789043524_cargo_test.log`). Mutating the fault namespace
and byte-limit classification failed four controls, including expanded QName and
resource-policy assertions (`1789043659_cargo_test.log`). Both mutations were
restored. The restored full workspace all-feature run passed 1,188 tests with
5 ignored in 22 suites; the default run passed 1,103 tests with 5 ignored in
22 suites. Formatting, both workspace Clippy modes, inventory self-tests and both
warnings-as-errors documentation builds passed.
Fresh external corpus 08 passed strict Xerces XSD 1.1 for its 34 selected
instances; it does not include the new generic boundary faults. The legacy
external shape probe passed all unchanged zero-finding pins: 158 responses,
111 success payloads, 47 faults, 1,242 anchors, 1,431 skipped children and 398
checked attributes. More payloads are reached after wrapping its previously bare
fields; those legacy request fields are not a normative request corpus.

At the P-D checkpoint, remaining W03/W07/W08/W19 work included HTTP action
fallback/consistency, media type/encoding/status/endpoint rules, SOAP mustUnderstand/encodingStyle and
attribute policy, processing instructions/outside comments, scoped WSSE/auth,
operation-specific field semantics, ordinary service faults and replay effects.
Later scoped-auth and selected service/effect slices supersede the corresponding
pending items; full HTTP binding and dependency closure remain unaccepted.
Raw fault/custom/replay responses retain their earlier precedence and bytes.
No public API, error type, CLI exit code or installed binary was changed.

## State hook snapshot work

Implemented W18 slice, baseline `c6af85b`: `MockState::notify` formerly invoked
hooks under a read lock acquired after releasing the mutation's write lock. Both
the blocked reentrant write and wrong-snapshot observation were reproduced by
new controls against that implementation (`1789045613_cargo_test.log`).

The shared mutation helper now captures an owned `DeviceState` snapshot within
the original write lock only when a hook is registered, then invokes callbacks
after releasing the lock. Conditional commit predicates retain outside-lock
evaluation and refused outcomes do not notify. Public signatures are unchanged.
`change_hooks_release_state_lock_before_bounded_reentrant_writes` probes lock
availability before attempting a bounded nested mutation, so regressions fail
promptly rather than hanging. It covers modify, returning and conditional entry
points, exact outer/nested snapshots, return values and rejected outcomes.
`conditional_change_hook_retains_its_commit_snapshot_after_an_intervening_write`
deterministically interposes another mutation via the outside-lock predicate;
the delayed notification must carry the first mutation, including non-persisted
event state, not a fresh read of the second. No scheduling or sleep is required.

Callbacks are not serialized across threads and may run out of commit order.
Persistence owners must coordinate mutations or version their stored snapshots;
callback owners must prevent their own infinite recursion. This fixes the
selected K08 lock/snapshot defects, not every W18 queue/read snapshot or W19
replay visibility boundary. No protocol response or official corpus was changed.

Restored verification: 1,192 all-feature and 1,107 default workspace tests passed
(5 ignored, 23 suites each), both Clippy modes, formatting, both warnings-as-errors
documentation builds and unchanged 159/157/258 inventory self-tests passed.
Existing HTTP/in-process committed-effect and state-hook controls stayed green.
No new external schema acceptance is claimed for this state-only slice. Prior
selector commit `c6af85b` passed hosted CI run 34480290494.

RS1 (2026-09-22): [four scoped read selectors](../done/mock-fidelity-read-selectors.md) are complete as a bounded W04 batch across Media/PTZ/Recording. Shared rendering now preserves escaped values and OSD structure; the selected corpus expands to 170 instances / 50 operations and passes local strict Xerces. Full operation, lifecycle, fault and capability coverage remains open.

EP1 (2026-09-22): [event pull consistency](../done/mock-fidelity-event-pull.md) applies the active lexical filter to queued IO and snapshots selection/filter atomically. Concurrency/reentrant controls and four client captures supplement RS1; per-subscription lifecycle and full topic semantics remain open.

OS1 (2026-09-23): [bounded OSD CRUD](../done/mock-fidelity-osd-crud.md) adds scoped candidates, atomic per-source quotas, binding refusal and commit-only persistence/replay. Client coordinate/color/persistence XML and quota parsing are corrected. Selected external corpus: 198 instances / 56 operations. Background color, temporary text and arbitrary write extensions refuse explicitly; URI/source-mode and wider W10 work remain open.

AF1 (2026-09-23): [bounded auth freshness/replay](../done/mock-fidelity-auth-freshness.md) is delivered. Authenticated nonce admission is atomic and bounded, stale/future/replayed tokens refuse without device hooks, and clock rollback cannot reopen evicted intervals. External corpus: 224 XML / 60 Actions; AF1 request Security headers are removed for credential-free export. Roles, HTTP binding and structured/raw injection remain Q02 work.
