//! Param-aware fixture store for Persona B (record / replay).
//!
//! A [`FixtureStore`] is the set of recorded SOAP exchanges for one device,
//! keyed by the pair **(SOAP action, canonical (a)-masked request)** (see
//! [`crate::mock::canon`]). Neither half suffices alone:
//!
//! - Keying on the canonicalised request — not the bare action name, as the
//!   older [`FixtureTransport`](crate::FixtureTransport) does — is what lets
//!   `GetProfile(token=A)` and `GetProfile(token=B)` coexist, while volatile
//!   transport fields (MessageID, nonce, timestamps) never fragment the key.
//! - Keying *also* on the action is what keeps two services apart. The
//!   canonicaliser strips prefixes to local names and masks the endpoint URL as
//!   ephemera, so Media1's `<trt:GetProfiles/>` and Media2's
//!   `<tr2:GetProfiles/>` share one `key_canon`; before 0.14 the second
//!   overwrote the first and reads of one service were answered from the other.
//!
//! On disk it is a single `fixtures.json` per device directory
//! (`<vendor>-<model>/fixtures.json`); [`FixtureStore::load`] pulls the whole
//! set into memory. Canonical keys select buckets, not unique identities.
//! Distinct requests survive collisions; request-aware lookups scan their bucket.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::mock::canon::{Masking, canonicalize};
use crate::redact::{redact_credentials, scrub_url_userinfo};

/// File name of the fixture set inside a device directory.
const FIXTURES_FILE: &str = "fixtures.json";

/// Counts for one exact SOAP Action URI in a [`FixtureSummary`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureActionSummary {
    /// Exact recorded Action URI, without collapsing namespaces or local names.
    /// Caller-supplied action strings are retained; review them before sharing.
    pub action: String,
    /// Stored exchanges for this Action, including faults and unreadable bodies.
    pub fixtures: usize,
    /// Responses with a direct `Fault` child in their parsed SOAP Body.
    pub faults: usize,
    /// Responses for which oxvif cannot parse XML and locate a SOAP Body.
    pub unreadable: usize,
}

/// Offline inventory of stored exchanges, not a device-conformance verdict.
///
/// Counts use the current store after upserts and collision retention, not the
/// number of network attempts. Transport failures are not stored and cannot be
/// inferred here; use the recording [`SweepReport`](super::SweepReport).
/// Fault detection follows oxvif's local-name SOAP parser (SOAP 1.1 and 1.2),
/// without validating namespaces, required Fault fields, or operation payloads.
/// A readable non-Fault response is therefore not necessarily a successful read.
/// Raw XML, keys, device labels, Fault reasons and parsed values are omitted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureSummary {
    /// Total stored exchanges, equal to [`FixtureStore::len`].
    pub fixtures: usize,
    /// Total responses whose parsed Body has a direct `Fault` child.
    pub faults: usize,
    /// Total responses with an XML parse error or no SOAP Body.
    pub unreadable: usize,
    /// Number of `(Action, canonical key)` buckets holding multiple requests.
    /// Each retained request still counts as a fixture; none is collapsed here.
    pub collision_buckets: usize,
    /// Per-Action counts, sorted lexicographically by the exact Action URI.
    pub actions: Vec<FixtureActionSummary>,
}

/// One recorded request/response exchange.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fixture {
    /// The canonical, (a)-masked request — half of the lookup key (`action` is
    /// the other half), and human-readable. URL `user:pass@` pairs are removed
    /// from the projection as well as from the recorded request.
    pub key_canon: String,
    /// The SOAP action URI this exchange answered.
    pub action: String,
    /// The request envelope as recorded, with WS-Security `Password`/`Nonce`
    /// and any body `tt:Password` (`CreateUsers`, `SetUser`) blanked and
    /// literal `user:pass@` URL credential pairs stripped. These
    /// targeted transforms are not a general secret detector; inspect captures
    /// before sharing, especially custom fields or encoded credential forms.
    pub request_raw: String,
    /// The device's response envelope, stored for faithful replay — with any
    /// literal `user:pass@` URL credential pair (e.g. an `rtsp://` stream URI)
    /// stripped. Other response content is retained, not certified secret-free.
    pub response_raw: String,
}

