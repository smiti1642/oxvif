//! Does the mock emit XML the ONVIF schema actually declares?
//!
//! ## Why this exists
//!
//! The mock writes XML as hand-built strings, so it can emit a document no
//! schema allows and **all five gate lines stay green**. Nine instances have
//! been found so far, every one of them by a human reading a schema file by
//! hand:
//!
//! | found | the mock emitted | the schema says |
//! |---|---|---|
//! | 0.15.0 | `tt:AFModes` at the top of the focus options | that name is real, but only under `Extension` |
//! | 0.15.0 | `BitrateRange` at the top level of the options | only under `Extension` |
//! | 0.15.0 | Media1 options flat | wrapper + repeated entry |
//! | 0.15.0 | `DefaultAbsolutePanTiltPositionSpace` | `…Pant…`, double `t` |
//! | 0.15.0 | `tt:ScopeAttribute` | a different name entirely |
//! | 0.15.0 | Media2 `Audio` | `AudioEncoder` — **this one was a client bug** |
//! | 0.15.0 | Media2 `<tt:GovLength>` / `<tt:Profile>` elements | `xs:attribute` on the configuration — **also a client bug** |
//! | 0.15.0 | `tt:SystemLogUri` under `SystemLogUris` | `SystemLog`; `SystemLogUri` is the *type* — **also a client bug** |
//! | 0.15.0 | `tt:Encoding` wrapping the Media2 encoder instances | `tr2:Codec`, with `Encoding` one level *inside* it — **also a client bug** |
//!
//! Three of those were put back one at a time and each turned this test red on
//! the assertion (`8091892`, schema set of run 3):
//!
//! ```text
//! tt:AFModes          UNKNOWN-CHILD  6 → 7      UNKNOWN-NAME unchanged
//! PanTilt spelling    UNKNOWN-CHILD  6 → 10     UNKNOWN-NAME 12 → 16
//! tr2:Audio           MISSING-REQ.  23 → 22     UNKNOWN-NAME 12 → 13
//! ```
//!
//! Two things in that table are worth keeping. **`AFModes` moves
//! `UNKNOWN-CHILD`, not `UNKNOWN-NAME`** — the name is a real ONVIF element at
//! a deeper level, so it is an `Extension`-nesting defect rather than a
//! misspelling, and `docs/done/schema-shape-plan-2026-08.md` said otherwise
//! until this run measured it. And **`tr2:Audio` leaves the total at 63 while
//! moving two kinds**, which is why [`PINS`] is per-kind: a single total would
//! have let this release's client bug back in silently.
//!
//! Nine for nine by hand is not a strategy, and **every count in [`PINS`] being
//! zero does not say the class is closed.** Two things this file structurally
//! cannot see keep it open: a type carrying an `xs:any` sets `Ty::wild` and
//! suppresses `UNKNOWN-CHILD` for the whole type; and an element whose children
//! are all optional is schema-valid empty. Four of the ten instances above were
//! found *in spite of* the counts rather than by them.
//!
//! **This paragraph said *three* things until §5.11**, and the third was that
//! the file read `xs:element` and never `xs:attribute`. It does now — see
//! `MISSING-ATTR`, `UNKNOWN-ATTR`, `ATTR-AS-ELEMENT` and `ELEMENT-AS-ATTR` in
//! [`PINS`]. The one worth knowing about is `ATTR-AS-ELEMENT`, because it is
//! the *only* check here an `xs:any` cannot suppress: a wildcard licenses
//! children the type does not name, and a name the type declares on the
//! attribute side is not one of those. That is measured — putting `GovLength`
//! back as an element, the defect §5.5 records as having moved **nothing**,
//! now opens two rows.
//!
//! Reading attributes does not shrink the first blind spot, and it is worth
//! saying why rather than leaving it to look like an oversight: 325 of the
//! set's 335 `xs:anyAttribute`s are `##any`, as are 290 of the 393 `xs:any`s,
//! and both wildcards on `tt:VideoEncoder2Configuration` are. So refining the
//! wildcard by its `namespace=` — the obvious next move — would not have caught
//! any instance in the table above.
//!
//! Worse, **no other test in this repository can see any of it**:
//! `XmlNode` is namespace-stripped (`src/soap/xml.rs`) and every lookup matches
//! the local name only, so oxvif's own parser is namespace-blind and
//! order-independent. A response with every element in the wrong namespace, in
//! the wrong order, parses identically. `tests/mock_roundtrip.rs` and
//! `tests/mock_token_discrimination.rs` go through the client, so neither could
//! ever have caught one.
//!
//! ## Why it is `#[ignore]`d, and what that costs
//!
//! The ONVIF schema set is © ONVIF 2008-2025. The maintainer's decision
//! (`docs/done/schema-shape-plan-2026-08.md` §4, D2) is that **nothing derived
//! from it enters this repository** — not the files, not a generated index, not
//! a derived fixture, and **not a schema fact hardcoded here**. A
//! `const REQUIRED: &[&str] = &["TLS1.1", …]` in this file would be the same
//! redistribution wearing a different extension.
//!
//! So every element name, cardinality and sequence below is read at run time
//! from a directory outside the working tree. This file contains namespace URIs
//! and its own logic; nothing else.
//!
//! ```sh
//! OXVIF_ONVIF_SCHEMA=/path/to/schema \
//!   cargo test --features mock --test mock_schema_shape -- --ignored --nocapture
//! ```
//!
//! The directory needs the service WSDLs, `onvif.xsd`, `common.xsd`, and the
//! SOAP 1.2 envelope schema;
//! `onvif.xsd` alone anchors 19% of the output and is not the schema. Fetching
//! `b-2.xsd` as well is what made the three events findings visible at all.
//!
//! This remains ignored in schema-free developer runs. When explicitly selected,
//! missing resources now fail instead of returning successfully after a SKIPPED
//! message. A dedicated external CI gate is planned under the approved D3 policy;
//! the source-inventory CI job is not that gate.
//!
//! ## What it cannot see
//!
//! - **Values.** Ranges, enumerations, lexical spaces. A structural index
//!   carries names and cardinality. This is where reading attributes helps
//!   *least*: an `xs:list`-typed attribute holds a whole space-separated
//!   collection, so `ProfilesSupported="Main High"` and a one-element list are
//!   the same shape.
//! - **An optional attribute the mock never emits.** 49 of the reached types
//!   declare attributes and the mock emits far fewer than it could —
//!   `tt:SecurityCapabilities` 18 of 23, `tt:VideoEncoder2Configuration` 3 of
//!   7. Every one of those is `use="optional"`, so absence is legal and no
//!   check can call it. It is also exactly how `FrameRatesSupported` hid: a
//!   member the mock never emitted under any spelling.
//! - **An empty element whose children are all optional.** `<tt:SupportedPTZSpaces/>`
//!   was a real 0.15.0 defect and is schema-valid. Shape checking answers *is
//!   this well-formed*, never *does it mean anything*.
//! - **Whatever the corpus does not reach.** A third of the responses are SOAP
//!   faults, because the operation needs a body this file does not supply. Those
//!   now contribute Fault-shape evidence, not successful-operation evidence.
//!   [`PAYLOAD_FLOOR`] stops successful-payload coverage shrinking silently.
//! - **Requests.** Nothing here reads what the *client* sends, which is how
//!   `set_storage_configuration` shipped five elements in `tt:`.
//!
//! `children skipped` is **not** on this list, though it was read that way for
//! most of the sweep. 1149 of the 1152 are text leaves — `xs:int`, `xs:float`,
//! `xs:anyURI` — with nothing inside to judge, so the count rising means the
//! mock emits more values, not that the blind spot grew. The three that are not
//! leaves are what [`PINS`] §5.12 is about.
#![cfg(feature = "mock")]

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use oxvif::mock::MockTransport;
use oxvif::transport::Transport;

// ── Namespace URIs. The only external constants this file is allowed. ────────

const XS: &str = "http://www.w3.org/2001/XMLSchema";
const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
const WSDL: &str = "http://schemas.xmlsoap.org/wsdl/";
const SOAP_ENV: &str = "http://www.w3.org/2003/05/soap-envelope";

// ── Pins ─────────────────────────────────────────────────────────────────────

