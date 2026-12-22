//! What a client sent, for tests that check it (`feature = "mock-server"`).

use std::{collections::VecDeque, sync::Mutex};

use quick_xml::{Reader, events::Event};

use crate::redact::scrub_url_userinfo;

const MAX_REQUESTS: usize = 1000;
const MAX_BYTES: usize = 8 * 1024 * 1024;

/// One SOAP request as the mock received it. Requests are kept only by a server
/// built with `MockServer::builder().record_requests(true)`.
#[derive(Clone, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub struct RecordedRequest {
    /// SOAP action URI.
    pub action: String,
    /// Path of the HTTP request.
    pub path: String,
    /// The SOAP envelope. The text of every `Password` and `Nonce` element is
    /// `[masked]`, and URLs have no user name and password. Empty if the body was
    /// not well-formed XML.
    pub body: String,
}

/// The requests a mock kept, oldest first.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
#[non_exhaustive]
pub struct RecordedRequests {
    pub requests: Vec<RecordedRequest>,
    /// Older requests that are gone because the log was full.
    pub dropped: u64,
}

#[derive(Default)]
pub(super) struct RequestLog(Mutex<Entries>);

#[derive(Default)]
struct Entries {
    requests: VecDeque<RecordedRequest>,
    bytes: usize,
    dropped: u64,
}

impl RequestLog {
    pub(super) fn record(&self, action: &str, path: &str, body: &str) {
        let request = RecordedRequest {
            action: action.to_owned(),
            path: path.to_owned(),
            body: masked(body).map_or_else(String::new, |body| scrub_url_userinfo(&body)),
        };
        let mut entries = self.0.lock().unwrap();
        entries.bytes += request.body.len();
        entries.requests.push_back(request);
        while entries.requests.len() > MAX_REQUESTS || entries.bytes > MAX_BYTES {
            let Some(oldest) = entries.requests.pop_front() else {
                break;
            };
            entries.bytes -= oldest.body.len();
            entries.dropped += 1;
        }
    }

    pub(super) fn snapshot(&self) -> RecordedRequests {
        let entries = self.0.lock().unwrap();
        RecordedRequests {
            requests: entries.requests.iter().cloned().collect(),
            dropped: entries.dropped,
        }
    }

    pub(super) fn clear(&self) {
        *self.0.lock().unwrap() = Entries::default();
    }
}

/// Blank secrets whatever namespace prefix the client uses. The recorders in
/// `redact` match the prefixes that oxvif writes, which is not enough here.
fn masked(body: &str) -> Option<String> {
    let mut reader = Reader::from_str(body);
    let mut output = String::with_capacity(body.len());
    let mut copied = 0;
    loop {
        match reader.read_event().ok()? {
            Event::Start(element)
                if matches!(element.local_name().as_ref(), "Password" | "Nonce") =>
            {
                let text = reader.read_to_end(element.name()).ok()?;
                output.push_str(body.get(copied..usize::try_from(text.start).ok()?)?);
                output.push_str("[masked]");
                copied = usize::try_from(text.end).ok()?;
            }
            Event::Eof => break,
            _ => {}
        }
    }
    output.push_str(body.get(copied..)?);
    Some(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_are_masked_for_any_prefix_and_the_rest_is_kept() {
        let body = concat!(
            "<?xml version=\"1.0\"?><E xmlns:q='urn:q'><q:Username>admin-31</q:Username>",
            "<q:Password Type='digest'>c2VjcmV0LTMy</q:Password><Nonce>bm9uY2UtMzM=</Nonce>",
            "<Password><![CDATA[secret-34</Password>]]></Password><Password/>",
            "<!-- <Password> --><Uri>rtsp://u:secret-35@192.0.2.1/a?b=1&amp;c</Uri></E>",
        );
        assert_eq!(
            masked(body).map(|body| scrub_url_userinfo(&body)).unwrap(),
            concat!(
                "<?xml version=\"1.0\"?><E xmlns:q='urn:q'><q:Username>admin-31</q:Username>",
                "<q:Password Type='digest'>[masked]</q:Password><Nonce>[masked]</Nonce>",
                "<Password>[masked]</Password><Password/>",
                "<!-- <Password> --><Uri>rtsp://192.0.2.1/a?b=1&amp;c</Uri></E>",
            )
        );
        for broken in ["<E><Password>secret-36", "<E><Password>secret-37</E>"] {
            assert_eq!(masked(broken), None, "{broken}");
        }
    }

    #[test]
    fn a_full_log_forgets_the_oldest_and_says_so() {
        let log = RequestLog::default();
        for number in 0..MAX_REQUESTS + 3 {
            log.record(&number.to_string(), "/onvif/device", "<E/>");
        }
        let kept = log.snapshot();
        assert_eq!((kept.requests.len(), kept.dropped), (MAX_REQUESTS, 3));
        assert_eq!(kept.requests[0].action, "3");

        log.clear();
        assert_eq!(log.snapshot(), RecordedRequests::default());
        let large = format!("<E>{}</E>", "x".repeat(MAX_BYTES / 2));
        for action in ["a", "b", "c"] {
            log.record(action, "/", &large);
        }
        let kept = log.snapshot();
        assert_eq!((kept.requests.len(), kept.dropped), (1, 2));
        assert_eq!(kept.requests[0].action, "c");
    }
}