/// Progress of a per-fixture pass over a [`FixtureStore`] — one event per
/// recorded exchange examined.
///
/// Emitted by [`FixtureStore::verify_parsing_with_progress`] and
/// [`FixtureStore::diff_against_synthetic_with_progress`]. The unit of work is
/// one recorded [`Fixture`]. `(action, key_canon)` can collide; use `done` to
/// identify its ordinal within this pass, not that pair as a unique row ID.
///
/// [`FixtureStore::verify_parsing_with_progress`]: FixtureStore::verify_parsing_with_progress
/// [`FixtureStore::diff_against_synthetic_with_progress`]: FixtureStore::diff_against_synthetic_with_progress
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixtureProgress {
    /// The SOAP action URI of the fixture just examined.
    pub action: String,
    /// The canonical, ephemera-masked request of the fixture just examined.
    pub key_canon: String,
    /// Fixtures completed so far, counting this one — `1..=total`.
    pub done: usize,
    /// Total fixtures in the store, known before the pass starts.
    pub total: usize,
}

/// On-disk shape of a device's fixture set.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct OnDisk {
    #[serde(default)]
    device: String,
    fixtures: Vec<Fixture>,
}

/// An in-memory set of [`Fixture`]s for one device, indexed by
/// `(action, key_canon)`.
#[derive(Debug, Clone, Default)]
pub struct FixtureStore {
    device: String,
    fixtures: Vec<Fixture>,
    /// `(action, key_canon)` → collision bucket of indices into `fixtures`.
    /// Full request equivalence, not the legacy key, permits replacement.
    /// Both key halves are needed:
    /// the key alone collides across services (Media1 and Media2 `GetProfiles`
    /// canonicalise identically), the action alone collides across params.
    index: HashMap<(String, String), Vec<usize>>,
}

impl FixtureStore {
    /// An empty store labelled `device` (e.g. `"hikvision-ds2cd"`).
    pub fn new(device: impl Into<String>) -> Self {
        Self {
            device: device.into(),
            fixtures: Vec::new(),
            index: HashMap::new(),
        }
    }

    /// Load `<dir>/fixtures.json` into memory.
    ///
    /// URL credential pairs in legacy canonical keys are removed in memory;
    /// same-request duplicates use the last stored entry; distinct requests in
    /// the same canonical bucket are retained. Previously overwritten records
    /// cannot be recovered. The on-disk JSON shape is unchanged, but older
    /// readers can collapse collision buckets again; keep backups on downgrade.
    /// This does not rewrite the source file or resanitize its raw envelopes.
    /// Explicitly save the returned store to persist the cleaned keys, and
    /// review older files/backups before sharing them.
    pub fn load(dir: impl AsRef<Path>) -> io::Result<Self> {
        let path = dir.as_ref().join(FIXTURES_FILE);
        let text = std::fs::read_to_string(&path)?;
        let on_disk: OnDisk = serde_json::from_str(&text)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        let mut store = Self::new(on_disk.device);
        for mut f in on_disk.fixtures {
            // Older recorders scrubbed the envelope but not its projected key.
            // Normalize only that credential representation; do not regenerate
            // the key from redacted raw XML or rewrite the caller's file here.
            f.key_canon = scrub_url_userinfo(&f.key_canon);
            store.insert(f);
        }
        Ok(store)
    }

    /// Write the store to `<dir>/fixtures.json` (pretty-printed), creating the
    /// directory if needed.
    pub fn save(&self, dir: impl AsRef<Path>) -> io::Result<()> {
        let dir = dir.as_ref();
        std::fs::create_dir_all(dir)?;
        let on_disk = OnDisk {
            device: self.device.clone(),
            fixtures: self.fixtures.clone(),
        };
        let text = serde_json::to_string_pretty(&on_disk)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        std::fs::write(dir.join(FIXTURES_FILE), text)
    }

    /// Record one exchange: derive the canonical key from `request_raw`, scrub
    /// the supported credential forms (WS-Security `Password`/`Nonce` and the
    /// body `tt:Password` in the request, plus literal `user:pass@` URL pairs
    /// in either envelope), and upsert (last write
    /// wins only for an equivalent sanitized request within the same Action/key
    /// bucket). Distinct requests sharing the legacy projection remain stored.
    /// URL credential pairs are also stripped after canonical projection so
    /// the key and replay lookup do not depend on a URL password. Do not use
    /// this as a general-purpose sanitizer for arbitrary private device data.
    pub fn record(&mut self, action: &str, request_raw: &str, response_raw: &str) {
        let key_canon = canonicalize(request_raw, Masking::Key);
        self.insert(Fixture {
            key_canon,
            action: action.to_string(),
            request_raw: scrub_url_userinfo(&redact_credentials(request_raw)),
            response_raw: scrub_url_userinfo(response_raw),
        });
    }