/// Distinct findings per kind, against the schema set described in the lab's
/// `NOTES.md` run 3.
///
/// **These are pins, not targets.** A fix lowers one and the test says so; a
/// regression raises one and the test says that too. Never edit a number to
/// make a run green — read the diff the failure prints first.
///
/// Quoted in `docs/done/mock-schema-conformance-2026-08.md` §1 and in the
/// lab's `NOTES.md` (run 3). Change one here and both are wrong.
///
/// Movement so far:
///
/// - `8091892` … `1e92fbc` — 16 / 23 / **12** / 6 / 6, the baseline this file
///   landed with.
/// - §5.0, `GetDigitalInputs` to the DeviceIO service — `UNKNOWN-NAME` 12 → 11.
///   The one row was the `DigitalInputs` *child*; the response root itself was
///   the corpus's single **unanchored non-fault root** and contributed nothing
///   to any count, because an unanchored root is not judged at all.
///
///   Measured, and the reason the anchoring assertion below exists: putting
///   only the wrapper's namespace back leaves all five numbers here at
///   16 / 23 / 11 / 6 / 6 and the run still fails — on the anchoring assertion.
///   **The pins do not see a wrong-service defect.** They saw one row of this
///   one by luck, because the mock happened to render the child in the same
///   wrong namespace.
/// - §5.1, namespace correctness — `WRONG-NS` 16 → **0**, no other kind moved.
///   Four families, and three of them could not have been fixed by any rule
///   about element *names*: storage `tt:` → `tds:`, Media2 `tt:` → `tr2:`,
///   recording `trc:` → **`tt:`**, events `tev:`/`wstop:` → **`wsnt:`**.
///   `CurrentTime` and `TerminationTime` are `wsnt:` on
///   `CreatePullPointSubscriptionResponse` and `tev:` on
///   `PullMessagesResponse` — same two names, same WSDL, two namespaces.
///
///   **Zero is the weakest pin here, not the strongest.** A careless edit can
///   leave it green by making a *different* mistake: a name undeclared anywhere
///   reports `UNKNOWN-NAME`, and a name undeclared *by its parent* reports
///   `UNKNOWN-CHILD`. Only a name that the parent declares in some other
///   namespace lands in this bucket.
/// - §5.2 + §5.3, the imaging slice — `MISSING-REQUIRED` 23 → 21, `UNKNOWN-NAME`
///   11 → 8, `UNKNOWN-CHILD` 6 → 4, `ORDER` 6 → 5. Eight rows, and **seven of
///   them were one defect**: `GetMoveOptions` rendered the focus ranges as
///   `PositionSpace` / `SpeedSpace`, borrowing PTZ's *space* vocabulary for a
///   type that has none, where the schema declares a plain `Position` and
///   `Speed`. One wrong name therefore reported in three kinds at once — the
///   name is undeclared (`UNKNOWN-NAME`), the parent does not accept it
///   (`UNKNOWN-CHILD`), and the real required child is then absent
///   (`MISSING-REQUIRED`). The eighth row is `GetOptions`, which emitted
///   `tt:ImagingOptions20`'s ten children in a plausible but invented order.
///
///   Putting the four `…Space` names back moves exactly those three kinds and
///   leaves `ORDER` at 5, so the two halves of this bucket are independently
///   pinned. **A one-name defect that moves three counters is the reason a
///   per-kind pin is not merely more precise than a total — a total would have
///   let a compensating pair of edits through.**
/// - §5.4, the two `GetProfiles` responses — `MISSING-REQUIRED` 21 → 16,
///   `ORDER` 5 → 3, `UNKNOWN-NAME` 8 → **9**.
///
///   The five required-member rows were **one decision**: Media2 rendered each
///   configuration as `<tr2:VideoSource token="…"/>`, and `tr2:ConfigurationSet`
///   types every member as the *whole* configuration — `VideoSource` is
///   `tt:VideoSourceConfiguration`, the same type `tt:Profile` inlines. So one
///   renderer omitted the required members of five different types at once.
///   The two order rows are unrelated to it and to each other: `tt:Profile` and
///   `tr2:ConfigurationSet` are different types in different schemas that happen
///   to agree on interleaving audio source between the two video members, and
///   each was derived on its own. Perturbed one at a time: token references back
///   moves `MISSING-REQUIRED` 16 → 21 and leaves `ORDER` at 3; either order back
///   moves `ORDER` 3 → 4 and nothing else.
///
///   **`UNKNOWN-NAME` went up, and that was the honest number.** Inlining the
///   video encoder reuses `render_video_encoder`, the same helper
///   `GetVideoEncoderConfigurations` uses, so the `tt:Profile` element it emitted
///   appeared at a second path — one more distinct row for a defect already
///   counted once. Taking the second copy instead was rejected: a duplicated
///   renderer that can drift from the list getter is the failure mode
///   `CLAUDE.md` step 5b exists for, and is worse than a counted defect. Both
///   rows closed together in §5.5, as that entry predicted they would.
/// - §5.5, `GovLength` / `Profile` on the Media2 encoder — `UNKNOWN-NAME`
///   9 → **7**, no other kind moved. `tt:VideoEncoder2Configuration` declares
///   both as `xs:attribute`; `VideoEncoderConfiguration2` parsed and emitted
///   them as child elements and the mock rendered them that way to match, so
///   this was a **client** defect, the second one this sweep has found.
///
///   **The two rows that closed were both `Profile`, and the count is weaker
///   evidence than it looks.** Only `Profile` was ever visible here:
///
///   - `GovLength` moved **nothing**, in either direction. The name is a real
///     `tt:` element on `H264Configuration` and `Mpeg4Configuration`, so
///     `UNKNOWN-NAME` never fired; and `tt:VideoEncoder2Configuration` carries
///     an `xs:any`, which sets `Ty::wild` and suppresses `UNKNOWN-CHILD` for
///     the whole type. A wildcarded type is a blind spot for *every* misplaced
///     child whose name exists somewhere in the namespace.
///   - Nothing here read attributes at all *when this was written*, so a row
///     disappearing proved the element was gone and **not** that the attribute
///     replacing it was spelled right or carried at all.
///     `tests/mock_workflow.rs`'s
///     `media2_encoder_gov_length_and_profile_are_attributes` is what asserts
///     that, by driving the client against the mock and reading the values.
///     §5.11 closed the gap in this file too: `GovLength` as an element is now
///     two `ATTR-AS-ELEMENT` rows.
/// - §5.6, the whole `GetCapabilities` tree — `MISSING-REQUIRED` 16 → **11**,
///   `UNKNOWN-NAME` 7 → **6**, `ORDER` and `UNKNOWN-CHILD` unmoved. Six rows,
///   two independent halves, perturbed separately.
///
///   The five required-member rows were five *different* types each rendered
///   down to the members oxvif's parser happens to read — `SecurityCapabilities`
///   missing four, `SystemCapabilities` one, `EventCapabilities` one,
///   `RecordingCapabilities` five, `SearchCapabilities` one. Putting all five
///   back moves `MISSING-REQUIRED` 11 → 16 and nothing else. **Adding required
///   members opened no new row**, which is not automatic: every added element is
///   a fresh chance at a wrong namespace or position, and `SupportedVersions`
///   carries two required children of its own.
///
///   The sixth row was `Device/Security/UsernameToken`, and it is the one place
///   here where the count is the *weaker* evidence. Removing it moves
///   `UNKNOWN-NAME` 6 → 7 and proves only that the element is gone. What it
///   cannot show is that dropping it was right rather than a rename:
///   `UsernameToken` is declared **only** as an `xs:attribute` on
///   `tds:SecurityCapabilities`, never as an element anywhere in any of the
///   fifteen files, and it is not reachable through `SecurityCapabilitiesExtension`
///   or `…Extension2` either. So there was no element to rename it to, and the
///   fact belongs to the operation that already carries it. `src/health/`'s
///   cross-check had paired the two names across the two types and is what
///   asserts the consequence.
/// - §5.7, the Media2 metadata family — `MISSING-REQUIRED` 11 → **7**,
///   `ORDER` 3 → **1**, `UNKNOWN-CHILD` 4 → **3**, `UNKNOWN-NAME` 6 → **5**.
///   Eight rows, two renderers in `src/mock/services/media2.rs`, perturbed as
///   two independent halves.
///
///   `render_metadata` carried six of the eight: `Analytics` before `PTZStatus`
///   (one row per seeded configuration, one cause), and `Multicast` /
///   `SessionTimeout` absent. Putting it back moves `MISSING-REQUIRED` 7 → 11
///   and `ORDER` 1 → 3, nothing else. **`tt:MetadataConfiguration/Multicast` is
///   `[1]`**, and so are the `Address`, `Port`, `TTL` and `AutoStart` inside it;
///   the mock had emitted the block only for a configuration with an address, on
///   a comment claiming it was optional. Only `tt:IPAddress/IPv4Address` is, so
///   an unconfigured entry sends the block and omits the address — which is what
///   keeps `MetadataConfiguration::multicast_address` observable as `None`.
///
///   `resp_metadata_configuration_options` carried the other two, and they are
///   one element: `Extension/AnalyticsSupported`, undeclared **and** not
///   accepted by its parent. Putting it back moves `UNKNOWN-CHILD` 3 → 4 and
///   `UNKNOWN-NAME` 5 → 6; putting the empty `<tt:PTZStatusFilterOptions/>` back
///   moves `MISSING-REQUIRED` alone. As with `UsernameToken`, the count proves
///   only that the element is gone. What settles it is that `AnalyticsSupported`
///   is declared **nowhere** in the schema set, as element or attribute, and
///   `tt:MetadataConfigurationOptionsExtension` declares exactly
///   `CompressionType` and a further `Extension` — so there was nothing to
///   rename it to, and the fact it stated is `GetCapabilities`'
///   `tt:AnalyticsCapabilities/AnalyticsModuleSupport`, a different operation.
///   `metadata_configs_differ_on_every_field` in `tests/mock_workflow.rs` is
///   what asserts the two required booleans that replaced it, per token.
/// - §5.8, the two Media2 *options* types — `UNKNOWN-NAME` 5 → **4**,
///   `UNKNOWN-CHILD` 3 → **2**, `MISSING-REQUIRED` and `ORDER` unmoved. Two rows
///   closed, and **six members were misclassified to close them**, which is the
///   widest gap between what this file measures and what the work was.
///
///   `tt:VideoEncoder2ConfigurationOptions` declares exactly four child elements
///   — `Encoding`, `QualityRange`, `ResolutionsAvailable`, `BitrateRange` — and
///   everything else as `xs:attribute`. `VideoEncoderOptions2` read
///   `GovLengthRange`, `FrameRatesSupported` and `ProfilesSupported` as
///   elements, so all three were empty or `None` from every conformant device;
///   it also carried a `frame_rate_range` field for an element the type does not
///   declare at any level. `tt:VideoSourceConfigurationOptions` declares
///   `MaximumNumberOfProfiles` as an `xs:attribute`, and `max_limit` read an
///   element. Both were client defects — the seventh and eighth of the sweep.
///
///   **Only one of the six was ever visible here, and the count is the weakest
///   evidence in this list.** Nothing in this file read attributes when this was
///   written (§5.11 changed that), so a closed row proved the element was gone
///   and said nothing about whether the attribute replacing it was spelled right
///   or read at all. On top of that:
///
///   - `GovLengthRange` and `FrameRateRange` moved **nothing**. Both are real
///     `tt:` elements on `H264Options` / `Mpeg4Options` — the *Media1* options
///     types, which genuinely declare their ranges as elements and were
///     correct — so `UNKNOWN-NAME` could not fire; and
///     `tt:VideoEncoder2ConfigurationOptions` carries an `xs:any`, which sets
///     `Ty::wild` and suppresses `UNKNOWN-CHILD` for the whole type. This is
///     §5.5's blind spot again, on the sibling type.
///   - `FrameRatesSupported` moved nothing either, for a third reason: the mock
///     had never emitted it under any spelling.
///   - `ProfilesSupported` was the one visible name, undeclared as an element
///     anywhere (Media1 says `H264ProfilesSupported`).
///   - `MaximumNumberOfProfiles` reported as `UNKNOWN-CHILD` and never as
///     `UNKNOWN-NAME`, because it *is* an element on the unrelated
///     `tt:ProfileCapabilities`, and `tt:VideoSourceConfigurationOptions` has no
///     `xs:any` to suppress the child rule.
///
///   Two of the attributes are `xs:list`-typed, so the fix changed the parse's
///   *cardinality*: `tt:StringAttrList` and `tt:FloatList` are each
///   `<xs:list itemType="…"/>`, one attribute for the whole collection.
///   `media2_encoder_options_lists_are_attributes` and
///   `video_source_options_max_profiles_is_an_attribute` in
///   `tests/mock_workflow.rs` are what assert the six members, by reading the
///   values back through the client; reverting either side reddens both.
/// - §5.9, the last fourteen rows — `MISSING-REQUIRED` 7 → **0**, `UNKNOWN-NAME`
///   4 → **0**, `UNKNOWN-CHILD` 2 → **0**, `ORDER` 1 → **0**. Four independent
///   groups, perturbed one at a time; no group opened a row for another.
///
///   | group | delta when put back |
///   |---|---|
///   | device `ScopeDef` + `SystemLog` | `MISSING-REQUIRED` +1, `UNKNOWN-NAME` +3, `UNKNOWN-CHILD` +2 |
///   | recording / search required members | `MISSING-REQUIRED` +4 |
///   | PTZ `Spaces` + the two event dialects | `MISSING-REQUIRED` +2 |
///   | OSD order + Media2 encoder instances | `ORDER` +1, `UNKNOWN-NAME` +1 |
///
///   **Every kind is now 0, and the caveat on `WRONG-NS` above applies to all
///   five.** A zero is the weakest pin in this file, not the strongest: it can
///   stay green while a *different* mistake is made, and it moves only for
///   defects the checker can see at all. Two of this group were **client**
///   defects — the ninth and tenth of the sweep — and each cost exactly one
///   visible row while breaking a field for every conformant device:
///
///   - `SystemUris::from_xml` walked `SystemLogUris/SystemLogUri/Uri`.
///     `tt:SystemLogUriList` declares **`SystemLog`**; `SystemLogUri` is the
///     *type*. So `system_log_uri` was `None` from every real device, and the
///     unit fixture had been written to agree with the parser.
///   - `VideoEncoderInstances::from_xml` iterated `children_named("Encoding")`.
///     `tr2:EncoderInstanceInfo` declares **`Codec`**, and `Encoding` is a child
///     *of* `Codec` — the two levels share a name, and `XmlNode` strips
///     namespaces, so `encodings` came back empty while `total` still parsed.
///     Three further errors in that one subtree moved **nothing**: the wrapper
///     and both leaves were in `tt:` rather than `tr2:`, and `Total` came first.
///     `tt:Encoding` is a real name in `tt:`, so no `UNKNOWN-NAME`;
///     `tr2:EncoderInstanceInfo` carries an `xs:any`, so no `UNKNOWN-CHILD`;
///     and one recognised child cannot violate a sequence, so no `ORDER`.
///
///   Two more this file could not have judged either way. `PTZConfigurationOptions`
///   needed `Spaces`, and `<tt:Spaces/>` would have cleared the row while
///   asserting the head supports no coordinate space — the empty-element blind
///   spot named above, and a real 0.15.0 defect on the sibling element. It is
///   filled from the node the configuration drives, so `PTZConfig_2` reports
///   zoom slots only. And `GetRecordingsResponseItem/Tracks` is `[1]` over a
///   list that is `[0..*]`, so a recording holding nothing sends the wrapper
///   *empty* — the count cannot tell that apart from the wrapper being dropped
///   for a recording that does have tracks.
/// - §5.10, `SecurityCapabilities` — **every kind unmoved, all five still 0.**
///   The eleventh and last client-facing bug of the sweep, and the clearest
///   demonstration of this file's one-sidedness: it reads the mock's output
///   against the schema and never the client's parsing of it, so it had nothing
///   to say either way.
///
///   `§5.6` had already fixed the mock's `<tt:Security>` — the eight required
///   elements present, `<tt:UsernameToken>` gone. The client was left reading
///   that undeclared element (`false` from every conformant camera), modelling
///   only four of the eight, and modelling **none** of the four that
///   `tt:SecurityCapabilitiesExtension` (`TLS1.0`) and `…Extension2` (`Dot1X`,
///   `SupportedEAPMethod` `[0..*]`, `RemoteUserHandling`) add. A conformant mock
///   and a parser reading four of twelve members is exactly the state this file
///   reports as clean.
///
///   The mock now sends both extension levels. Both are `minOccurs="0"`, so
///   omitting them was never a row here and adding them opened none —
///   `roots anchored` moved 697 → 699 and every kind stayed 0. What asserts the
///   fix is `device_security_capabilities_include_both_extension_levels` in
///   `tests/mock_workflow.rs`, plus the health cross-check, whose comparison set
///   grew from 17 facts to 24 because seven of the newly modelled members are
///   also `xs:attribute`s of `tds:SecurityCapabilities`.
/// - §5.11, reading `xs:attribute` — four new kinds, **all four at 0 on the
///   first run**, and the five element kinds unmoved. A first run that passes
///   has proved nothing, so each was perturbed on its own:
///
///   | kind | perturbation | rows |
///   |---|---|---|
///   | `ATTR-AS-ELEMENT` | `GovLength` back to a child element | 2 |
///   | `MISSING-ATTR` | required `token=` renamed on the encoder | 2 |
///   | `UNKNOWN-ATTR` | `Bogus="1"` on a `tt:FloatRange` | 1 |
///   | `ELEMENT-AS-ATTR` | `Name` moved to an attribute | 2 |
///
///   **The zero is worth less than the four perturbations are.** It says the
///   172 anchored nodes on the 49 attribute-declaring types the corpus reaches
///   carry every one of their 27 required attributes and nothing undeclared —
///   not that the mock is attribute-conformant, and certainly not that the
///   *client* reads the attributes ONVIF declares. Four of the sweep's eleven
///   client bugs were element/attribute confusions and this file could see none
///   of them; it can now see the half that shows up in the mock's output, which
///   is the half that made three of those four visible in the first place.
///
///   Two things the perturbations settled that the counts could not:
///
///   - **`ATTR-AS-ELEMENT` and `ELEMENT-AS-ATTR` fire through an `xs:any` /
///     `xs:anyAttribute`.** Both perturbations above landed on
///     `tt:VideoEncoder2Configuration`, which carries both wildcards. They ask
///     whether a name the type *declares* is on the right side of the
///     element/attribute line, and no wildcard licenses that.
///   - **`UNKNOWN-ATTR` does not.** Renaming `token=` to `NotAToken=` opened a
///     `MISSING-ATTR` row and **no** `UNKNOWN-ATTR` row, because that type's
///     `xs:anyAttribute` is `##any`. `UNKNOWN-ATTR` is live on the 386 anchored
///     nodes whose type has neither attributes nor a wildcard, and blind on the
///     rest — the attribute-side mirror of `Ty::wild`, with the same shape.
/// - §5.12, `SIMPLE-TYPE-KIDS` — a tenth kind, pinned at **1**, which is the
///   defect it was written to expose. It lands before the fix on purpose.
///
///   The walk stops at any child whose declared type is not in the index, and
///   `children skipped` had been quoted as a growing blind spot — 986 → 1152
///   across the sweep. **Measured, that reading was wrong**: 1149 of the 1152
///   are leaves (349 `xs:int`, 184 `xs:float`, 154 `xs:anyURI`, …) with nothing
///   inside to judge, so the number growing only means the mock emits more
///   values. Exactly **three** skipped subtrees have element children.
///
///   Two of the three are `TopicSet` and `Message`, declared with no type at
///   all, and stay silent. The third was a real defect and a **client** one —
///   the twelfth of the sweep. `tt:OSDConfigurationOptions` declares
///   `PositionOption` as `type="xs:string" maxOccurs="unbounded"`, a repeated
///   plain string; the mock emitted one wrapper holding `<tt:Type>` children,
///   `OsdOptions::from_xml` read that wrapper, and the doc comment on
///   `apply_vendor_extensions` called the *conformant* flat shape a Genetec
///   deviation from the spec. So `position_types` was empty from every
///   conformant device on the strict client path, and the mock, the parser and
///   the comment all agreed with each other.
///
///   `Index::is_simple` answers only where the answer is certain — a built-in
///   `xs:*` type, or a named `xs:simpleType` in the index. A type merely
///   *absent* from the index is unknown, not simple, and reports nothing;
///   otherwise every element from a namespace the schema set does not cover
///   would open a row.
const PINS: &[(&str, usize)] = &[
    ("WRONG-NS", 0),
    ("MISSING-REQUIRED", 0),
    ("UNKNOWN-NAME", 0),
    ("UNKNOWN-CHILD", 0),
    ("ORDER", 0),
    ("MISSING-ATTR", 0),
    ("UNKNOWN-ATTR", 0),
    ("ATTR-AS-ELEMENT", 0),
    ("ELEMENT-AS-ATTR", 0),
    ("SIMPLE-TYPE-KIDS", 0),
];

