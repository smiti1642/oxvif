//! Isolated tracing process: concurrent client tests must not race callsite registration.
use oxvif::{OnvifClient, transport::Transport};

type TraceFields = std::collections::BTreeMap<String, String>;

#[derive(Clone, Default)]
struct TraceRecorder(std::sync::Arc<std::sync::Mutex<Vec<TraceFields>>>);

impl tracing::Subscriber for TraceRecorder {
    fn register_callsite(
        &self,
        _: &'static tracing::Metadata<'static>,
    ) -> tracing::subscriber::Interest {
        tracing::subscriber::Interest::sometimes()
    }
    fn max_level_hint(&self) -> Option<tracing::metadata::LevelFilter> {
        Some(tracing::metadata::LevelFilter::TRACE)
    }
    fn enabled(&self, metadata: &tracing::Metadata<'_>) -> bool {
        metadata.target().starts_with("oxvif::client")
    }
    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }
    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}
    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}
    fn enter(&self, _: &tracing::span::Id) {}
    fn exit(&self, _: &tracing::span::Id) {}
    fn event(&self, event: &tracing::Event<'_>) {
        struct Values(std::collections::BTreeMap<String, String>);
        impl tracing::field::Visit for Values {
            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.0.insert(field.name().into(), format!("{value:?}"));
            }
            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                self.0.insert(field.name().into(), value.into());
            }
            fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
                self.0.insert(field.name().into(), value.to_string());
            }
        }
        let mut values = Values(Default::default());
        event.record(&mut values);
        self.0.lock().unwrap().push(values.0);
    }
}

#[tokio::test(flavor = "current_thread")]
async fn soap_trace_contains_only_metadata_for_success_and_transport_failure() {
    struct PrivateError;
    #[async_trait::async_trait]
    impl Transport for PrivateError {
        async fn soap_post(
            &self,
            _: &str,
            _: &str,
            _: String,
        ) -> Result<String, oxvif::transport::TransportError> {
            Err(oxvif::transport::TransportError::HttpStatus {
                status: 403,
                body: "private-http-error-body".into(),
            })
        }
    }
    let recorder = TraceRecorder::default();
    let _guard = tracing::subscriber::set_default(recorder.clone());
    let response = "<Envelope><Body><GetHostnameResponse><HostnameInformation><FromDHCP>false</FromDHCP><Name>private-device-hostname</Name></HostnameInformation></GetHostnameResponse></Body></Envelope>";
    struct Reply {
        body: &'static str,
        bytes: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    }
    #[async_trait::async_trait]
    impl Transport for Reply {
        async fn soap_post(
            &self,
            _: &str,
            _: &str,
            body: String,
        ) -> Result<String, oxvif::transport::TransportError> {
            self.bytes
                .store(body.len(), std::sync::atomic::Ordering::Relaxed);
            Ok(self.body.into())
        }
    }
    let request = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let transport = std::sync::Arc::new(Reply {
        body: response,
        bytes: request.clone(),
    });
    let client =
        OnvifClient::new("http://url-user:url-password@host.invalid/onvif?query-token=private")
            .with_credentials("soap-user-private", "soap-password-private")
            .with_transport(transport);
    assert_eq!(
        client.get_hostname().await.unwrap().name.as_deref(),
        Some("private-device-hostname")
    );
    let request_bytes = request.load(std::sync::atomic::Ordering::Relaxed);
    let client =
        OnvifClient::new("http://url-user:url-password@host.invalid/onvif?query-token=private")
            .with_transport(std::sync::Arc::new(PrivateError));
    assert!(client.get_hostname().await.is_err());
    let events = recorder.0.lock().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(
        events[0]["action"],
        "http://www.onvif.org/ver10/device/wsdl/GetHostname"
    );
    assert_eq!(events[0]["request_bytes"], request_bytes.to_string());
    assert_eq!(
        events[0]["response_bytes"],
        format!("Some({})", response.len())
    );
    assert_eq!(events[0]["error_class"], "None");
    assert_eq!(events[1]["error_class"], "Some(Authentication)");
    assert_eq!(events[1]["response_bytes"], "None");
    assert!(
        events
            .iter()
            .all(|event| event["elapsed_ms"].parse::<u64>().is_ok())
    );
    let rendered = format!("{events:?}");
    for secret in [
        "url-user",
        "url-password",
        "host.invalid",
        "query-token",
        "soap-user-private",
        "soap-password-private",
        "private-device-hostname",
        "private-http-error-body",
        "<Envelope",
        "<s:Envelope",
    ] {
        assert!(
            !rendered.contains(secret),
            "trace retained private wire material"
        );
    }
}

/// Every line of library code that can write to a log or to stdout/stderr.
/// Test code, the mock (`src/mock/`, `src/fixtures.rs`) and doc comments are
/// not scanned. The "Logging and privacy" section of LIBRARY_GUIDE.md and
/// LIBRARY_GUIDE_zh.md states what oxvif logs on the strength of this list.
const LOG_SITES: &[(&str, &str)] = &[("src/client/mod.rs", "tracing::trace!(")];

const LOG_NEEDLES: &[&str] = &[
    "tracing::",
    "use tracing",
    "#[instrument",
    "log::",
    "println!",
    "eprintln!",
    "print!",
    "eprint!",
    "dbg!",
];

#[test]
fn library_log_and_print_sites_are_listed() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut found = Vec::new();
    scan_dir(root, &root.join("src"), &mut found);
    found.sort();
    let expected: Vec<(String, String)> = LOG_SITES
        .iter()
        .map(|(file, line)| (file.to_string(), line.to_string()))
        .collect();
    assert_eq!(
        found, expected,
        "library code gained or lost a log or print site: update LOG_SITES and the \
         \"Logging and privacy\" section of LIBRARY_GUIDE.md and LIBRARY_GUIDE_zh.md"
    );
}

fn scan_dir(root: &std::path::Path, dir: &std::path::Path, found: &mut Vec<(String, String)>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    entries.sort();
    for path in entries {
        let relative = path
            .strip_prefix(root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        if path.is_dir() {
            if relative != "src/tests" && relative != "src/mock" {
                scan_dir(root, &path, found);
            }
        } else if relative.ends_with(".rs")
            && relative != "src/fixtures.rs"
            && !relative.ends_with("/tests.rs")
        {
            scan_file(&relative, &std::fs::read_to_string(&path).unwrap(), found);
        }
    }
}

/// Record matching lines, skipping comments and any `#[cfg(test)] mod name { ... }`.
fn scan_file(relative: &str, source: &str, found: &mut Vec<(String, String)>) {
    let mut lines = source.lines().map(str::trim);
    let mut test_attribute = false;
    while let Some(line) = lines.next() {
        if line.starts_with("//") || line.is_empty() {
            continue;
        }
        if line == "#[cfg(test)]" {
            test_attribute = true;
            continue;
        }
        if test_attribute && line.starts_with("#[") {
            continue;
        }
        if std::mem::take(&mut test_attribute) && line.starts_with("mod ") && line.ends_with('{') {
            let mut depth = 1i32;
            for inner in lines.by_ref() {
                depth += inner.matches('{').count() as i32 - inner.matches('}').count() as i32;
                if depth <= 0 {
                    break;
                }
            }
            continue;
        }
        if LOG_NEEDLES.iter().any(|needle| line.contains(needle)) {
            found.push((relative.to_string(), line.to_string()));
        }
    }
}