    /// Look up the exchange one `action` answered for a canonical request key.
    ///
    /// Both halves are load-bearing. The canonicaliser keeps only local names
    /// and masks the endpoint URL as transport ephemera, so Media1's
    /// `<trt:GetProfiles/>` and Media2's `<tr2:GetProfiles/>` produce the *same*
    /// `key_canon`; only the action tells them apart.
    /// Legacy caller-provided keys have URL credential pairs stripped before
    /// lookup, matching the in-memory normalization performed by [`Self::load`].
    /// Returns `None` for a colliding bucket: the key alone cannot select an
    /// identity safely. Use [`Self::lookup_request`] when the request is known.
    pub fn lookup(&self, action: &str, key_canon: &str) -> Option<&Fixture> {
        let indices = self
            .index
            .get(&(action.to_string(), scrub_url_userinfo(key_canon)))?;
        match indices.as_slice() {
            [i] => self.fixtures.get(*i),
            _ => None,
        }
    }

    /// Select a fixture by full Action and request identity, not just a legacy key.
    ///
    /// Distinct requests sharing a canonical key remain separate. Returns `None`
    /// when no unique match exists. Qualified header ephemera and equivalent XML
    /// spellings may match; malformed, mixed-content or unresolved QName documents
    /// require exact sanitized bytes. This is not full ONVIF validation.
    pub fn lookup_request(&self, action: &str, request: &str) -> Option<&Fixture> {
        let key = canonicalize(request, Masking::Key);
        let indices = self.index.get(&(action.to_string(), key))?;
        let request = scrub_url_userinfo(&redact_credentials(request));
        let mut matches = indices.iter().filter_map(|&i| {
            let fixture = &self.fixtures[i];
            crate::mock::recording_equivalent(&fixture.request_raw, &request).then_some(fixture)
        });
        let matched = matches.next()?;
        if matches.next().is_some() {
            None
        } else {
            Some(matched)
        }
    }

    /// The device label this set was recorded for.
    pub fn device(&self) -> &str {
        &self.device
    }

    /// The recorded exchanges, in insertion order — for rendering the clone's
    /// contents or driving analysis such as [`diff_against_synthetic`].
    ///
    /// [`diff_against_synthetic`]: FixtureStore::diff_against_synthetic
    pub fn fixtures(&self) -> &[Fixture] {
        &self.fixtures
    }

    /// Number of stored exchanges.
    pub fn len(&self) -> usize {
        self.fixtures.len()
    }

    /// Whether the store holds no exchanges.
    pub fn is_empty(&self) -> bool {
        self.fixtures.is_empty()
    }

    /// Summarize the clone without network access or running operation parsers.
    ///
    /// See [`FixtureSummary`] for counting, Fault-detection and privacy limits.
    /// This reads the current snapshot without modifying it or its disk files.
    ///
    /// ```
    /// use oxvif::metamorph::FixtureStore;
    /// let mut store = FixtureStore::new("example");
    /// store.record("urn:example/Get", "<Get/>", "<Envelope><Body><Result/></Body></Envelope>");
    /// let summary = store.summary();
    /// assert_eq!(summary.fixtures, 1);
    /// assert_eq!(summary.actions[0].action, "urn:example/Get");
    /// assert_eq!(summary.faults, 0);
    /// ```
    pub fn summary(&self) -> FixtureSummary {
        let mut summary = FixtureSummary {
            fixtures: self.len(),
            collision_buckets: self
                .index
                .values()
                .filter(|bucket| bucket.len() > 1)
                .count(),
            ..FixtureSummary::default()
        };
        let mut actions = BTreeMap::<&str, FixtureActionSummary>::new();
        for fixture in &self.fixtures {
            let counts = actions.entry(&fixture.action).or_default();
            counts.fixtures += 1;
            match crate::soap::parse_soap_body(&fixture.response_raw) {
                Ok(body) if body.child("Fault").is_some() => {
                    counts.faults += 1;
                    summary.faults += 1;
                }
                Err(_) => {
                    counts.unreadable += 1;
                    summary.unreadable += 1;
                }
                Ok(_) => {}
            }
        }
        summary.actions = actions
            .into_iter()
            .map(|(action, counts)| FixtureActionSummary {
                action: action.to_owned(),
                ..counts
            })
            .collect();
        summary
    }

