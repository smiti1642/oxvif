//! Stable classification of failed device operations.
//!
//! `AppError` reports every device failure as `DEVICE_CONNECTION_FAILED`. A
//! long-running adapter also needs to know which side has to act, so the typed
//! library error is classified here before it becomes text.

use oxvif::{
    OnvifError,
    health::{
        CheckError,
        snapshot::{SnapshotError, SnapshotErrorKind},
    },
    soap::SoapError,
    transport::TransportError,
};

/// A fault code longer than this is not a code; the device text is cut here.
const MAX_FAULT_CODE_CHARS: usize = 128;

/// Which side of a device operation failed.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[non_exhaustive]
pub enum DeviceFailureReason {
    /// No request was sent: too many are already running.
    Busy,
    /// No request was sent: the device's credential is missing or unreadable.
    CredentialUnavailable,
    /// The camera refused the credentials, or the account lacks the permission.
    AuthRejected,
    /// The camera answered with a SOAP Fault.
    Fault,
    /// The camera answered with something that cannot be used.
    ResponseInvalid,
    /// No usable connection, including a rejected TLS certificate.
    Unreachable,
    /// The camera did not answer within the time limit.
    Timeout,
}

impl DeviceFailureReason {
    /// Stable machine-readable name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Busy => "busy",
            Self::CredentialUnavailable => "credential_unavailable",
            Self::AuthRejected => "device_auth_rejected",
            Self::Fault => "device_fault",
            Self::ResponseInvalid => "device_response_invalid",
            Self::Unreachable => "device_unreachable",
            Self::Timeout => "device_timeout",
        }
    }

    const fn message(self) -> &'static str {
        match self {
            Self::Busy => "Too many device requests are already running.",
            Self::CredentialUnavailable => "The device credential is missing or could not be read.",
            Self::AuthRejected => "The camera rejected the credentials.",
            Self::Fault => "The camera answered with a SOAP Fault.",
            Self::ResponseInvalid => "The camera's answer could not be used.",
            Self::Unreachable => "The camera could not be reached.",
            Self::Timeout => "The camera did not answer in time.",
        }
    }
}

/// SOAP Fault codes as the device spelled them, without its free text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceFaultCode {
    pub code: String,
    pub subcode: Option<String>,
}

/// One failed device operation. Holds no address, credential or response text.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DeviceFailure {
    pub reason: DeviceFailureReason,
    pub fault: Option<DeviceFaultCode>,
    /// Whether the same request may succeed without anyone changing anything.
    pub retryable: bool,
}

impl DeviceFailure {
    pub(crate) const fn new(reason: DeviceFailureReason, retryable: bool) -> Self {
        Self {
            reason,
            fault: None,
            retryable,
        }
    }

    /// Fixed text for the reason; never quotes the device.
    pub const fn message(&self) -> &'static str {
        self.reason.message()
    }
}

impl From<&OnvifError> for DeviceFailure {
    fn from(error: &OnvifError) -> Self {
        use DeviceFailureReason as Reason;
        let reason = match error {
            OnvifError::Transport(TransportError::Deadline) => Reason::Timeout,
            OnvifError::Transport(TransportError::Http(error)) if error.is_timeout() => {
                Reason::Timeout
            }
            OnvifError::Transport(TransportError::HttpStatus {
                status: 401 | 403, ..
            }) => Reason::AuthRejected,
            OnvifError::Transport(
                TransportError::HttpStatus { .. } | TransportError::ResponseTooLarge { .. },
            ) => Reason::ResponseInvalid,
            OnvifError::Transport(_) => Reason::Unreachable,
            // Devices spell a refusal in several ways, so this uses the same
            // predicate as the health check, which does not see the main code.
            // A refusal taken for an ordinary fault would keep sending the
            // password and can lock the account.
            OnvifError::Soap(SoapError::Fault { code, .. })
                if CheckError::from(error).is_auth()
                    || ["NotAuthorized", "FailedAuthentication"]
                        .iter()
                        .any(|refusal| code.ends_with(refusal)) =>
            {
                Reason::AuthRejected
            }
            OnvifError::Soap(SoapError::Fault { .. }) => Reason::Fault,
            _ => Reason::ResponseInvalid,
        };
        Self {
            reason,
            fault: match error {
                OnvifError::Soap(SoapError::Fault { code, subcode, .. }) => Some(DeviceFaultCode {
                    code: bounded(code),
                    subcode: subcode.as_deref().map(bounded),
                }),
                _ => None,
            },
            retryable: crate::retry::is_retryable_onvif_error(error),
        }
    }
}