/// Floors on what the run actually covered.
///
/// Without these the whole check passes vacuously: an index that loaded nothing
/// declares nothing missing, and a corpus of faults has no elements to judge.
/// Measured 1314 / 608 / 105 at `8091892`; the floors sit below that so an
/// ONVIF release with a few more types does not fail the build, but a schema
/// directory half-copied does.
const TYPE_FLOOR: usize = 1_200;
const ANCHORED_FLOOR: usize = 550;
/// Responses carrying a payload rather than a SOAP fault.
const PAYLOAD_FLOOR: usize = 100;
/// Emitted attributes compared against a declaration. Measured 334 across 172
/// anchored nodes on 49 attribute-declaring types, 27 of which carry a required
/// attribute.
///
/// The four attribute kinds are the only checks here whose *input* can vanish
/// without any of them going red — a renderer rewrite that stopped emitting
/// attributes would leave them all at zero and read as clean.
const ATTR_FLOOR: usize = 250;

// ── A minimal namespace-aware XML tree ───────────────────────────────────────
//
// `oxvif::soap::XmlNode` cannot be used here: it strips namespaces, which is
// precisely the property under test. quick-xml resolves element names against
// in-scope declarations, but not QName *values* like `type="tt:IntRange"`, so
// each node retains its own in-scope prefix map for QName-valued attributes.

