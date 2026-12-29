# Dependency pitfalls — feature-unification footguns

A running log of *weird* dependency breakages that pass our own CI but blow up
in a downstream user's workspace. The common thread: **Cargo feature
unification only ever *adds* features (it takes the union across the whole
build graph), so a sibling crate we never named can flip a dependency's
feature on for us.** The dangerous shape is a **public API gated
`#[cfg(not(feature = X))]`** — it *disappears* the moment any crate enables
`X`, and we get a compile error we can't reproduce in isolation.

This file is dev-only and explicitly excluded from the published crate;
selected public guides under `docs/` are included. Linked from `CLAUDE.md` →
checked before every publish.

| Section | Purpose |
| --- | --- |
| [Historical encoding failure](#case-1--quick-xml-encoding-removes-attributeunescape_value) | Why downstream feature tests exist |
| [Audit procedure](#how-to-audit-for-new-instances-run-before-each-publish) | Review steps |
| [Audit log](#audit-log) | Version-specific findings |
| [Current XML and digest migration](#017--quick-xml-042-and-sha2-011) | Current APIs and compatibility gates |
| [Post-0.17 maintenance](#post-017--reviewed-maintenance-batch-2026-09-22) | Reviewed updates, rustls advisory fix and keyring migration boundary |
| [Keyring migration](#after-0190-2026-12-29-keyring-363-to-keyring-core-11-and-one-store-per-platform) | The credential stores the CLI uses, and why not the `keyring` facade |

---

## Case 1 — `quick-xml` `encoding` removes `Attribute::unescape_value`

**Fixed in:** 0.9.9 · **File:** `src/soap/xml.rs`

### Symptom

`oxvif` compiled fine on its own and in CI, but a downstream Tauri project that
also depended on `calamine` failed to build:

```
error[E0599]: no method named `unescape_value` found for struct `Attribute<'a>`
   --> .../oxvif-0.9.8/src/soap/xml.rs:217
help: there is a method `decode_and_unescape_value` with a similar name
```

### Root cause

`quick-xml` 0.39 gates `Attribute::unescape_value` with
`#[cfg(any(doc, not(feature = "encoding")))]`. `calamine` enables
`quick-xml/encoding`; feature unification turns it on for *our* `quick-xml`
too, so the method we called vanished. Confirmed with:

```
cargo tree -e features -i quick-xml   # shows the `encoding` feature edge
```

### Fix

This is the historical 0.39 fix. For 0.42, use the string-based API described
in the [current migration](#017--quick-xml-042-and-sha2-011); `Reader::decoder`
no longer exists.

Go through the always-available decoder variant instead:

```rust
// before — disappears under the `encoding` feature
let value = attr.unescape_value()?;
// after — present with `encoding` on or off; input is always UTF-8 `&str`
let decoder = reader.decoder();              // capture once before the loop
let value = attr.decode_and_unescape_value(decoder)?;
```

> The upstream issue suggested `quick_xml::Decoder::utf8()` — **that does not
> compile**, the constructor is `pub(crate)`. Use the reader's own
> `decoder()`, which is public.

### Regression guard

`Cargo.toml` dev-dependencies pin `quick-xml = { features = ["encoding"] }`, so
`cargo test` always compiles the library with `encoding` unified on — exactly
as a downstream crate would. A future call into an `encoding`-gated API now
fails our own test build instead of only a user's workspace.

---

## How to audit for new instances (run before each publish)

Do this **after `cargo outdated`**, because the risk is introduced when a
dependency *updates* and adds a new feature or newly gates an existing public
API behind `not(feature = …)`.

1. List the crates `oxvif` calls into directly (anything `use`d from
   `src/`), and for each, scan its source for **public** items gated on
   `not(feature)`:

   ```sh
   # in a dependency's source dir
   grep -rn -A2 'cfg(not(feature' src/ | grep -B1 -E 'pub (fn|struct|enum|trait|use|mod|const) '
   ```

   A hit means "this public item disappears when that feature is enabled."
   Cross-check whether `oxvif` actually calls it. (As of 0.9.9, `quick-xml`
   was the only real instance; `serde`/`serde_json`/`tracing` hits are
   `no_std` / macro-internal plumbing we don't touch.)

2. If a *new* feature appeared on a direct dependency since the last release
   (visible in the `cargo outdated` / changelog review), check whether
   enabling it would gate away anything we use.

3. When in doubt, reproduce the way a downstream crate sees us: a scratch crate
   that depends on `oxvif` **and** force-enables the suspect feature
   (`dep = { features = ["…"] }`), then `cargo build`.

---

## Audit log

### After 0.19.0, 2026-12-29: keyring 3.6.3 to keyring-core 1.1 and one store per platform

`cargo audit` began to fail on 2026-12-26, when
[RUSTSEC-2026-0724](https://rustsec.org/advisories/RUSTSEC-2026-0724) was filed
against `zbus` 4.4.0. No build of the CLI compiled that crate. `keyring` 3.6.3
names its unused `secret-service` backend in a weak dependency feature
(`crypto-rust = ["dbus-secret-service?/crypto-rust", "secret-service?/crypto-rust"]`),
Cargo keeps such a dependency in the lockfile, and the lockfile is all
`cargo audit` reads. `zbus` 4 has no fixed release and `secret-service` 4.0.0
accepts no other, so the entry could leave only together with `keyring` 3.

This settles the question the [disposition](#keyring-42-disposition) left open:
**explicit stores, not the `v1` facade of `keyring` 4.2.0.** The facade picks the
zbus Secret Service store on Linux and opens its store once for the process.
`crates/oxvif-cli` depends on `keyring-core` 1.1.1 and on one store per platform:

| Platform | Store crate | Where an entry is |
| --- | --- | --- |
| Windows | `windows-native-keyring-store` 1.1.0, without its `search` feature | Credential Manager target `<reference>.oxvif` |
| macOS | `apple-native-keyring-store` 1.0.3, feature `keychain` | generic password of the login keychain, service `oxvif`, account `<reference>` |
| Linux | `dbus-secret-service-keyring-store` 1.1.0, features `crypto-rust` and `vendored` | item of the default collection with the attributes `service`, `username` and `target = default` |

These are the places keyring 3.6.3 used, read from the source of both versions.

- **Linux passes the modifier `target = default`.** With it an item has the
  attributes keyring 3 wrote, and each version finds the item of the other with
  its first search. Without it the new store writes no `target`, and keyring 3
  reaches such an item only through its fallback search for items of keyring 1.
- **The store is opened for each operation and not kept**
  (`entry` in `crates/oxvif-cli/src/credential.rs`). A store that could not be
  reached is tried again by the next operation. On Linux opening it connects to
  the Secret Service, which keyring 3 did inside the operation, so that failure
  is still reported as a failure of the operation ("could not load the secret").
  `system_store_unavailable_contract` asserts the text.
- The Linux backend is still `dbus-secret-service` over a vendored libdbus,
  4.1.0 before and 4.2.1 now.

Lockfile: 428 packages before, 380 after. 58 entries left, among them
`keyring`, `secret-service`, `zbus`, `zbus_macros`, `zbus_names`, `zvariant`,
`zvariant_derive`, `zvariant_utils`, the `async-*` crates under them,
`security-framework` 2.11.1 and `windows-sys` 0.59.0 and 0.60.2. Ten came:
the three stores, `keyring-core`, and newer versions of five crates already
locked (`dbus-secret-service` 4.2.1, `libc` 0.2.192, which it requires, and
`openssl`, `openssl-macros`, `openssl-src` and `openssl-sys`).

**`openssl` is still in the lockfile and still built by nothing.**
`dbus-secret-service` names it the same way
(`vendored = [..., "openssl?/vendored"]`), so
`cargo tree --workspace --all-features --target all -i openssl` prints nothing
while `cargo audit` reads four `openssl` entries. An advisory against one of
them would fail the audit job as RUSTSEC-2026-0724 did. Before changing a
dependency for such an advisory, run that `cargo tree` line for the crate it
names.

Feature unification: none of the four crates has a feature that removes an API.
`windows-native-keyring-store` only adds `search` (and `regex`) with its default
feature, which the CLI turns off and does not call.

Checked on this change, before the push:

- `cargo audit`: zero vulnerabilities and no warning, across 380 locked
  packages. `cargo tree --workspace --all-features --target all -i zbus` now
  fails with "did not match any packages".
- Windows: the full gate (format, the three clippy lines, 1,614 all-feature and
  694 default library tests, 308 CLI tests) and
  `cargo +1.88.0 check --workspace --all-features --locked`.
- Linux, under WSL with Rust 1.99.1: `cargo check` and `cargo clippy` of the CLI
  with all targets, its `credential` unit tests, and
  `system_store_unavailable_contract` without a D-Bus session. Reporting the
  failure to open the store as "access" instead of the operation turns that
  test red.
- macOS: not compiled. The resolved graph for both Apple targets selects
  `apple-native-keyring-store` and `security-framework` 3.7.0.
- Entries shared with keyring 3.6.3:
  `packaging/check_keyring_migration.py` now compares keyring 3.6.3 with
  `SystemCredentialStore` of the checkout, so it probes the code that ships.
  It was type-checked on Windows and not run. The
  [probe of 2026-09-22](#native-migration-probe-2026-09-22) passed on Windows
  with the same store configuration, `Store::new()`.

CI on `ff96697`, the commit of this change (run 52511246361, 28 jobs, all
green):

- `Security audit` passes again.
- `Native credentials` on Windows, macOS arm64, macOS Intel, Linux x86_64 and
  Linux arm64: the lifecycle test passes, and the probe prints
  `PASS: keyring 3.6.3 <-> credential store of this checkout` on each of the
  five. So on every supported platform an entry of keyring 3.6.3 is the entry
  the new store reads, updates and deletes, and the reverse. The two Linux
  runners also pass `system_store_unavailable_contract`.
- `MSRV` passes on Ubuntu and Windows, which is Rust 1.88 on Linux.
- `Tests` and `CLI smoke` pass on all five runners, both macOS ones among them.

Still not checked: a locked store, a store that refuses access, and a second
operation that succeeds after a first one failed. The mapping of those errors to
the one redacted error of the CLI is tested
(`native_backend_error_contract_does_not_echo_sensitive_context`); the native
behavior is not.

### 0.19.0, 2026-12-18: digest_auth 0.4, if-addrs 0.16, rtsp-types 0.2, jsonschema 0.66

Four direct dependencies moved one breaking version, one commit each
(`bfe7453`, `7d972cb`, `b7b9d49`, `987d89f`). The same pre-publish audit also
covers the lockfile-only move off yanked `serde` 1.0.229 and
`pin-project-lite` 0.2.17 (`5b38e12`).

| Update | Gated public items, old / new | Feature map |
| --- | --- | --- |
| digest_auth 0.3.1 → 0.4.0 | 0 / 0 | unchanged (`http` optional) |
| if-addrs 0.15.0 → 0.16.0 | 0 / 0 | unchanged |
| rtsp-types 0.1.3 → 0.2.0 | 0 / 0 | unchanged |
| serde 1.0.229 → 1.0.230 | 3 / 3, identical | unchanged |
| pin-project-lite 0.2.17 → 0.2.19 | 0 / 0 | unchanged |
| jsonschema 0.56.0 → 0.66.1 (CLI dev-only) | 6 / 6, identical | adds `json-text` and `jsonb`; `arbitrary-precision` now pulls `fraction` instead of `num-bigint` |

"Gated public items" counts `pub` declarations within two lines of a
`cfg(not(feature …))`, by step 1 above, in the registry sources. No update adds
or removes one, so no newly enabled feature can take away an API oxvif calls.
The jsonschema feature changes stay in the test graph: `cargo tree --workspace
--all-features -e normal,build --target all -i` prints nothing for regex,
ahash or fancy-regex, which moved with it.

`digest_auth` 0.3.1 stays locked as well: `diqwest` 3.2.0, its latest release
and the SOAP transport's Digest support, still requires it. Re-resolving for
0.4 also moved a dozen crates' `windows-sys` range dependencies onto 0.61.2;
all three `windows-sys` versions stay locked.

`keyring` stays at 3.6.3. The [disposition](#keyring-42-disposition) below
still holds: only Windows has cross-version native evidence.

### Push integration, 2026-12-16: serde_json 1.0.157 and url 2.5.9

CI's `cargo audit` failed on the first push after 0.18.0 because of advisories
published after that release:

- `serde_json` 1.0.154: RUSTSEC-2026-0649, RUSTSEC-2026-0650 and
  RUSTSEC-2026-0659.
- `url` 2.5.8: RUSTSEC-2026-0592.

The lockfile patch moves `serde_json` 1.0.154 → 1.0.157 and `url` 2.5.8 → 2.5.9.
`url` 2.5.9 requires `form_urlencoded` 1.2.3, so that crate moves 1.2.2 → 1.2.3.
`cargo update -p url` alone leaves `url` where it is, because it will not move
that second package; `--precise 2.5.9` does. No other package version changes,
and no dependency list changes.

All three new versions declare a rust-version at or below the workspace's 1.88.
Their registry feature maps are identical to the old versions'. A scan for
public declarations behind negative feature guards finds the same items in the
old and new sources and nothing new.

The 7 allowed warnings are unchanged: unmaintained `zbus_names`, `zvariant`
and `zvariant_derive`; yanked `pin-project-lite` 0.2.17 and `serde`,
`serde_core`, `serde_derive` 1.0.229. They stay outside this patch.

### Push integration, 2026-11-10: Tokio 1.53.1 to 1.53.3

The targeted lockfile patch addresses RUSTSEC-2026-0386. The registry manifests'
feature maps are identical. A source scan of negative feature guards and nearby
public declarations found no disappearing public API; this repository does not
call `AsyncFd`. Upstream's 1.53.3 changelog adds unsafe registration constructors
and deprecates the affected safe constructors. Existing workspace tests and both
Clippy feature modes verify the APIs used here after the patch.

Compared with the merged security-release lockfile, Tokio is the only package
whose version changes. Cargo also normalizes existing `windows-sys` dependency
edges to already locked versions; no additional package version is upgraded.
The remaining outdated packages, including keyring 4, stay outside this patch.
See the [dated advisory follow-up](done/dependency-audit-2026-10-23.md#push-integration-follow-up-2026-11-10)
for warning applicability and validation results.

Record the *outcome* here, not just that an audit happened — the next audit is
much cheaper when it can start from "these were clear last time, and why".

### 0.15.0 — `base64` 0.22 → 0.23

The only direct dependency behind by a major; everything else moved within
semver via `cargo update`.

**No Case-1 footgun.** base64 0.23 has **zero** public items gated on
`not(feature = …)` — the audit grep above returns nothing for it. The only hits
across every crate `oxvif` calls into were `tracing`'s `__disabled_span`, which
is the macro-internal plumbing this file already dismisses. **No code change was
needed:** the `Engine` trait plus `engine::general_purpose::STANDARD` API that
`src/soap/security.rs` and `src/mock/auth.rs` use is unchanged.

**A different shape worth naming: a new default-on feature called
`simd-unsafe`.** 0.23 added runtime-dispatched AVX2/NEON engines behind it, on by
default. Not a footgun — it gates nothing away — but oxvif base64s a 16-byte
nonce and a 20-byte SHA-1 digest on the WS-Security path, so SIMD buys nothing
measurable. `Cargo.toml` therefore takes base64 as
`{ default-features = false, features = ["std"] }`.

Verified, because "we declined it" is a claim about the build graph:

```sh
cargo tree -e features -i base64@0.23.0 --all-features   # alloc + std only
```

**And verified that declining it is not load-bearing.** Feature unification only
ever adds, so a downstream crate that takes base64 with default features turns
`simd-unsafe` back on for us. Reproduced per step 3 — a scratch crate depending
on `oxvif` plus `base64 = "0.23"`:

```
├── base64 feature "default"
│   ├── base64 feature "simd-unsafe"     <-- re-enabled by the sibling
```

…and it compiles and runs fine. So this is a **default we choose, not a guarantee
we make**, and the distinction is why declining it is safe rather than fragile.
Do not write it up in the README as "no unsafe in the dependency tree".

One thing to watch: **two** transitive dependencies still pull **base64 0.22** —
`hyper-util` and `reqwest` — a separate major that does not unify with ours, so
both are in the lock file. When *both* move to 0.23 the two collapse into one
and that sibling's default features will apply; the reproduction above is what
says that is a non-event.

Also in 0.23, and checked: `DecodeError::InvalidLastSymbol` now carries the
decoded value, so its `Display` text changed. `src/mock/auth.rs` only formats the
error (`"Invalid nonce base64: {e}"`) and nothing matches on the variant or
asserts the message, so nothing depends on it. MSRV moved to 1.71; ours is 1.85.

`cargo audit`: zero vulnerabilities, 245 crate dependencies.

### 0.17 — quick-xml 0.42 and sha2 0.11

quick-xml 0.42 events now hold UTF-8 strings. `XmlNode` and the optional schema
check use string local names, reference/CDATA access, and
`Attribute::normalized_value(XmlVersion::Implicit1_0)`. Unlike the old API in
Case 1, this method is unconditional in 0.42; `encoding` does not remove it.
Text still uses XML 1.0 line-ending normalization, and CDATA remains raw.
Namespace declarations are omitted, element text is trimmed only after joining
split events, unknown text entities are preserved, and the existing permissive
partial-document/invalid-attribute handling is unchanged. This migration does
not turn the DOM into a validating XML parser.

`tests/xml_compat.rs` was run against 0.41 before migration. It pins Unicode,
entities, CDATA, line endings, attributes, namespace stripping, and representative
malformed inputs. Normal test builds enable `encoding` through the dev-dependency.
`python packaging/check_xml_features.py` additionally runs these fixtures from
an isolated consumer with `encoding` off and on, verifies the actual feature
graph, and rejects registry versions absent from the workspace lockfile. Run
`cargo fetch --locked` first; the probe resolves offline and does not modify the
workspace lockfile. CI runs the probe as part of the Clippy job.

sha2 0.11 returns a digest array without the `LowerHex` implementation used by
the CLI. The shared fingerprint encoder now writes two lowercase hex characters
per byte, preserving `sha256:` plus exactly 64 characters. Regression constants
were captured using sha2 0.10.9 for a synthetic discovery record, its reviewed
import plan, and input `286` (whose digest starts with `00`). They are not values
calculated by the replacement encoder inside the assertions. Existing stale-plan,
atomicity, and idempotency tests remain in place. No registry or CLI schema
migration is required. Transitive sha2 0.10 remains where credential dependencies
require it; forcing a single version is outside this update.

The accompanying base64 0.23.1, ipnet 2.12.1, and async-trait 0.1.92 changes are
targeted lockfile updates. They do not change oxvif's base64 feature policy.
The 2026-09-07 audit found no known vulnerabilities across 411 dependencies.
`cargo outdated` still reports newer packages, including keyring 4.2; these are
not silently included in the six reviewed updates. They belong to later reviewed
maintenance batches, particularly the platform credential migration for keyring.

### Post-0.17 — reviewed maintenance batch (2026-09-22)

The local batch integrates the six updates from [PR #18](https://github.com/smiti1642/oxvif/pull/18),
reviewed at `38a193615eca7d04993d9c2f468dec59f6e0321a`. The PR title is stale;
its commit and diff contain six updates. [CI run 34795153522](https://github.com/smiti1642/oxvif/actions/runs/34795153522)
reports success for that exact head, including its 27 native, schema, credential,
MSRV and packaging checks. This is upstream evidence for the PR revision, not
native-platform acceptance of later local changes or a remote merge. The local
batch additionally fixes the advisory discovered by the fresh audit below.

| Update | Reviewed impact and compatibility evidence |
| --- | --- |
| reqwest 0.13.4 → 0.13.5 | SOAP, retry classification and snapshot HTTP share this client. Existing transport, auth, private-CA, timeout and snapshot tests exercise the update; no oxvif API migration is needed. |
| tokio-rustls 0.26.4 → 0.26.5 | TLS test fixtures and reqwest's transport graph; certificate/rejection controls stay enabled. |
| toml 1.1.5 → 1.1.6 | Fleet/config serialization and parsing; round-trip, invalid-input and no-clobber tests stay enabled. |
| dirs 6 → 7 | Direct dev dependency used only by the mock-server example's `home_dir()`. Registry source diff changes Windows `preference_dir()` from Local to Roaming; `home_dir()` and its dirs-sys 0.5 dependency are unchanged. The production CLI uses the separate `directories` crate. |
| ipnet 2.12.1 → 2.12.2 | Transitive reqwest network support; transport/discovery controls remain in the workspace gate. |
| jsonschema 0.53 → 0.56 | CLI test-only dependency; `validator_for` and `is_valid` compile and run against descriptor/envelope schemas, including explicit rejection controls. Remote schema retrieval stays disabled. |
| rustls 0.23.43 → 0.23.45 | Fresh `cargo audit` found [RUSTSEC-2026-0285](https://rustsec.org/advisories/RUSTSEC-2026-0285). Update the lockfile to the patched release; this is not covered by PR #18's earlier CI. |

The rustls fix requires aws-lc-rs 1.18 and rustls-webpki at least 0.103.14;
the resolved versions are aws-lc-rs 1.18.1, aws-lc-sys 0.45.0 and
rustls-webpki 0.103.15. Their declared MSRVs and rustls's are all 1.71.
The resolver also reuses getrandom 0.3.4 for tempfile 3.27.0's existing
`>=0.3.0, <0.5` constraint; no tempfile version/API changes. Review the complete
lockfile diff rather than treating a targeted update as necessarily one package.
The fresh audit after this patch reports no known vulnerabilities in 410 locked
packages. Downstream library consumers must update their own lockfiles; this
workspace lockfile does not impose a rustls minimum on their resolved graph.

Feature-unification review used the actual registry sources. None of the called
APIs is removed by a newly enabled feature. jsonschema's inverse gates concern
IDN format alternatives and arbitrary-precision error construction, neither used
directly here; toml's map-capacity alternatives retain the same API. Existing
quick-xml encoding-on/off downstream checks remain necessary and are rerun.
The TLS additions retain std/no-std alternatives and backend-selection gates;
the TLS fixture APIs used here do not disappear through feature unification.

reqwest now uses base64 0.23 and enables its default `simd-unsafe` feature through
unification. The direct oxvif declaration still disables defaults; it never
guaranteed the workspace-wide absence of that feature. base64 0.22 remains through
hyper-util. This is the sibling-default case documented above, not a new public
feature promise. The locked graph and existing auth tests are checked explicitly.

The declared MSRVs for reqwest/jsonschema/toml are at most 1.85, tokio-rustls is
1.71, and dirs/ipnet publish no rust-version field in these manifests. The
workspace stays at Rust 1.88; a locked local 1.88 check is required rather than
assuming compatibility from absent metadata.

Local acceptance after the rustls patch: format and both workspace Clippy modes
pass; all-feature/default workspace tests pass with 1,341 / 1,225 tests and seven
ignored in each. Rust 1.88 `cargo check --workspace --all-features --locked`
passes. The isolated quick-xml consumer passes all three fixtures with encoding
off and on, checks each actual feature graph and retains only locked registry
versions. `cargo audit` reports zero known vulnerabilities; Markdown links and
diff whitespace checks pass. Existing ignored native-store/external-resource
tests are not counted as passes. No new PR is created; work is committed directly
to the current branch.

#### Keyring 4.2 disposition

Superseded on 2026-12-29 by
[the migration](#after-0190-2026-12-29-keyring-363-to-keyring-core-11-and-one-store-per-platform).
What follows is the record of 2026-09-22.

Keep keyring 3.6.3 for this batch. The inspected 4.2.0 registry source declares
Rust 1.88, so MSRV is not the blocker. Its default `v1` facade delegates to
keyring-core and separate native-store crates; it lacks our existing
`windows-native`, `apple-native` and `sync-secret-service` feature names. Its
Unix facade selects zbus Secret Service, while the existing integration selects
the synchronous backend. Store initialization is cached once; an initialization
failure maps to `NoDefaultStore`.

A follow-up must decide explicit stores versus the v1 facade and preserve
`service = "oxvif"` plus the existing credential reference as account identity.
Acceptance must write synthetic credentials with 3.6.3, read/update/delete them
with the candidate, and verify rollback with 3.6.3 on Windows, macOS and Linux.
Also cover missing/locked/denied/unavailable stores, reconnect after initial
failure, generic redacted errors and cleanup. Memory-store tests and same-version
native round trips do not establish that migration. No user credentials are read
and no keyring dependency or store is changed by this review.


#### Native migration probe, 2026-09-22

`python -X utf8 packaging/check_keyring_migration.py --run-native` creates an
isolated scratch consumer of exact keyring 3.6.3 and 4.2.0 (v1 facade). Windows
Credential Manager passed both directions of synthetic Unicode create/read/update,
rollback reads, cross-version deletion and verified final absence. The v4 Windows
store resolved to windows-native-keyring-store 1.1.0. The unique account is under
service `oxvif`; no existing account is enumerated or modified. The runner uses
generic stage errors and cleanup on ordinary return. The production graph and
lockfile retain keyring 3.6.3. This is Windows compatibility evidence only, not
macOS/Linux, denial/lock/unavailable-store/reconnect acceptance or a decision to
adopt the facade. See [acceptance inputs](active/remaining-plan-acceptance.md).