impl From<&SnapshotError> for DeviceFailure {
    fn from(error: &SnapshotError) -> Self {
        use DeviceFailureReason as Reason;
        let reason = match error.kind() {
            SnapshotErrorKind::Transport => Reason::Unreachable,
            SnapshotErrorKind::Timeout => Reason::Timeout,
            SnapshotErrorKind::HttpStatus(401 | 403)
            | SnapshotErrorKind::AuthenticationChallenge => Reason::AuthRejected,
            _ => Reason::ResponseInvalid,
        };
        Self::new(reason, error.is_retryable())
    }
}

impl From<tokio::time::error::Elapsed> for DeviceFailure {
    fn from(_: tokio::time::error::Elapsed) -> Self {
        Self::new(DeviceFailureReason::Timeout, true)
    }
}

fn bounded(code: &str) -> String {
    code.chars().take(MAX_FAULT_CODE_CHARS).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use oxvif::{
        OnvifClient,
        transport::{HttpTransport, HttpTransportOptions},
    };
    use std::{sync::Arc, time::Duration};
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
    };

    const LIMIT: Duration = Duration::from_millis(400);

    /// Answer every connection with `response`, or accept and stay silent.
    async fn camera(response: Option<String>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/onvif", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let response = response.clone();
                tokio::spawn(async move {
                    let mut request = [0; 8192];
                    let _ = stream.read(&mut request).await;
                    match response {
                        Some(response) => {
                            let _ = stream.write_all(response.as_bytes()).await;
                        }
                        None => std::future::pending().await,
                    }
                });
            }
        });
        url
    }

    fn http(status: &str, body: &str) -> Option<String> {
        Some(format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ))
    }

    fn fault(code: &str, subcode: &str, reason: &str) -> Option<String> {
        http(
            "500 Internal Server Error",
            &format!(
                "<s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\"><s:Body><s:Fault>\
                 <s:Code><s:Value>{code}</s:Value><s:Subcode><s:Value>{subcode}</s:Value></s:Subcode></s:Code>\
                 <s:Reason><s:Text>{reason}</s:Text></s:Reason></s:Fault></s:Body></s:Envelope>"
            ),
        )
    }

    async fn failure(url: &str) -> DeviceFailure {
        failure_within(url, LIMIT).await
    }

    async fn failure_within(url: &str, timeout: Duration) -> DeviceFailure {
        let transport = HttpTransport::from_options(HttpTransportOptions {
            timeout,
            ..HttpTransportOptions::default()
        })
        .unwrap();
        let client = OnvifClient::new(url).with_transport(Arc::new(transport));
        DeviceFailure::from(&client.get_device_info().await.unwrap_err())
    }

    fn codes(code: &str, subcode: &str) -> Option<DeviceFaultCode> {
        Some(DeviceFaultCode {
            code: code.into(),
            subcode: Some(subcode.into()),
        })
    }

    #[tokio::test]
    async fn an_ordinary_fault_keeps_both_codes() {
        let url = camera(fault("s:Receiver", "ter:HardwareFailure-31", "sensor 31")).await;
        assert_eq!(
            failure(&url).await,
            DeviceFailure {
                reason: DeviceFailureReason::Fault,
                fault: codes("s:Receiver", "ter:HardwareFailure-31"),
                retryable: false,
            }
        );
    }

    /// Each row is a spelling of "wrong password" a camera may send.
    #[tokio::test]
    async fn every_spelling_of_a_refusal_is_an_authentication_failure() {
        for (response, fault) in [
            (
                fault("s:Sender", "ter:NotAuthorized", "refused 41"),
                codes("s:Sender", "ter:NotAuthorized"),
            ),
            (
                fault(
                    "s:Client",
                    "wsse:FailedAuthentication",
                    "The security token 42",
                ),
                codes("s:Client", "wsse:FailedAuthentication"),
            ),
            (
                fault("s:Sender-43", "x:Vendor-43", "Sender not Authorized"),
                codes("s:Sender-43", "x:Vendor-43"),
            ),
            // As the main code, which is how WS-Security puts it in SOAP 1.1.
            (
                fault("wsse:FailedAuthentication", "x:Vendor-46", "Zugriff 46"),
                codes("wsse:FailedAuthentication", "x:Vendor-46"),
            ),
            (http("401 Unauthorized", "no realm 44"), None),
            (http("403 Forbidden", "locked 45"), None),
        ] {
            let url = camera(response).await;
            let failure = failure(&url).await;
            assert_eq!(failure.reason.as_str(), "device_auth_rejected", "{fault:?}");
            assert_eq!(failure.fault, fault);
            assert!(!failure.retryable);
        }
    }

    #[tokio::test]
    async fn an_unusable_answer_is_separate_from_no_answer() {
        for (response, retryable) in [
            (http("200 OK", "<html>login-51</html>"), false),
            (http("200 OK", "not xml 52"), false),
            (http("404 Not Found", "gone-53"), false),
            (http("503 Service Unavailable", "warming-54"), true),
        ] {
            let url = camera(response).await;
            let failure = failure(&url).await;
            assert_eq!(failure.reason.as_str(), "device_response_invalid");
            assert_eq!(failure.fault, None);
            assert_eq!(failure.retryable, retryable);
        }

        let closed = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/onvif", closed.local_addr().unwrap());
        drop(closed);
        // Windows retries a refused loopback connection for about two seconds.
        let refused = failure_within(&url, Duration::from_secs(10)).await;
        assert_eq!(refused.reason.as_str(), "device_unreachable");
    }

    #[tokio::test]
    async fn silence_is_a_timeout_from_either_deadline() {
        let url = camera(None).await;
        let inner = failure(&url).await;
        assert_eq!(inner.reason.as_str(), "device_timeout");
        assert!(inner.retryable);
        let outer = tokio::time::timeout(LIMIT, std::future::pending::<()>())
            .await
            .unwrap_err();
        assert_eq!(
            DeviceFailure::from(outer),
            DeviceFailure::new(DeviceFailureReason::Timeout, true)
        );
    }

    #[tokio::test]
    async fn snapshot_failures_use_the_same_reasons() {
        for (response, reason) in [
            (http("401 Unauthorized", ""), "device_auth_rejected"),
            (http("404 Not Found", ""), "device_response_invalid"),
            (http("200 OK", "not an image 61"), "device_response_invalid"),
            (None, "device_timeout"),
        ] {
            let url = camera(response).await;
            let error = oxvif::health::snapshot::fetch(
                &url,
                &url,
                Some(("viewer", "secret-61")),
                &oxvif::health::snapshot::SnapshotOptions {
                    timeout: LIMIT,
                    ..Default::default()
                },
            )
            .await
            .unwrap_err();
            assert_eq!(DeviceFailure::from(&error).reason.as_str(), reason);
        }
    }

    #[test]
    fn messages_are_fixed_and_a_long_fault_code_is_cut() {
        let failure = DeviceFailure::from(&OnvifError::Soap(SoapError::Fault {
            code: "c".repeat(500),
            reason: "rtsp://viewer:secret-71@192.0.2.7/".into(),
            subcode: None,
            detail: Some("secret-72".into()),
        }));
        assert_eq!(failure.message(), "The camera answered with a SOAP Fault.");
        assert_eq!(failure.fault.as_ref().unwrap().code.len(), 128);
        assert!(!format!("{failure:?}").contains("secret-7"));
    }
}