type Qn = (String, String);

/// An attribute with its prefix already resolved. Namespace declarations are
/// dropped here: `xmlns:tt="…"` is not an attribute of the element it sits on.
#[derive(Debug)]
struct Attrib {
    ns: String,
    local: String,
    value: String,
}

#[derive(Debug)]
struct Node {
    ns: String,
    local: String,
    attrs: Vec<Attrib>,
    kids: Vec<Node>,
    prefixes: Px,
}

impl Node {
    /// Every attribute this file reads off a *schema* node (`name`, `type`,
    /// `ref`, `minOccurs`, `use`, `form`, `targetNamespace`, …) is unprefixed,
    /// so looking only in the empty namespace is the whole contract.
    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs
            .iter()
            .find(|a| a.ns.is_empty() && a.local == name)
            .map(|a| a.value.as_str())
    }

    fn xs_kids<'a>(&'a self, local: &'a str) -> impl Iterator<Item = &'a Node> {
        self.kids
            .iter()
            .filter(move |k| k.ns == XS && k.local == local)
    }
}

/// Independent structural-checker tree, not the mock or client request parser.
/// Namespace declarations apply to their own element and descendants only.
fn parse(xml: &str) -> Result<Node, String> {
    let mut reader = quick_xml::Reader::from_str(xml);
    let prefixes = HashMap::from([(
        "xml".to_string(),
        "http://www.w3.org/XML/1998/namespace".to_string(),
    )]);
    let mut stack: Vec<Node> = Vec::new();
    let mut root: Option<Node> = None;

    fn place(stack: &mut [Node], root: &mut Option<Node>, n: Node) -> Result<(), String> {
        match stack.last_mut() {
            Some(p) => p.kids.push(n),
            None if root.is_none() => *root = Some(n),
            None => return Err("multiple root elements".into()),
        }
        Ok(())
    }

    fn start(e: &quick_xml::events::BytesStart, inherited: &Px) -> Result<Node, String> {
        let mut px = inherited.clone();
        let mut attrs = Vec::new();
        for a in e.attributes() {
            let a = a.map_err(|error| error.to_string())?;
            let k = a.key.as_ref().to_owned();
            let v = a
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .map(|v| v.into_owned())
                .map_err(|error| error.to_string())?;
            if let Some(p) = if k == "xmlns" {
                Some("")
            } else {
                k.strip_prefix("xmlns:")
            } {
                const XML: &str = "http://www.w3.org/XML/1998/namespace";
                if p == "xmlns"
                    || (p == "xml") != (v == XML)
                    || v == "http://www.w3.org/2000/xmlns/"
                    || (!p.is_empty() && v.is_empty())
                {
                    return Err("invalid namespace declaration".into());
                }
                px.insert(p.to_string(), v);
            } else {
                attrs.push((k, v));
            }
        }
        let (ns, local) = qname(e.name().as_ref(), &px).ok_or("unbound element prefix")?;
        let mut expanded = HashSet::new();
        let attrs = attrs
            .into_iter()
            .map(|(key, value)| {
                let (ns, local) = if key.contains(':') {
                    qname(&key, &px).ok_or("unbound attribute prefix")?
                } else {
                    (String::new(), key)
                };
                if !expanded.insert((ns.clone(), local.clone())) {
                    return Err("duplicate expanded attribute".to_string());
                }
                Ok(Attrib { ns, local, value })
            })
            .collect::<Result<_, String>>()?;
        Ok(Node {
            ns,
            local,
            attrs,
            kids: Vec::new(),
            prefixes: px,
        })
    }

    loop {
        match reader.read_event().map_err(|e| e.to_string())? {
            quick_xml::events::Event::Start(e) => {
                let n = start(&e, stack.last().map_or(&prefixes, |n| &n.prefixes))?;
                stack.push(n);
            }
            quick_xml::events::Event::Empty(e) => {
                let n = start(&e, stack.last().map_or(&prefixes, |n| &n.prefixes))?;
                place(&mut stack, &mut root, n)?;
            }
            quick_xml::events::Event::End(_) => {
                let n = stack.pop().ok_or("unbalanced end tag")?;
                place(&mut stack, &mut root, n)?;
            }
            quick_xml::events::Event::DocType(_) => return Err("DTD is not allowed".into()),
            quick_xml::events::Event::Text(text)
                if stack.is_empty()
                    && !text
                        .as_ref()
                        .trim_matches([' ', '\t', '\r', '\n'])
                        .is_empty() =>
            {
                return Err("text outside root element".into());
            }
            quick_xml::events::Event::Eof => break,
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err("unclosed element".into());
    }
    root.ok_or("no root element".into())
}

fn qname(raw: &str, px: &Px) -> Option<Qn> {
    let raw = raw.trim_matches([' ', '\t', '\r', '\n']);
    if raw.is_empty() {
        return None;
    }
    Some(match raw.split_once(':') {
        Some((p, l)) if !p.is_empty() && !l.is_empty() && !l.contains(':') => {
            (px.get(p)?.clone(), l.to_string())
        }
        Some(_) => return None,
        None => (px.get("").cloned().unwrap_or_default(), raw.to_string()),
    })
}

fn soap_payload(root: &Node) -> Result<&Node, &'static str> {
    if root.ns != SOAP_ENV || root.local != "Envelope" {
        return Err("expected SOAP 1.2 Envelope");
    }
    let mut bodies = root
        .kids
        .iter()
        .filter(|n| n.ns == SOAP_ENV && n.local == "Body");
    let body = bodies.next().ok_or("missing SOAP Body")?;
    if bodies.next().is_some() {
        return Err("multiple SOAP Bodies");
    }
    if body.kids.len() != 1 {
        return Err("expected one SOAP payload");
    }
    Ok(&body.kids[0])
}