    fn insert(&mut self, f: Fixture) {
        let key = (f.action.clone(), f.key_canon.clone());
        let bucket = self.index.entry(key).or_default();
        if let Some(i) = bucket.iter().copied().find(|&i| {
            crate::mock::recording_equivalent(&self.fixtures[i].request_raw, &f.request_raw)
        }) {
            self.fixtures[i] = f;
        } else {
            let i = self.fixtures.len();
            bucket.push(i);
            self.fixtures.push(f);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    const GET_PROFILE_A: &str =
        "<Envelope><Body><GetProfile><ProfileToken>A</ProfileToken></GetProfile></Body></Envelope>";
    const GET_PROFILE_B: &str =
        "<Envelope><Body><GetProfile><ProfileToken>B</ProfileToken></GetProfile></Body></Envelope>";

    #[test]
    fn summary_empty_and_mixed_responses_have_explicit_counting_units() {
        let mut store = FixtureStore::new("private-device-label");
        assert_eq!(store.summary(), FixtureSummary::default());
        for (action, request, response) in [
            (
                "urn:z/Get",
                "<A/>",
                "<Envelope><Body><Result><Fault>nested-private-text</Fault></Result></Body></Envelope>",
            ),
            (
                "urn:a/Get",
                "<B/>",
                "<s:Envelope xmlns:s='http://www.w3.org/2003/05/soap-envelope'><s:Body><s:Fault><s:Reason><s:Text>private-reason</s:Text></s:Reason></s:Fault></s:Body></s:Envelope>",
            ),
            (
                "urn:a/Get",
                "<C/>",
                "<s:Envelope xmlns:s='http://schemas.xmlsoap.org/soap/envelope/'><s:Body><s:Fault><faultstring>private-reason</faultstring></s:Fault></s:Body></s:Envelope>",
            ),
            ("urn:a/Get", "<D/>", "<Envelope><Header/></Envelope>"),
            ("urn:z/Get", "<E/>", "<Envelope><Body></Envelope>"),
        ] {
            store.record(action, request, response);
        }
        let summary = store.summary();
        assert_eq!(summary.fixtures, 5);
        assert_eq!(summary.faults, 2);
        assert_eq!(summary.unreadable, 2);
        assert_eq!(summary.collision_buckets, 0);
        assert_eq!(
            summary.actions,
            vec![
                FixtureActionSummary {
                    action: "urn:a/Get".into(),
                    fixtures: 3,
                    faults: 2,
                    unreadable: 1
                },
                FixtureActionSummary {
                    action: "urn:z/Get".into(),
                    fixtures: 2,
                    faults: 0,
                    unreadable: 1
                },
            ]
        );
        let json = serde_json::to_string(&summary).unwrap();
        assert!(!json.contains("private-"));
        assert!(!json.contains("Envelope"));
        assert_eq!(
            serde_json::from_str::<FixtureSummary>(&json).unwrap(),
            summary
        );
    }

    #[test]
    fn summary_retains_collisions_counts_current_upserts_and_does_not_rewrite_disk() {
        let mut store = FixtureStore::new("example");
        let first = "<Get><Token> A</Token></Get>";
        let second = "<Get><Token>A</Token></Get>";
        store.record(
            "urn:Get",
            first,
            "<Envelope><Body><Fault/></Body></Envelope>",
        );
        store.record(
            "urn:Get",
            second,
            "<Envelope><Body><Result/></Body></Envelope>",
        );
        assert_eq!(store.fixtures()[0].key_canon, store.fixtures()[1].key_canon);
        assert_eq!(store.summary().collision_buckets, 1);
        assert_eq!(store.summary().faults, 1);
        store.record(
            "urn:Get",
            first,
            "<Envelope><Body><Result/></Body></Envelope>",
        );
        let expected = FixtureSummary {
            fixtures: 2,
            collision_buckets: 1,
            actions: vec![FixtureActionSummary {
                action: "urn:Get".into(),
                fixtures: 2,
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(store.summary(), expected);
        let dir = tmp_dir("summary");
        store.save(&dir).unwrap();
        let path = dir.join(FIXTURES_FILE);
        let original = std::fs::read(&path).unwrap();
        let loaded = FixtureStore::load(&dir).unwrap();
        assert_eq!(loaded.summary(), expected);
        assert_eq!(loaded.summary(), expected, "repeat calls are read-only");
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(loaded.fixtures().len(), 2);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn param_aware_key_keeps_distinct_tokens_apart() {
        let mut store = FixtureStore::new("dev");
        store.record("act/GetProfile", GET_PROFILE_A, "<respA/>");
        store.record("act/GetProfile", GET_PROFILE_B, "<respB/>");
        assert_eq!(store.len(), 2, "distinct tokens must not collide");

        let key_a = canonicalize(GET_PROFILE_A, Masking::Key);
        let key_b = canonicalize(GET_PROFILE_B, Masking::Key);
        assert_eq!(
            store.lookup("act/GetProfile", &key_a).unwrap().response_raw,
            "<respA/>"
        );
        assert_eq!(
            store.lookup("act/GetProfile", &key_b).unwrap().response_raw,
            "<respB/>"
        );
    }

    #[test]
    fn ephemera_jitter_does_not_fragment_the_key() {
        let mut store = FixtureStore::new("dev");
        let req1 = "<Envelope xmlns='http://www.w3.org/2003/05/soap-envelope'><Header><MessageID xmlns='http://www.w3.org/2005/08/addressing'>uuid:aaa</MessageID></Header>\
                    <Body><GetHostname/></Body></Envelope>";
        let req2 = "<Envelope xmlns='http://www.w3.org/2003/05/soap-envelope'><Header><MessageID xmlns='http://www.w3.org/2005/08/addressing'>uuid:bbb</MessageID></Header>\
                    <Body><GetHostname/></Body></Envelope>";
        store.record("act/GetHostname", req1, "<r1/>");
        store.record("act/GetHostname", req2, "<r2/>");
        assert_eq!(
            store.len(),
            1,
            "a fresh MessageID must not create a new entry"
        );
        // Last write wins.
        let key = canonicalize(req2, Masking::Key);
        assert_eq!(
            store.lookup("act/GetHostname", &key).unwrap().response_raw,
            "<r2/>"
        );
    }

    #[test]
    fn record_redacts_wssecurity_credentials() {
        let mut store = FixtureStore::new("dev");
        let req = "<Envelope><Header><wsse:Password Type=\"..#PasswordDigest\">SECRET==\
                   </wsse:Password><wsse:Nonce>NONCE==</wsse:Nonce></Header>\
                   <Body><GetHostname/></Body></Envelope>";
        store.record("act/GetHostname", req, "<r/>");
        let key = canonicalize(req, Masking::Key);
        let stored = &store.lookup("act/GetHostname", &key).unwrap().request_raw;
        assert!(!stored.contains("SECRET=="), "password leaked: {stored}");
        assert!(!stored.contains("NONCE=="), "nonce leaked: {stored}");
        assert!(stored.contains(">[redacted]</wsse:Password>"));
    }

    #[test]
    fn record_scrubs_url_credentials_in_stream_uri() {
        let mut store = FixtureStore::new("dev");
        let req = "<Envelope><Body><GetStreamUri/></Body></Envelope>";
        let resp = "<Envelope><Body><GetStreamUriResponse><Uri>\
                    rtsp://admin:s3cr3t@10.0.0.5:554/Streaming/Channels/101\
                    </Uri></GetStreamUriResponse></Body></Envelope>";
        store.record("act/GetStreamUri", req, resp);
        let key = canonicalize(req, Masking::Key);
        let stored = &store.lookup("act/GetStreamUri", &key).unwrap().response_raw;
        assert!(!stored.contains("s3cr3t"), "password leaked: {stored}");
        assert!(!stored.contains("admin:"), "userinfo leaked: {stored}");
        assert!(
            stored.contains("rtsp://10.0.0.5:554/Streaming/Channels/101"),
            "host/path must survive: {stored}"
        );
    }

    // The transform's own edge cases (bare `user@host`, `host:port`) are covered
    // once, next to the function, in `crate::redact`. What belongs here is that
    // `record` applies it — the two tests above.

    static TMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn tmp_dir(label: &str) -> std::path::PathBuf {
        let id = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let d = std::env::temp_dir().join(format!(
            "oxvif-metamorph-{}-{}-{label}",
            std::process::id(),
            id
        ));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn save_then_load_roundtrips() {
        let dir = tmp_dir("roundtrip");
        let mut store = FixtureStore::new("acme-cam");
        store.record(
            "act/GetHostname",
            "<Envelope><Body><GetHostname/></Body></Envelope>",
            "<r/>",
        );
        store.save(&dir).unwrap();

        let loaded = FixtureStore::load(&dir).unwrap();
        assert_eq!(loaded.device(), "acme-cam");
        assert_eq!(loaded.len(), 1);
        let key = canonicalize(
            "<Envelope><Body><GetHostname/></Body></Envelope>",
            Masking::Key,
        );
        assert_eq!(
            loaded.lookup("act/GetHostname", &key).unwrap().response_raw,
            "<r/>"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn loading_legacy_url_keys_sanitizes_memory_without_rewriting_disk() {
        let dir = tmp_dir("legacy-url-key");
        let request = "<GetResource><Uri>rtsp://camera.invalid/path</Uri></GetResource>";
        let mut store = FixtureStore::new("synthetic-legacy-927");
        store.record("urn:legacy/GetResource", request, "<older-927/>");
        // Model an older file whose raw envelopes were scrubbed but whose key
        // was derived before scrubbing. No real credentials or files are used.
        let mut legacy = store.fixtures()[0].clone();
        legacy.key_canon = legacy
            .key_canon
            .replace("rtsp://", "rtsp://probe:secret-927@");
        legacy.response_raw = "<newer-928/>".into();
        store.insert(legacy.clone());
        store.save(&dir).unwrap();
        let path = dir.join(FIXTURES_FILE);
        let original_bytes = std::fs::read(&path).unwrap();

        let loaded = FixtureStore::load(&dir).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            original_bytes,
            "load must not rewrite disk"
        );
        assert_eq!(
            loaded.len(),
            1,
            "credential-only duplicate keys merge last-write-wins"
        );
        let clean_key = canonicalize(request, Masking::Key);
        assert_eq!(loaded.fixtures()[0].key_canon, clean_key);
        assert_eq!(
            loaded
                .lookup("urn:legacy/GetResource", &clean_key)
                .unwrap()
                .response_raw,
            "<newer-928/>"
        );
        assert_eq!(
            loaded
                .lookup("urn:legacy/GetResource", &legacy.key_canon)
                .unwrap()
                .response_raw,
            "<newer-928/>"
        );

        loaded.save(&dir).unwrap();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("secret-927")
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_key_cleanup_preserves_distinct_colliding_requests() {
        let dir = tmp_dir("legacy-url-collision");
        let action = "urn:legacy/GetResource";
        let first =
            "<GetResource><Uri>rtsp://camera.invalid/path</Uri><Token> P</Token></GetResource>";
        let second = first.replace("> P<", ">P<");
        let mut store = FixtureStore::new("synthetic-legacy-collision");
        store.record(action, first, "<first-931/>");
        let mut legacy = store.fixtures()[0].clone();
        legacy.key_canon = legacy
            .key_canon
            .replace("rtsp://", "rtsp://probe:secret-931@");
        legacy.request_raw = second.clone();
        legacy.response_raw = "<second-932/>".into();
        store.insert(legacy);
        store.save(&dir).unwrap();
        let path = dir.join(FIXTURES_FILE);
        let original = std::fs::read(&path).unwrap();
        let loaded = FixtureStore::load(&dir).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), original);
        assert_eq!(loaded.len(), 2);
        assert_eq!(
            loaded.fixtures()[0].key_canon,
            loaded.fixtures()[1].key_canon
        );
        assert!(
            loaded
                .lookup(action, &loaded.fixtures()[0].key_canon)
                .is_none()
        );
        assert_eq!(
            loaded.lookup_request(action, first).unwrap().response_raw,
            "<first-931/>"
        );
        assert_eq!(
            loaded.lookup_request(action, &second).unwrap().response_raw,
            "<second-932/>"
        );
        loaded.save(&dir).unwrap();
        assert!(
            !std::fs::read_to_string(&path)
                .unwrap()
                .contains("secret-931")
        );
        assert_eq!(FixtureStore::load(&dir).unwrap().len(), 2);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir(dir).unwrap();
    }

    // ── NET 4: invariants Stage 3 must preserve ───────────────────────────────

    /// Ephemera de-duplication, checked on the whole `Fixture` rather than just
    /// the store length: two recordings of the same operation that differ only
    /// in `MessageID` must collapse onto one entry whose `action` and
    /// `key_canon` survive, with the later response winning.
    ///
    /// Complements `ephemera_jitter_does_not_fragment_the_key` above, which
    /// pins the length and last-write-wins but not the retained metadata.
    #[test]
    fn ephemera_dedup_keeps_one_fixture_with_its_action_and_key() {
        const ACTION: &str = "http://www.onvif.org/ver10/device/wsdl/GetHostname";
        let req1 = "<Envelope xmlns='http://www.w3.org/2003/05/soap-envelope'><Header><MessageID xmlns='http://www.w3.org/2005/08/addressing'>uuid:aaa</MessageID></Header>\
                    <Body><GetHostname/></Body></Envelope>";
        let req2 = "<Envelope xmlns='http://www.w3.org/2003/05/soap-envelope'><Header><MessageID xmlns='http://www.w3.org/2005/08/addressing'>uuid:bbb</MessageID></Header>\
                    <Body><GetHostname/></Body></Envelope>";

        // Both requests canonicalise to the same key — that is *why* they merge.
        let key = canonicalize(req1, Masking::Key);
        assert_eq!(key, canonicalize(req2, Masking::Key));
        assert!(
            !key.contains("uuid:aaa") && !key.contains("uuid:bbb"),
            "the MessageID must be masked out of the key: {key}"
        );

        let mut store = FixtureStore::new("dev");
        store.record(ACTION, req1, "<r1/>");
        store.record(ACTION, req2, "<r2/>");

        assert_eq!(store.len(), 1);
        assert_eq!(store.fixtures().len(), 1);
        let f = &store.fixtures()[0];
        assert_eq!(f.action, ACTION);
        assert_eq!(f.key_canon, key);
        assert_eq!(f.response_raw, "<r2/>", "last write wins");
        assert!(
            f.request_raw.contains("uuid:bbb"),
            "the retained request is the later one: {}",
            f.request_raw
        );
        assert_eq!(store.lookup(ACTION, &key).unwrap().response_raw, "<r2/>");
    }

    /// `save` → `load` round-trip over several fixtures: device label, count,
    /// insertion order, and every fixture's `action` / `key_canon` /
    /// `request_raw` / `response_raw` come back byte-identical.
    #[test]
    fn save_then_load_preserves_every_fixture_and_its_action() {
        const GET_HOSTNAME: &str = "http://www.onvif.org/ver10/device/wsdl/GetHostname";
        const GET_PROFILE: &str = "http://www.onvif.org/ver10/media/wsdl/GetProfile";

        let dir = tmp_dir("actions");
        let mut store = FixtureStore::new("acme-cam");
        store.record(
            GET_HOSTNAME,
            "<Envelope><Body><GetHostname/></Body></Envelope>",
            "<HostnameResponse/>",
        );
        store.record(GET_PROFILE, GET_PROFILE_A, "<respA/>");
        store.record(GET_PROFILE, GET_PROFILE_B, "<respB/>");
        store.save(&dir).unwrap();

        let loaded = FixtureStore::load(&dir).unwrap();
        assert_eq!(loaded.device(), "acme-cam");
        assert_eq!(loaded.len(), 3);
        assert_eq!(
            loaded
                .fixtures()
                .iter()
                .map(|f| f.action.as_str())
                .collect::<Vec<_>>(),
            vec![GET_HOSTNAME, GET_PROFILE, GET_PROFILE],
            "actions survive the round-trip, in insertion order"
        );
        assert_eq!(
            loaded.fixtures().len(),
            store.fixtures().len(),
            "no fixture is dropped"
        );
        for (before, after) in store.fixtures().iter().zip(loaded.fixtures()) {
            assert_eq!(before.key_canon, after.key_canon);
            assert_eq!(before.action, after.action);
            assert_eq!(before.request_raw, after.request_raw);
            assert_eq!(before.response_raw, after.response_raw);
        }

        // The reloaded index still resolves each distinct request separately.
        assert_eq!(
            loaded
                .lookup(GET_PROFILE, &canonicalize(GET_PROFILE_A, Masking::Key))
                .unwrap()
                .response_raw,
            "<respA/>"
        );
        assert_eq!(
            loaded
                .lookup(GET_PROFILE, &canonicalize(GET_PROFILE_B, Masking::Key))
                .unwrap()
                .response_raw,
            "<respB/>"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    // ── D1: the store key is (action, key_canon) ──────────────────────────────

    const MEDIA1_GET_PROFILES: &str = "http://www.onvif.org/ver10/media/wsdl/GetProfiles";
    const MEDIA2_GET_PROFILES: &str = "http://www.onvif.org/ver20/media/wsdl/GetProfiles";

    /// Media1's `GetProfiles`, as `src/client/media.rs` builds it.
    const MEDIA1_PROFILES_REQ: &str = "<Envelope><Header><To>http://cam/onvif/Media</To></Header>\
                                       <Body><trt:GetProfiles/></Body></Envelope>";
    /// Media2's `GetProfiles`, as `src/client/media2.rs` builds it. Differs from
    /// Media1 only in the prefix and the endpoint — both of which the
    /// canonicaliser removes.
    const MEDIA2_PROFILES_REQ: &str = "<Envelope><Header><To>http://cam/onvif/Media2</To></Header>\
                                       <Body><tr2:GetProfiles/></Body></Envelope>";

    const MEDIA1_PROFILES_RESP: &str = "<Envelope><Body><trt:GetProfilesResponse>\
                                        <Profiles token=\"media1-profile\"/>\
                                        </trt:GetProfilesResponse></Body></Envelope>";
    const MEDIA2_PROFILES_RESP: &str = "<Envelope><Body><tr2:GetProfilesResponse>\
                                        <Profiles token=\"media2-profile\"/>\
                                        </tr2:GetProfilesResponse></Body></Envelope>";

    /// Premise guard for the three tests below: Media1's and Media2's
    /// `GetProfiles` really do canonicalise to one key, so the collision they
    /// exercise is *constructed*, not assumed. The canonicaliser keeps only
    /// local names (`trt:`/`tr2:` drop out) and masks `To` as transport
    /// ephemera, which removes the one field that distinguished the services.
    #[test]
    fn media1_and_media2_get_profiles_share_one_canonical_key() {
        let key1 = canonicalize(MEDIA1_PROFILES_REQ, Masking::Key);
        let key2 = canonicalize(MEDIA2_PROFILES_REQ, Masking::Key);
        assert_eq!(
            key1, key2,
            "the two services' requests must canonicalise identically"
        );
        assert!(
            !key1.contains("trt") && !key1.contains("tr2") && !key1.contains("cam"),
            "neither the prefix nor the endpoint survives into the key: {key1}"
        );
    }

    /// D1: two actions whose canonical request bodies match must be two
    /// fixtures, each resolving to *its own* response. Asserting only the length
    /// would pass on a store that kept two entries but crossed the responses.
    #[test]
    fn two_actions_sharing_a_canonical_body_are_two_fixtures() {
        let key = canonicalize(MEDIA1_PROFILES_REQ, Masking::Key);
        assert_eq!(key, canonicalize(MEDIA2_PROFILES_REQ, Masking::Key));

        let mut store = FixtureStore::new("dev");
        store.record(
            MEDIA1_GET_PROFILES,
            MEDIA1_PROFILES_REQ,
            MEDIA1_PROFILES_RESP,
        );
        store.record(
            MEDIA2_GET_PROFILES,
            MEDIA2_PROFILES_REQ,
            MEDIA2_PROFILES_RESP,
        );

        assert_eq!(
            store.len(),
            2,
            "one canonical key under two actions is two exchanges, not one"
        );
        assert_eq!(
            store
                .lookup(MEDIA1_GET_PROFILES, &key)
                .unwrap()
                .response_raw,
            MEDIA1_PROFILES_RESP,
            "Media1 must resolve to the Media1 envelope"
        );
        assert_eq!(
            store
                .lookup(MEDIA2_GET_PROFILES, &key)
                .unwrap()
                .response_raw,
            MEDIA2_PROFILES_RESP,
            "Media2 must resolve to the Media2 envelope"
        );
        assert!(
            store
                .lookup("http://www.onvif.org/ver10/device/wsdl/GetProfiles", &key)
                .is_none(),
            "an action that was never recorded must miss, even on a known key"
        );
    }

    /// The on-disk format needs no migration: `Fixture` already carries
    /// `action`, and `load` rebuilds the index by re-`insert`ing, so a store
    /// holding both colliding fixtures survives a round-trip intact.
    #[test]
    fn save_then_load_keeps_both_actions_that_share_one_key() {
        let dir = tmp_dir("collision");
        let key = canonicalize(MEDIA1_PROFILES_REQ, Masking::Key);

        let mut store = FixtureStore::new("acme-cam");
        store.record(
            MEDIA1_GET_PROFILES,
            MEDIA1_PROFILES_REQ,
            MEDIA1_PROFILES_RESP,
        );
        store.record(
            MEDIA2_GET_PROFILES,
            MEDIA2_PROFILES_REQ,
            MEDIA2_PROFILES_RESP,
        );
        store.save(&dir).unwrap();

        let loaded = FixtureStore::load(&dir).unwrap();
        assert_eq!(loaded.len(), 2, "both exchanges survive save + load");
        assert_eq!(
            loaded
                .lookup(MEDIA1_GET_PROFILES, &key)
                .unwrap()
                .response_raw,
            MEDIA1_PROFILES_RESP
        );
        assert_eq!(
            loaded
                .lookup(MEDIA2_GET_PROFILES, &key)
                .unwrap()
                .response_raw,
            MEDIA2_PROFILES_RESP
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