#[test]
fn checker_payload_selection_rejects_wrong_envelopes_and_ambiguous_bodies() {
    let doc = |inner: &str| format!(r#"<s:Envelope xmlns:s="{SOAP_ENV}">{inner}</s:Envelope>"#);
    let valid = parse(&doc("<s:Body><sample xmlns='urn:sample'/></s:Body>")).unwrap();
    let payload = soap_payload(&valid).unwrap();
    assert_eq!((&*payload.ns, &*payload.local), ("urn:sample", "sample"));
    for (xml, expected) in [
        ("<Envelope/>".into(), "expected SOAP 1.2 Envelope"),
        (doc("<Body/>"), "missing SOAP Body"),
        (doc("<s:Body/><s:Body/>"), "multiple SOAP Bodies"),
        (doc("<s:Body/>"), "expected one SOAP payload"),
        (
            doc("<s:Body><a/><b/></s:Body>"),
            "expected one SOAP payload",
        ),
    ] {
        assert_eq!(soap_payload(&parse(&xml).unwrap()).unwrap_err(), expected);
    }
}

#[test]
fn checker_restores_namespace_scope_after_children_and_empty_elements() {
    let root = parse(
        r#"<r xmlns="urn:outer" xmlns:p="urn:parent">
          <p:a xmlns:p="urn:child"><p:b/></p:a>
          <p:c xmlns:p="urn:empty"/><p:d/>
          <plain xmlns=""><leaf/></plain><tail/>
        </r>"#,
    )
    .unwrap();
    assert_eq!(root.ns, "urn:outer");
    assert_eq!(
        root.kids.iter().map(|n| n.ns.as_str()).collect::<Vec<_>>(),
        ["urn:child", "urn:empty", "urn:parent", "", "urn:outer"]
    );
    assert_eq!(root.kids[0].kids[0].ns, "urn:child");
    assert_eq!(root.kids[3].kids[0].ns, "");
}

#[test]
fn checker_attributes_are_scoped_normalized_and_not_default_qualified() {
    let root = parse(
        "<r xmlns='urn:r' xmlns:p='urn:a'><n xmlns:p='urn:b' p:key='A&amp;B' key=' A\tB&#x9;C ' xml:lang='en'/><n p:key='second'/></r>"
    ).unwrap();
    let attrs = &root.kids[0].attrs;
    assert_eq!(attrs.len(), 3);
    assert_eq!(
        (&attrs[0].ns, &attrs[0].local, &attrs[0].value),
        (&"urn:b".into(), &"key".into(), &"A&B".into())
    );
    assert_eq!(root.kids[0].attr("key"), Some(" A B\tC "));
    assert_eq!(attrs[2].ns, "http://www.w3.org/XML/1998/namespace");
    assert_eq!(root.kids[1].attrs[0].ns, "urn:a");
}

#[test]
fn checker_qname_values_use_owner_scope_not_the_final_file_map() {
    let root = parse(r#"<r xmlns:p="urn:a"><n type="p:T"/><n xmlns:p="urn:b" type="p:T"/><n xmlns="urn:default" type="T"/><n type="T"/></r>"#).unwrap();
    let types = root
        .kids
        .iter()
        .map(|n| qname(n.attr("type").unwrap(), &n.prefixes).unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        types,
        [
            ("urn:a".into(), "T".into()),
            ("urn:b".into(), "T".into()),
            ("urn:default".into(), "T".into()),
            ("".into(), "T".into())
        ]
    );
    assert_eq!(qname("missing:T", &root.prefixes), None);
    assert_eq!(qname("p:T:extra", &root.prefixes), None);
    assert_eq!(
        qname(" p:T\n", &root.prefixes),
        Some(("urn:a".into(), "T".into()))
    );
}

#[test]
fn checker_schema_index_keeps_local_type_base_and_ref_bindings() {
    // Project-authored generic schema, not copied or generated from ONVIF.
    let root = parse(r#"<xs:schema xmlns:xs="http://www.w3.org/2001/XMLSchema" xmlns:p="urn:outer" targetNamespace="urn:test">
      <xs:element name="Root" xmlns:p="urn:root" type="p:R"/>
      <xs:element name="Bare" type="NoDefault"/>
      <xs:complexType name="Config"><xs:complexContent>
        <xs:extension xmlns:p="urn:base" base="p:Base"><xs:sequence>
          <xs:element name="Item" xmlns:p="urn:item" type="p:ItemType"/>
          <xs:element xmlns:p="urn:ref" ref="p:Other"/>
        </xs:sequence><xs:attribute xmlns:p="urn:attr" ref="p:key" use="required"/>
        </xs:extension>
      </xs:complexContent></xs:complexType>
    </xs:schema>"#).unwrap();
    let mut ix = Index::default();
    ix.load_schema_node(&root);
    assert_eq!(
        ix.globals[&("urn:test".into(), "Root".into())],
        Some(("urn:root".into(), "R".into()))
    );
    assert_eq!(
        ix.globals[&("urn:test".into(), "Bare".into())],
        Some(("".into(), "NoDefault".into()))
    );
    let ty = &ix.types[&("urn:test".into(), "Config".into())];
    assert_eq!(ty.base, Some(("urn:base".into(), "Base".into())));
    assert_eq!(ty.kids[0].ty, Some(("urn:item".into(), "ItemType".into())));
    assert_eq!(ty.kids[1].ns, "urn:ref");
    assert_eq!(ty.attrs[0].ns, "urn:attr");
    assert!(ty.attrs[0].required);
}

#[test]
fn checker_rejects_unbound_or_duplicate_expanded_attributes() {
    for (xml, expected) in [
        ("<p:r/>", "unbound element prefix"),
        ("<r p:key='v'/>", "unbound attribute prefix"),
        (
            "<r xmlns:a='urn:s' xmlns:b='urn:s' a:key='1' b:key='2'/>",
            "duplicate expanded attribute",
        ),
        (
            "<r xmlns:a='urn:&#x73;' xmlns:b='urn:s' a:key='1' b:key='2'/>",
            "duplicate expanded attribute",
        ),
        (
            "<r xmlns:xml='urn:wrong'/>",
            "invalid namespace declaration",
        ),
    ] {
        assert_eq!(parse(xml).unwrap_err(), expected, "{xml}");
    }
}

#[test]
fn checker_does_not_silently_replace_roots_or_accept_incomplete_documents() {
    for (xml, expected) in [
        ("<a/><b/>", "multiple root elements"),
        ("<a>", "unclosed element"),
        (" ", "no root element"),
        ("<a/>unexpected", "text outside root element"),
        ("<!DOCTYPE r><r/>", "DTD is not allowed"),
    ] {
        assert_eq!(parse(xml).unwrap_err(), expected, "{xml}");
    }
}

// ── The index ────────────────────────────────────────────────────────────────

#[derive(Clone)]
struct Child {
    ns: String,
    name: String,
    ty: Option<Qn>,
    min: u32,
    /// The `xs:choice` this child belongs to, if any. Members of one choice
    /// share a position in the parent's sequence and are satisfied by *one* of
    /// them being present — walking a choice as a sequence made the checker
    /// demand every alternative at once, which was a false positive on the one
    /// response that uses one.
    group: Option<u32>,
}

/// An `xs:attribute` on a type.
///
/// `ns` is almost always empty: `attributeFormDefault` is `unqualified` (or
/// absent, which means the same) on every schema in the set, and only three
/// declarations in it use `ref=`. An unprefixed attribute is in *no* namespace
/// — unlike an element, it never picks up the default `xmlns`.
#[derive(Clone)]
struct Attr {
    ns: String,
    name: String,
    required: bool,
}

#[derive(Default)]
struct Ty {
    base: Option<Qn>,
    kids: Vec<Child>,
    /// The type, or a base of it, has an `xs:any`. A wildcarded type legally
    /// accepts unknown children, so "unknown child" cannot be reported for it.
    wild: bool,
    /// choice id -> its `minOccurs`.
    groups: BTreeMap<u32, u32>,
    attrs: Vec<Attr>,
    /// The attribute-side mirror of [`Ty::wild`]: an `xs:anyAttribute`. 336 of
    /// the set's 1314 types carry one and all but ten are `##any`, so
    /// `UNKNOWN-ATTR` is suppressed on a quarter of the index — but *not* on
    /// `ATTR-AS-ELEMENT`, which asks a question no wildcard can answer.
    wild_attr: bool,
}

#[derive(Default)]
struct Index {
    types: HashMap<Qn, Ty>,
    globals: HashMap<Qn, Option<Qn>>,
    declared: HashSet<Qn>,
    /// Named `xs:simpleType`s. An element declared with one of these — or with
    /// a built-in `xs:*` type — holds text and **cannot** have element
    /// children, which is the whole of the `SIMPLE-TYPE-KIDS` rule.
    simple: HashSet<Qn>,
    known_ns: HashSet<String>,
    next_group: u32,
}

fn min_occurs(n: &Node) -> u32 {
    match n.attr("minOccurs") {
        None => 1,
        Some(v) => v.parse().unwrap_or(0),
    }
}

/// A readable name for an inline `complexType`.
///
/// The event-service responses are almost entirely inline types, so this is
/// exactly where an opaque serial number made a message useless.
fn anon_name(owner: &str, local: &str) -> String {
    if owner.is_empty() {
        format!("<{local}>")
    } else {
        format!("<{owner}/{local}>")
    }
}

type Px = HashMap<String, String>;

/// One `xs:schema`'s resolution context: target namespace and the
/// two `*FormDefault`s that decide whether a locally-declared name is qualified.
///
/// Bundled rather than threaded because the element and attribute walks need
/// different halves of it and both are already recursive.
struct Sch<'a> {
    tns: &'a str,
    efd: &'a str,
    afd: &'a str,
}

impl Sch<'_> {
    /// The namespace a *locally declared* element takes.
    fn el_ns(&self, form: Option<&str>) -> String {
        if form.unwrap_or(self.efd) == "qualified" {
            self.tns.to_string()
        } else {
            String::new()
        }
    }

    /// The same for an attribute. Separate default, and the set says
    /// `unqualified` everywhere — but reading it is what keeps that a
    /// measurement rather than a constant this file is not allowed to hold.
    fn attr_ns(&self, form: Option<&str>) -> String {
        if form.unwrap_or(self.afd) == "qualified" {
            self.tns.to_string()
        } else {
            String::new()
        }
    }
}

impl Index {
    fn load_schema_node(&mut self, node: &Node) {
        let tns = node.attr("targetNamespace").unwrap_or("").to_string();
        let efd = node
            .attr("elementFormDefault")
            .unwrap_or("unqualified")
            .to_string();
        let afd = node
            .attr("attributeFormDefault")
            .unwrap_or("unqualified")
            .to_string();
        let sch = Sch {
            tns: &tns,
            efd: &efd,
            afd: &afd,
        };
        self.known_ns.insert(tns.clone());

        // Global elements first: an `xs:element ref=` may point at one.
        for el in node.xs_kids("element") {
            let Some(nm) = el.attr("name") else { continue };
            let nm = nm.to_string();
            let mut ty = el.attr("type").and_then(|v| qname(v, &el.prefixes));
            if ty.is_none()
                && let Some(inline) = el.xs_kids("complexType").next()
            {
                let qn = (tns.clone(), anon_name("", &nm));
                let t = self.parse_type(inline, &sch, &nm);
                self.types.insert(qn.clone(), t);
                ty = Some(qn);
            }
            self.globals.insert((tns.clone(), nm.clone()), ty);
            self.declared.insert((tns.clone(), nm));
        }
        for ct in node.xs_kids("complexType") {
            if let Some(nm) = ct.attr("name") {
                let nm = nm.to_string();
                let t = self.parse_type(ct, &sch, &nm);
                self.types.insert((tns.clone(), nm), t);
            }
        }
        for st in node.xs_kids("simpleType") {
            if let Some(nm) = st.attr("name") {
                self.simple.insert((tns.clone(), nm.to_string()));
            }
        }
    }

    /// Can an element of this type hold element children?
    ///
    /// Only answered where the answer is certain. A type that is simply absent
    /// from the index — a namespace the set does not cover — is *unknown*, not
    /// simple, and must stay silent.
    fn is_simple(&self, ty: &Qn) -> bool {
        ty.0 == XS || self.simple.contains(ty)
    }

    fn parse_type(&mut self, node: &Node, sch: &Sch, owner: &str) -> Ty {
        let mut t = Ty::default();
        self.walk_type(node, sch, owner, None, &mut t);
        t
    }

    fn walk_type(&mut self, n: &Node, sch: &Sch, owner: &str, group: Option<u32>, t: &mut Ty) {
        for c in &n.kids {
            if c.ns != XS {
                continue;
            }
            match c.local.as_str() {
                // The anonymous type of an enclosing xs:element; `add_element`
                // handles it, and descending here would flatten it into the
                // parent.
                "complexType" | "annotation" => {}
                "extension" => {
                    t.base = c.attr("base").and_then(|v| qname(v, &c.prefixes));
                    self.walk_type(c, sch, owner, group, t);
                }
                "any" => t.wild = true,
                "anyAttribute" => t.wild_attr = true,
                // Terminal: an `xs:attribute` can hold only an inline
                // `xs:simpleType`, so descending would find nothing and the
                // `_` arm's recursion would be wasted.
                "attribute" => add_attribute(c, sch, t),
                "choice" => {
                    self.next_group += 1;
                    let g = self.next_group;
                    t.groups
                        .insert(g, u32::from(c.attr("minOccurs") != Some("0")));
                    self.walk_type(c, sch, owner, Some(g), t);
                }
                "element" => self.add_element(c, sch, owner, group, t),
                _ => self.walk_type(c, sch, owner, group, t),
            }
        }
    }

    fn add_element(&mut self, c: &Node, sch: &Sch, owner: &str, group: Option<u32>, t: &mut Ty) {
        let (px, tns) = (&c.prefixes, sch.tns);
        if let Some(r) = c.attr("ref") {
            let Some((ns, local)) = qname(r, px) else {
                return;
            };
            let ty = self
                .globals
                .get(&(ns.clone(), local.clone()))
                .cloned()
                .flatten();
            self.declared.insert((ns.clone(), local.clone()));
            t.kids.push(Child {
                ns,
                name: local,
                ty,
                min: min_occurs(c),
                group,
            });
            return;
        }
        let local = c.attr("name").unwrap_or("").to_string();
        let ns = sch.el_ns(c.attr("form"));
        let mut ty = c.attr("type").and_then(|v| qname(v, px));
        if ty.is_none()
            && let Some(inline) = c.xs_kids("complexType").next()
        {
            let qn = (tns.to_string(), anon_name(owner, &local));
            let sub_owner = format!("{owner}/{local}");
            let sub = self.parse_type(inline, sch, &sub_owner);
            self.types.insert(qn.clone(), sub);
            ty = Some(qn);
        }
        self.declared.insert((ns.clone(), local.clone()));
        t.kids.push(Child {
            ns,
            name: local,
            ty,
            min: min_occurs(c),
            group,
        });
    }

    fn load_file(&mut self, path: &Path) -> Result<(), String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let root = parse(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        if root.ns == XS && root.local == "schema" {
            self.load_schema_node(&root);
        } else {
            // wsdl:definitions — the response wrapper elements live in each
            // service WSDL's inline schema, not in onvif.xsd.
            for tnode in root
                .kids
                .iter()
                .filter(|k| k.ns == WSDL && k.local == "types")
            {
                for sch in tnode.xs_kids("schema") {
                    self.load_schema_node(sch);
                }
            }
        }
        Ok(())
    }

    /// Children, attributes, wildcards and choice groups for a type, following
    /// `xs:extension`.
    fn resolve(&self, ty: Option<&Qn>) -> Resolved {
        fn go(ix: &Index, ty: Option<&Qn>, seen: &mut HashSet<Qn>) -> Resolved {
            let Some(q) = ty else {
                return Resolved::default();
            };
            if seen.contains(q) {
                return Resolved::default();
            }
            let Some(t) = ix.types.get(q) else {
                return Resolved::default();
            };
            seen.insert(q.clone());
            let mut r = Resolved {
                wild: t.wild,
                wild_attr: t.wild_attr,
                groups: t.groups.clone(),
                ..Resolved::default()
            };
            if let Some(b) = &t.base {
                let base = go(ix, Some(b), seen);
                r.kids.extend(base.kids);
                r.attrs.extend(base.attrs);
                r.wild = r.wild || base.wild;
                r.wild_attr = r.wild_attr || base.wild_attr;
                r.groups.extend(base.groups);
            }
            r.kids.extend(t.kids.iter().cloned());
            r.attrs.extend(t.attrs.iter().cloned());
            r
        }
        go(self, ty, &mut HashSet::new())
    }
}

#[derive(Default)]
struct Resolved {
    kids: Vec<Child>,
    attrs: Vec<Attr>,
    wild: bool,
    wild_attr: bool,
    groups: BTreeMap<u32, u32>,
}

/// An `xs:attribute` inside a type: either a local declaration or a `ref=` at
/// a global one, whose QName carries the namespace on its own.
fn add_attribute(c: &Node, sch: &Sch, t: &mut Ty) {
    let required = c.attr("use") == Some("required");
    let (ns, name) = match c.attr("ref") {
        Some(r) => match qname(r, &c.prefixes) {
            Some(q) => q,
            None => return,
        },
        None => match c.attr("name") {
            Some(n) => (sch.attr_ns(c.attr("form")), n.to_string()),
            None => return,
        },
    };
    t.attrs.push(Attr { ns, name, required });
}

// ── Findings ─────────────────────────────────────────────────────────────────

struct Finding {
    doc: String,
    kind: &'static str,
    msg: String,
}

#[derive(Default)]
struct Run {
    findings: Vec<Finding>,
    anchored: usize,
    unanchored_children: usize,
    /// Emitted attributes actually compared against a declaration. Zero here
    /// with the attribute checks in place would mean the walk indexes nothing
    /// and all four attribute kinds pass vacuously — see [`ATTR_FLOOR`].
    attrs_checked: usize,
    /// Payload roots with no global element declaration, including SOAP Faults.
    unanchored_roots: Vec<(String, String, String)>,
    /// Elements a `WRONG-NS` or `ATTR-AS-ELEMENT` row already explains, so the
    /// name check does not bill the same defect twice.
    explained: HashSet<(String, String, String, String)>,
}

impl Run {
    fn add(&mut self, doc: &str, kind: &'static str, msg: String) {
        self.findings.push(Finding {
            doc: doc.to_string(),
            kind,
            msg,
        });
    }

    fn check_anchored(&mut self, ix: &Index, doc: &str, node: &Node, ty: &Qn, path: &str) {
        let Resolved {
            kids,
            attrs,
            wild,
            wild_attr,
            groups,
        } = ix.resolve(Some(ty));
        let by: HashMap<Qn, &Child> = kids
            .iter()
            .map(|k| ((k.ns.clone(), k.name.clone()), k))
            .collect();
        let mut by_local: HashMap<&str, &Child> = HashMap::new();
        for k in &kids {
            by_local.entry(k.name.as_str()).or_insert(k);
        }
        let order: Vec<Qn> = kids
            .iter()
            .map(|k| (k.ns.clone(), k.name.clone()))
            .collect();
        let by_attr: HashSet<Qn> = attrs
            .iter()
            .map(|a| (a.ns.clone(), a.name.clone()))
            .collect();
        // Attributes by local name. Paired with `by_local`, this is what lets
        // the two confusion checks ask whether a name the type does not accept
        // *here* is one it declares on the other side.
        let attr_locals: HashSet<&str> = attrs.iter().map(|a| a.name.as_str()).collect();

        // A choice's members share the position of the first of them, so an
        // alternative standing where a sibling was declared is not an ordering
        // violation.
        let mut first_of_group: HashMap<u32, usize> = HashMap::new();
        let mut pos: HashMap<Qn, usize> = HashMap::new();
        for (i, k) in kids.iter().enumerate() {
            if let Some(g) = k.group {
                first_of_group.entry(g).or_insert(i);
            }
            let p = k
                .group
                .and_then(|g| first_of_group.get(&g).copied())
                .unwrap_or(i);
            pos.entry((k.ns.clone(), k.name.clone())).or_insert(p);
        }

        let obs: Vec<Qn> = node
            .kids
            .iter()
            .map(|c| (c.ns.clone(), c.local.clone()))
            .collect();
        self.anchored += 1;

        // Wrong namespace — the parent declares this local name, elsewhere. One
        // row covers all three symptoms it used to produce.
        let mut satisfied: HashSet<Qn> = HashSet::new();
        let mut resolved: HashMap<Qn, Qn> = HashMap::new();
        let mut unknown: BTreeSet<String> = BTreeSet::new();
        for o in &obs {
            if by.contains_key(o) || !ix.known_ns.contains(&o.0) {
                continue;
            }
            match by_local.get(o.1.as_str()) {
                Some(want) => {
                    self.add(
                        doc,
                        "WRONG-NS",
                        format!(
                            "{path}/{} — emitted in {}, {} declares it in {}",
                            o.1, o.0, ty.1, want.ns
                        ),
                    );
                    satisfied.insert((want.ns.clone(), want.name.clone()));
                    resolved.insert(o.clone(), (want.ns.clone(), want.name.clone()));
                    self.explained.insert((
                        doc.to_string(),
                        path.to_string(),
                        o.0.clone(),
                        o.1.clone(),
                    ));
                }
                // Declared, but on the other side of the element/attribute
                // line. Reported whatever `wild` says: an `xs:any` licenses
                // *unknown* children, and this name is not unknown — the type
                // names it, as something an element position cannot hold.
                None if attr_locals.contains(o.1.as_str()) => {
                    self.add(
                        doc,
                        "ATTR-AS-ELEMENT",
                        format!("{path}/{} — {} declares it as an xs:attribute", o.1, ty.1),
                    );
                    self.explained.insert((
                        doc.to_string(),
                        path.to_string(),
                        o.0.clone(),
                        o.1.clone(),
                    ));
                }
                None => {
                    unknown.insert(o.1.clone());
                }
            }
        }
        if !unknown.is_empty() && !wild {
            let names: Vec<&String> = unknown.iter().collect();
            self.add(
                doc,
                "UNKNOWN-CHILD",
                format!("{path}: {names:?} not declared by {}", ty.1),
            );
        }

        let mut prev: i64 = -1;
        for o in &obs {
            let key = resolved.get(o).unwrap_or(o);
            let Some(&i) = pos.get(key) else { continue };
            if (i as i64) < prev {
                let emitted: Vec<&str> = obs
                    .iter()
                    .map(|x| resolved.get(x).unwrap_or(x))
                    .filter(|x| pos.contains_key(*x))
                    .map(|x| x.1.as_str())
                    .collect();
                let declared: Vec<&str> = order.iter().map(|x| x.1.as_str()).collect();
                self.add(
                    doc,
                    "ORDER",
                    format!(
                        "{path} ({}): emitted {emitted:?}, schema {declared:?}",
                        ty.1
                    ),
                );
                break;
            }
            prev = i as i64;
        }

        let present: HashSet<&Qn> = obs.iter().chain(satisfied.iter()).collect();
        let mut missing: BTreeSet<String> = BTreeSet::new();
        for k in &kids {
            if k.group.is_none() && k.min >= 1 && !present.contains(&(k.ns.clone(), k.name.clone()))
            {
                missing.insert(k.name.clone());
            }
        }
        for (g, gmin) in &groups {
            if *gmin < 1 {
                continue;
            }
            let members: Vec<&Child> = kids.iter().filter(|k| k.group == Some(*g)).collect();
            if !members.is_empty()
                && !members
                    .iter()
                    .any(|k| present.contains(&(k.ns.clone(), k.name.clone())))
            {
                let names: Vec<&str> = members.iter().map(|k| k.name.as_str()).collect();
                missing.insert(format!("one of {}", names.join("|")));
            }
        }
        if !missing.is_empty() {
            let names: Vec<&String> = missing.iter().collect();
            self.add(
                doc,
                "MISSING-REQUIRED",
                format!("{path} ({}): {names:?}", ty.1),
            );
        }

        // ── Attributes ───────────────────────────────────────────────────────
        // `xsi:` is instance machinery, legal on any element and declared by no
        // type. Namespace declarations are excluded from `Node::attrs`.
        let mut seen_attr: HashSet<Qn> = HashSet::new();
        for a in &node.attrs {
            if a.ns == XSI {
                continue;
            }
            let key = (a.ns.clone(), a.local.clone());
            seen_attr.insert(key.clone());
            self.attrs_checked += 1;
            if by_attr.contains(&key) {
                continue;
            }
            if by_local.contains_key(a.local.as_str()) {
                self.add(
                    doc,
                    "ELEMENT-AS-ATTR",
                    format!(
                        "{path}/@{} — {} declares it as an xs:element",
                        a.local, ty.1
                    ),
                );
            } else if !wild_attr {
                self.add(
                    doc,
                    "UNKNOWN-ATTR",
                    format!("{path}/@{} — not declared by {}", a.local, ty.1),
                );
            }
        }
        let missing_attr: BTreeSet<&str> = attrs
            .iter()
            .filter(|a| a.required && !seen_attr.contains(&(a.ns.clone(), a.name.clone())))
            .map(|a| a.name.as_str())
            .collect();
        if !missing_attr.is_empty() {
            let names: Vec<&str> = missing_attr.into_iter().collect();
            self.add(doc, "MISSING-ATTR", format!("{path} ({}): {names:?}", ty.1));
        }

        for c in &node.kids {
            let key = (c.ns.clone(), c.local.clone());
            let child = by
                .get(&key)
                .or_else(|| resolved.get(&key).and_then(|k| by.get(k)));
            let declared_ty = child.and_then(|k| k.ty.as_ref());
            match declared_ty.filter(|t| ix.types.contains_key(*t)) {
                Some(t) => {
                    let t = t.clone();
                    self.check_anchored(ix, doc, c, &t, &format!("{path}/{}", c.local));
                }
                None => {
                    self.unanchored_children += 1;
                    // A subtree the walk stops at is normally a leaf — 1149 of
                    // the 1152 skipped are `xs:int`, `xs:float`, `xs:anyURI`
                    // and friends, with nothing inside to judge. The exception
                    // is worth a row: an element the schema types as *text*
                    // that the mock filled with a tree. Nothing else here can
                    // see that, because the walk stops before judging it.
                    if let Some(t) = declared_ty.filter(|t| ix.is_simple(t))
                        && !c.kids.is_empty()
                    {
                        let inner: Vec<&str> =
                            c.kids.iter().map(|k| k.local.as_str()).take(4).collect();
                        self.add(
                            doc,
                            "SIMPLE-TYPE-KIDS",
                            format!(
                                "{path}/{} is {}, which holds text — emitted {inner:?}",
                                c.local, t.1
                            ),
                        );
                    }
                }
            }
        }
    }

    fn check_names(&mut self, ix: &Index, doc: &str, node: &Node, path: &str) {
        for c in &node.kids {
            let key = (c.ns.clone(), c.local.clone());
            if ix.known_ns.contains(&c.ns)
                && !ix.declared.contains(&key)
                && !self.explained.contains(&(
                    doc.to_string(),
                    path.to_string(),
                    c.ns.clone(),
                    c.local.clone(),
                ))
            {
                self.add(
                    doc,
                    "UNKNOWN-NAME",
                    format!("{path}/{} — not declared in {}", c.local, c.ns),
                );
            }
            self.check_names(ix, doc, c, &format!("{path}/{}", c.local));
        }
    }
}

// ── The corpus, generated in process ─────────────────────────────────────────
//
// Same extraction `mock_handles_every_action_the_client_can_send` uses: read
// the action URIs straight out of the client sources, so an operation added
// tomorrow is checked without anyone remembering this file.

const CLIENT_SOURCES: &[(&str, &str)] = &[
    ("device", include_str!("../src/client/device.rs")),
    ("events", include_str!("../src/client/events.rs")),
    ("imaging", include_str!("../src/client/imaging.rs")),
    ("media", include_str!("../src/client/media.rs")),
    ("media2", include_str!("../src/client/media2.rs")),
    ("ptz", include_str!("../src/client/ptz.rs")),
    ("recording", include_str!("../src/client/recording.rs")),
];

fn action_uris(src: &str) -> Vec<&str> {
    const STARTS: [&str; 2] = ["\"http://www.onvif.org/", "\"http://docs.oasis-open.org/"];
    let mut out = Vec::new();
    for start in STARTS {
        let mut rest = src;
        while let Some(i) = rest.find(start) {
            let after = &rest[i + 1..];
            let Some(end) = after.find('"') else { break };
            out.push(&after[..end]);
            rest = &after[end..];
        }
    }
    out
}

fn is_action(uri: &str) -> bool {
    let tail = uri.rsplit('/').next().unwrap_or("");
    tail.starts_with(|c: char| c.is_ascii_uppercase())
        && tail.chars().all(|c| c.is_ascii_alphanumeric())
}

/// Bodies for the operations that need a token before they will answer with a
/// payload rather than a fault. These are the mock's *own* seeded tokens.
///
/// Every operation missing from here answers with a fault and contributes no
/// shape evidence — see [`PAYLOAD_FLOOR`].
fn body_for(op: &str) -> &'static str {
    match op {
        "GetVideoEncoderConfigurationOptions" | "GetVideoEncoderConfiguration" => {
            "<ConfigurationToken>VEC_1</ConfigurationToken>"
        }
        "GetVideoSourceConfigurationOptions" | "GetVideoSourceConfiguration" => {
            "<ConfigurationToken>VSC_1</ConfigurationToken>"
        }
        "GetAudioEncoderConfigurationOptions" | "GetAudioEncoderConfiguration" => {
            "<ConfigurationToken>AEC_1</ConfigurationToken>"
        }
        "GetAudioSourceConfiguration" => "<ConfigurationToken>ASC_1</ConfigurationToken>",
        "GetMetadataConfiguration" | "GetMetadataConfigurationOptions" => {
            "<ConfigurationToken>MetaConf_1</ConfigurationToken>"
        }
        "GetProfile" => "<ProfileToken>Profile_1</ProfileToken>",
        "GetStreamUri" | "GetSnapshotUri" => {
            "<ProfileToken>Profile_1</ProfileToken><Token>Profile_1</Token>"
        }
        "GetConfiguration" => "<PTZConfigurationToken>PTZConfig_1</PTZConfigurationToken>",
        "GetConfigurationOptions" => "<ConfigurationToken>PTZConfig_1</ConfigurationToken>",
        "GetNode" => "<NodeToken>PTZNode_1</NodeToken>",
        "GetCompatibleConfigurations" | "GetPresets" | "GetPresetTours" => {
            "<ProfileToken>Profile_1</ProfileToken>"
        }
        "GetPresetTour" => {
            "<ProfileToken>Profile_1</ProfileToken><PresetTourToken>Tour_1</PresetTourToken>"
        }
        "GetPresetTourOptions" => "<ProfileToken>Profile_1</ProfileToken>",
        "GetOSDs" | "GetOSDOptions" => "<ConfigurationToken>VSC_1</ConfigurationToken>",
        "GetOSD" => "<OSDToken>OSD_1</OSDToken>",
        "GetRecordingJobState" => "<JobToken>Job_001</JobToken>",
        "GetReplayUri" => "<RecordingToken>Rec_001</RecordingToken>",
        "FindRecordings" => "<Scope/><KeepAliveTime>PT60S</KeepAliveTime>",
        _ => "",
    }
}

/// Imaging and PTZ status take a source or profile token under several names.
fn extra_body(op: &str) -> &'static str {
    match op {
        "GetImagingSettings" | "GetOptions" | "GetMoveOptions" | "GetServiceCapabilities" => {
            "<VideoSourceToken>VS_1</VideoSourceToken>"
        }
        "GetStatus" => {
            "<VideoSourceToken>VS_1</VideoSourceToken><ProfileToken>Profile_1</ProfileToken>"
        }
        _ => "",
    }
}

/// Wrap this legacy probe's source-selected fragments in an identified operation.
/// This preserves response coverage; it does not make these request arguments a
/// normative request corpus. The separate client exchange corpus covers that.
fn identified_probe_request(action: &str, fields: &str) -> String {
    // Match the project's full-profile client intent so this response-shape
    // corpus continues to reach nested configuration renderers after filtering.
    let fields = if action == "http://www.onvif.org/ver20/media/wsdl/GetProfiles" {
        "<Type>All</Type>"
    } else if matches!(
        action,
        "http://www.onvif.org/ver10/media/wsdl/CreateProfile"
            | "http://www.onvif.org/ver20/media/wsdl/CreateProfile"
    ) {
        "<Name>Shape &amp;amp; &lt;marker&gt;</Name>"
    } else {
        fields
    };
    let (path, op) = action.rsplit_once('/').expect("source Action");
    let (namespace, name) = if path.contains("/events/wsdl/") {
        (
            "http://www.onvif.org/ver10/events/wsdl",
            op.strip_suffix("Request").unwrap(),
        )
    } else if path.starts_with("http://docs.oasis-open.org/wsn/") {
        (
            "http://docs.oasis-open.org/wsn/b-2",
            op.strip_suffix("Request").unwrap(),
        )
    } else if path == "http://www.onvif.org/ver10/deviceio/wsdl" {
        ("http://www.onvif.org/ver10/deviceIO/wsdl", op)
    } else {
        (path, op)
    };
    format!("<{name} xmlns='{namespace}'>{fields}</{name}>")
}

// ── The test ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn profile_creation_shape_probes_reach_literal_name_success() {
    for namespace in [
        "http://www.onvif.org/ver10/media/wsdl",
        "http://www.onvif.org/ver20/media/wsdl",
    ] {
        let transport = MockTransport::new();
        let action = format!("{namespace}/CreateProfile");
        let xml = transport
            .soap_post(
                "http://mock",
                &action,
                identified_probe_request(&action, ""),
            )
            .await
            .unwrap();
        let root = parse(&xml).unwrap();
        let response = soap_payload(&root).unwrap();
        assert_eq!(response.local, "CreateProfileResponse");
        let state = transport.device().read();
        assert_eq!(state.profiles.profiles.len(), 5);
        assert_eq!(
            state.profiles.profiles.last().unwrap().name,
            "Shape &amp; <marker>"
        );
    }
}

fn schema_files(dir: &Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            matches!(
                p.extension().and_then(|e| e.to_str()),
                Some("xsd") | Some("wsdl")
            )
        })
        .collect();
    out.sort();
    out
}

#[tokio::test]
#[ignore = "needs the ONVIF schema set; see the module docs and CLAUDE.md's publishing checklist"]
async fn mock_output_matches_the_onvif_schema() {
    let dir = std::env::var("OXVIF_ONVIF_SCHEMA").expect(
        "OXVIF_ONVIF_SCHEMA is required for an explicitly selected schema check; \
         missing resources are not a validation pass",
    );
    let dir = PathBuf::from(&dir);
    let files = schema_files(&dir);
    // Set but wrong is a failure, not a skip: the run was asked for.
    assert!(
        files.len() >= 8,
        "OXVIF_ONVIF_SCHEMA={} holds {} .xsd/.wsdl files; the set needs at least \
         the six service WSDLs plus onvif.xsd and common.xsd. onvif.xsd alone \
         anchors 19% of the output and is not the schema.",
        dir.display(),
        files.len()
    );

    let mut ix = Index::default();
    // Twice: an `xs:element ref=` may point at a global declared in a file
    // loaded later. The second pass overwrites with identical values.
    for _ in 0..2 {
        for f in &files {
            ix.load_file(f).expect("schema file parses");
        }
    }
    assert!(
        ix.types.len() >= TYPE_FLOOR,
        "index holds {} types, floor is {TYPE_FLOOR}. An index that loads \
         little declares little missing, so every check below would pass \
         vacuously.",
        ix.types.len()
    );
    for local in ["Envelope", "Fault"] {
        let ty = ix
            .globals
            .get(&(SOAP_ENV.into(), local.into()))
            .and_then(Option::as_ref);
        assert!(
            ty.is_some_and(|ty| ix.types.contains_key(ty)),
            "SOAP 1.2 {local} must be anchored; include the external envelope schema"
        );
    }

    // Corpus: default response per client action, plus explicitly
    // selected receipt-only responses. A policy migration must not erase the
    // legacy success shapes from this external check or loosen coverage floors.
    let transport = MockTransport::new();
    let mut docs: Vec<(String, String)> = Vec::new();
    for (service, src) in CLIENT_SOURCES {
        for uri in action_uris(src) {
            if !is_action(uri) {
                continue;
            }
            let op = uri.rsplit('/').next().unwrap_or("");
            let fields = if matches!(op, "GetRecordingSearchResults" | "EndSearch") {
                let client = oxvif::OnvifClient::new("http://mock")
                    .with_transport(std::sync::Arc::new(transport.clone()));
                let token = client
                    .find_recordings("http://mock", None, "PT60S")
                    .await
                    .unwrap();
                format!("<SearchToken>{token}</SearchToken>")
            } else {
                format!("{}{}", body_for(op), extra_body(op))
            };
            let body = identified_probe_request(uri, &fields);
            let xml = transport
                .soap_post("http://mock", uri, body.clone())
                .await
                .unwrap_or_else(|e| panic!("{service}/{op}: mock transport failed: {e}"));
            docs.push((format!("{service}__{op}"), xml));
            use oxvif::mock::AckOnlyOperation;
            if let Some(operation) = [
                AckOnlyOperation::DeviceFactoryDefault,
                AckOnlyOperation::EventsUnsubscribe,
                AckOnlyOperation::EventsSynchronizationPoint,
                AckOnlyOperation::DeviceAuxiliaryCommand,
                AckOnlyOperation::PtzAuxiliaryCommand,
                AckOnlyOperation::DeviceReboot,
                AckOnlyOperation::DeviceFirmwareUpgrade,
                AckOnlyOperation::DeviceSystemRestore,
                AckOnlyOperation::EventsSubscribe,
                AckOnlyOperation::EventsRenew,
                AckOnlyOperation::SearchEnd,
                AckOnlyOperation::EventsSeek,
                AckOnlyOperation::RecordingExport,
            ]
            .into_iter()
            .find(|operation| operation.action() == uri)
            {
                let acknowledged = transport
                    .clone()
                    .with_acknowledgment_only(operation)
                    .soap_post("http://mock", uri, body)
                    .await
                    .unwrap();
                docs.push((format!("{service}__{op}__ack_only"), acknowledged));
            }
        }
    }

    let mut run = Run::default();
    let mut payloads = 0;
    let mut faults = 0;
    for (name, xml) in &docs {
        let root = parse(xml).unwrap_or_else(|e| panic!("{name}: {e}"));
        let resp = soap_payload(&root).unwrap_or_else(|e| panic!("{name}: {e}"));
        let envelope_type = ix.globals[&(SOAP_ENV.into(), "Envelope".into())]
            .as_ref()
            .unwrap();
        run.check_anchored(&ix, name, &root, envelope_type, "Envelope");
        if resp.ns == SOAP_ENV && resp.local == "Fault" {
            faults += 1;
        } else {
            payloads += 1;
        }
        let key = (resp.ns.clone(), resp.local.clone());
        // Anchored first: it fills `explained`, which the name check reads.
        match ix.globals.get(&key).cloned().flatten() {
            Some(ty) if ix.types.contains_key(&ty) => {
                run.check_anchored(&ix, name, resp, &ty, &resp.local)
            }
            _ => run
                .unanchored_roots
                .push((name.clone(), resp.ns.clone(), resp.local.clone())),
        }
        run.check_names(&ix, name, resp, &resp.local);
    }

    // ── Coverage floors, before any finding is believed ──────────────────────
    assert!(
        payloads >= PAYLOAD_FLOOR,
        "only {payloads} of {} responses carried a payload rather than a SOAP \
         fault (floor {PAYLOAD_FLOOR}). A fault contributes no success-shape evidence, \
         so this check silently shrinks as operations start refusing the bodies \
         in `body_for`.",
        docs.len()
    );
    assert!(
        run.attrs_checked >= ATTR_FLOOR,
        "only {} emitted attributes were compared against a declaration (floor \
         {ATTR_FLOOR}). All four attribute kinds report on what the mock emits, \
         so a renderer that stopped emitting attributes would leave every one of \
         them at zero and read as clean.",
        run.attrs_checked
    );
    assert!(
        run.anchored >= ANCHORED_FLOOR,
        "only {} subtrees anchored (floor {ANCHORED_FLOOR}). Anchoring needs the \
         response wrapper element, which lives in the service WSDL — a missing \
         WSDL shows up here rather than as findings.",
        run.anchored
    );

    // ── Report ──────────────────────────────────────────────────────────────
    // Rolled up: identical rows across documents collapse, keeping the count.
    // Without this one wrong-namespace element reads as three defects.
    let mut rolled: BTreeMap<(&str, String), Vec<String>> = BTreeMap::new();
    for f in &run.findings {
        rolled
            .entry((f.kind, f.msg.clone()))
            .or_default()
            .push(f.doc.clone());
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for (kind, _) in rolled.keys() {
        *counts.entry(kind).or_default() += 1;
    }

    let other: BTreeSet<String> = run
        .unanchored_roots
        .iter()
        .map(|r| format!("{} ({})", r.2, r.1))
        .collect();

    let declared_attrs: usize = ix.types.values().map(|t| t.attrs.len()).sum();
    println!(
        "schema: {} files, {} types, {} declared elements, {} declared attributes, \
         {} namespaces",
        files.len(),
        ix.types.len(),
        ix.declared.len(),
        declared_attrs,
        ix.known_ns.len()
    );
    println!(
        "corpus: {} responses, {} success payloads, {} anchored nodes, {} faults, \
         {} children skipped, {} attributes checked",
        docs.len(),
        payloads,
        run.anchored,
        faults,
        run.unanchored_children,
        run.attrs_checked
    );
    if !other.is_empty() {
        println!(
            "  unanchored payload roots (including Faults): {}",
            other.iter().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    println!(
        "findings: {} raw, {} distinct {:?}",
        run.findings.len(),
        rolled.len(),
        counts
    );
    for ((kind, msg), where_) in &rolled {
        let at = if where_.len() == 1 {
            where_[0].clone()
        } else {
            format!("{} responses", where_.len())
        };
        println!("  {kind:<16} [{at}] {msg}");
    }

    // ── Every payload root must anchor ───────────────────────────────────────
    //
    // A root that anchors to no global element is a response the schema set
    // does not declare *in the namespace the mock put it in*. Once the schema
    // set is complete that means one of two things, and both are defects:
    // the element name is wrong, or — the interesting one — the operation is
    // addressed to the wrong service.
    //
    // This is a stronger claim than the pins and is asserted separately,
    // because it is not a count: it went from "one, cause unknown" to zero, and
    // the one was `GetDigitalInputs` sent to device management, which
    // `deviceio.wsdl` declares and `devicemgmt.wsdl` does not. It cost a single
    // `UNKNOWN-NAME` row, so the pins alone would have made it look like the
    // smallest finding in the set rather than the only client-facing one.
    //
    // Faults are no longer exempt: the envelope schema is now a prerequisite.
    assert!(
        other.is_empty(),
        "\n{} response root(s) anchor to no declared element: {}\n\
         Each is either a misnamed response or an operation sent to the wrong \
         service — check which WSDL declares the element before assuming the \
         schema set is incomplete.",
        other.len(),
        other.iter().cloned().collect::<Vec<_>>().join(", ")
    );

    // ── Pins ────────────────────────────────────────────────────────────────
    let got: Vec<(&str, usize)> = PINS
        .iter()
        .map(|(k, _)| (*k, counts.get(k).copied().unwrap_or(0)))
        .collect();
    let unpinned: Vec<&str> = counts
        .keys()
        .filter(|k| !PINS.iter().any(|(p, _)| p == *k))
        .copied()
        .collect();
    assert!(
        unpinned.is_empty(),
        "finding kinds with no pin: {unpinned:?}. Add them to PINS with the \
         count this run produced, and say in the commit why they appeared."
    );
    assert_eq!(
        got,
        PINS.to_vec(),
        "\nthe distinct finding counts moved.\n\
         Lower is a fix — update PINS in the same commit as the fix, and update \
         `docs/done/mock-schema-conformance-2026-08.md` §1 and the lab's \
         NOTES.md run 3, which both quote these numbers.\n\
         Higher is a regression — read the rows printed above before touching \
         PINS.\n\
         Different schema release — the counts are pinned against one set; say \
         so rather than editing them silently."
    );
}
