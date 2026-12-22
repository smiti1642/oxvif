//! Response bodies of the HTTP contract.
//!
//! These types are separate from the library's own structs on purpose: a field
//! that oxvif renames must not rename a field of `/v1`. The OpenAPI document in
//! `schema/` describes them, and the service tests compare the two. An absent
//! value is omitted, never `null`, because generated clients differ on `null`.

use axum::http::StatusCode;
use oxvif::{
    Capabilities,
    health::{CheckResult, CheckStatus, HealthReport},
    media_workflow::{MediaCatalogue, MediaEncoders, MediaService},
};
use serde::Serialize;

use crate::{
    AppError, DeviceFailure, DeviceFailureReason, DeviceView, ErrorCode,
    device_read::{FrameRateLimit, HealthSummary, ProfileVideo, profile_video},
};

/// A successful result and the warnings that go with it.
#[derive(Debug)]
pub(super) struct Answer<T> {
    pub(super) data: T,
    pub(super) warnings: Vec<Warning>,
}

#[derive(Debug, Serialize)]
pub(super) struct Success<T> {
    pub(super) ok: bool,
    pub(super) data: T,
    pub(super) warnings: Vec<Warning>,
    pub(super) meta: Meta,
}

#[derive(Debug, Serialize)]
pub(super) struct ErrorResponse {
    pub(super) ok: bool,
    pub(super) error: ErrorDetail,
    pub(super) meta: Meta,
}

#[derive(Debug, Serialize)]
pub(super) struct Meta {
    pub(super) request_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) device_id: Option<String>,
    pub(super) elapsed_ms: u64,
}

#[derive(Debug, Serialize)]
pub(super) struct Warning {
    pub(super) code: &'static str,
    pub(super) message: String,
}

#[derive(Debug, Serialize)]
pub(super) struct ErrorDetail {
    pub(super) code: &'static str,
    pub(super) message: String,
    pub(super) retryable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) reason: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(super) fault: Option<Fault>,
}

#[derive(Debug, Serialize)]
pub(super) struct Fault {
    code: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    subcode: Option<String>,
}

/// Everything that can stop a request from succeeding.
#[derive(Debug)]
pub(super) enum Failure {
    InvalidArgument(String),
    Unauthorized,
    HostNotAllowed,
    NotFound,
    MethodNotAllowed,
    DeviceNotFound,
    GroupNotFound,
    ViewNotFound,
    ProfileNotFound,
    DigitalInputNotFound,
    Device(DeviceFailure),
    /// The service itself failed; the code says which part.
    Service(ErrorCode),
}

impl From<DeviceFailure> for Failure {
    fn from(failure: DeviceFailure) -> Self {
        Self::Device(failure)
    }
}

impl From<oxvif::OnvifError> for Failure {
    fn from(error: oxvif::OnvifError) -> Self {
        Self::Device(DeviceFailure::from(&error))
    }
}

impl From<AppError> for Failure {
    /// Keeps the code only: an application message can hold a local path.
    fn from(error: AppError) -> Self {
        match error.code {
            ErrorCode::DeviceNotFound => Self::DeviceNotFound,
            ErrorCode::CredentialUnavailable => {
                DeviceFailure::new(DeviceFailureReason::CredentialUnavailable, error.retryable)
                    .into()
            }
            code => Self::Service(code),
        }
    }
}

impl Failure {
    pub(super) fn busy() -> Self {
        DeviceFailure::new(DeviceFailureReason::Busy, true).into()
    }

    pub(super) fn auth_rejected() -> Self {
        DeviceFailure::new(DeviceFailureReason::AuthRejected, false).into()
    }

    pub(super) fn is_auth_rejected(&self) -> bool {
        self.device_reason() == Some(DeviceFailureReason::AuthRejected)
    }

    fn device_reason(&self) -> Option<DeviceFailureReason> {
        match self {
            Self::Device(failure) => Some(failure.reason),
            _ => None,
        }
    }

    pub(super) fn reason(&self) -> Option<&'static str> {
        self.device_reason().map(DeviceFailureReason::as_str)
    }

    /// A camera failure is never 401 or 403: the caller would look for the
    /// mistake in its own service token.
    pub(super) fn status(&self) -> StatusCode {
        use DeviceFailureReason as Reason;
        match self {
            Self::InvalidArgument(_) => StatusCode::BAD_REQUEST,
            Self::Unauthorized => StatusCode::UNAUTHORIZED,
            Self::HostNotAllowed => StatusCode::MISDIRECTED_REQUEST,
            Self::NotFound
            | Self::DeviceNotFound
            | Self::GroupNotFound
            | Self::ViewNotFound
            | Self::ProfileNotFound
            | Self::DigitalInputNotFound => StatusCode::NOT_FOUND,
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::Service(_) => StatusCode::INTERNAL_SERVER_ERROR,
            Self::Device(failure) => match failure.reason {
                Reason::Busy | Reason::CredentialUnavailable => StatusCode::SERVICE_UNAVAILABLE,
                Reason::Timeout => StatusCode::GATEWAY_TIMEOUT,
                Reason::AuthRejected
                | Reason::Fault
                | Reason::ResponseInvalid
                | Reason::Unreachable => StatusCode::BAD_GATEWAY,
            },
        }
    }

    pub(super) fn detail(self) -> ErrorDetail {
        let reason = self.reason();
        let (code, message, retryable, fault) = match self {
            Self::InvalidArgument(message) => ("INVALID_ARGUMENT", message, false, None),
            Self::Unauthorized => (
                "UNAUTHORIZED",
                "Send the service token as `Authorization: Bearer TOKEN`.".to_owned(),
                false,
                None,
            ),
            Self::HostNotAllowed => (
                "HOST_NOT_ALLOWED",
                "The Host header does not name this service.".to_owned(),
                false,
                None,
            ),
            Self::NotFound => (
                "NOT_FOUND",
                "There is no such endpoint.".to_owned(),
                false,
                None,
            ),
            Self::MethodNotAllowed => (
                "METHOD_NOT_ALLOWED",
                "The endpoint does not accept this method.".to_owned(),
                false,
                None,
            ),
            Self::DeviceNotFound => (
                "DEVICE_NOT_FOUND",
                "No device is registered under this ID.".to_owned(),
                false,
                None,
            ),
            Self::GroupNotFound => (
                "GROUP_NOT_FOUND",
                "There is no Group with this ID.".to_owned(),
                false,
                None,
            ),
            Self::ViewNotFound => (
                "VIEW_NOT_FOUND",
                "There is no View with this ID.".to_owned(),
                false,
                None,
            ),
            Self::ProfileNotFound => (
                "PROFILE_NOT_FOUND",
                "The device has no media profile with this token.".to_owned(),
                false,
                None,
            ),
            Self::DigitalInputNotFound => (
                "DIGITAL_INPUT_NOT_FOUND",
                "The device has no digital input with this token.".to_owned(),
                false,
                None,
            ),
            Self::Service(code) => (
                code.as_str(),
                "The service could not complete the request.".to_owned(),
                false,
                None,
            ),
            Self::Device(failure) => (
                match failure.reason {
                    DeviceFailureReason::Busy => "SERVICE_BUSY",
                    DeviceFailureReason::CredentialUnavailable => "CREDENTIAL_UNAVAILABLE",
                    _ => "DEVICE_CONNECTION_FAILED",
                },
                failure.message().to_owned(),
                failure.retryable,
                failure.fault.map(|fault| Fault {
                    code: fault.code,
                    subcode: fault.subcode,
                }),
            ),
        };
        ErrorDetail {
            code,
            message,
            retryable,
            reason,
            fault,
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct Liveness {
    pub(super) status: &'static str,
}

/// One registered device. Deliberately has no username or credential source.
#[derive(Debug, Serialize)]
pub(super) struct Device {
    id: String,
    name: String,
    target: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    manufacturer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    firmware_version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    serial_number: Option<String>,
    has_credentials: bool,
    tags: Vec<String>,
}

impl Device {
    pub(super) fn new(view: DeviceView, has_credentials: bool) -> Self {
        Self {
            id: view.id,
            name: view.name,
            target: without_userinfo(&view.target),
            manufacturer: view.manufacturer,
            model: view.model,
            firmware_version: view.firmware_version,
            serial_number: view.serial_number,
            has_credentials,
            tags: view.tags,
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct DeviceList {
    pub(super) devices: Vec<Device>,
}

#[derive(Debug, Serialize)]
pub(super) struct DeviceInformation {
    manufacturer: String,
    model: String,
    firmware_version: String,
    serial_number: String,
    hardware_id: String,
}

impl From<oxvif::DeviceInfo> for DeviceInformation {
    fn from(info: oxvif::DeviceInfo) -> Self {
        Self {
            manufacturer: info.manufacturer,
            model: info.model,
            firmware_version: info.firmware_version,
            serial_number: info.serial_number,
            hardware_id: info.hardware_id,
        }
    }
}

/// Services the device advertises, and the few abilities a client chooses by.
#[derive(Debug, Serialize)]
pub(super) struct DeviceCapabilities {
    services: ServiceSupport,
    pull_point_events: bool,
    rtsp_over_tcp: bool,
    rtp_multicast: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    max_profiles: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    digital_inputs: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    relay_outputs: Option<u32>,
}

#[derive(Debug, Serialize)]
struct ServiceSupport {
    media1: bool,
    media2: bool,
    events: bool,
    ptz: bool,
    imaging: bool,
    analytics: bool,
    device_io: bool,
    recording: bool,
    search: bool,
    replay: bool,
}

impl From<&Capabilities> for DeviceCapabilities {
    fn from(capabilities: &Capabilities) -> Self {
        Self {
            services: ServiceSupport {
                media1: capabilities.media.url.is_some(),
                media2: capabilities.media2.url.is_some(),
                events: capabilities.events.url.is_some(),
                ptz: capabilities.ptz.url.is_some(),
                imaging: capabilities.imaging.url.is_some(),
                analytics: capabilities.analytics.url.is_some(),
                device_io: capabilities.device_io.url.is_some(),
                recording: capabilities.recording.url.is_some(),
                search: capabilities.search.url.is_some(),
                replay: capabilities.replay.url.is_some(),
            },
            pull_point_events: capabilities.events.ws_pull_point,
            rtsp_over_tcp: capabilities.media.streaming.rtp_rtsp_tcp,
            rtp_multicast: capabilities.media.streaming.rtp_multicast,
            max_profiles: capabilities.media.max_profiles,
            digital_inputs: capabilities.device.io.input_connectors,
            relay_outputs: capabilities.device.io.relay_outputs,
        }
    }
}

pub(super) const fn service_name(service: MediaService) -> &'static str {
    match service {
        MediaService::Media1 => "media1",
        MediaService::Media2 => "media2",
    }
}

#[derive(Debug, Serialize)]
pub(super) struct MediaProfileList {
    media_service: &'static str,
    profiles: Vec<MediaProfile>,
}

#[derive(Debug, Serialize)]
struct MediaProfile {
    token: String,
    name: String,
    /// Which lens or channel the profile belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    video_source_token: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    video: Option<VideoSettings>,
}

/// What the device is configured to send; not a measurement.
#[derive(Debug, Serialize)]
struct VideoSettings {
    encoding: String,
    width: u32,
    height: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    fps_limit: Option<f64>,
}

impl From<ProfileVideo> for VideoSettings {
    fn from(video: ProfileVideo) -> Self {
        Self {
            encoding: video.encoding,
            width: video.width,
            height: video.height,
            fps_limit: video.fps_limit.and_then(|limit| match limit {
                FrameRateLimit::Media1(fps) => Some(f64::from(fps)),
                // Through the shortest decimal form: a plain cast turns the
                // 29.97 that the device sent into 29.969999313354492.
                // JSON has no NaN; it would be written as `null`.
                FrameRateLimit::Media2(fps) => fps
                    .to_string()
                    .parse()
                    .ok()
                    .filter(|fps: &f64| fps.is_finite()),
            }),
        }
    }
}

impl MediaProfileList {
    pub(super) fn new(catalogue: &MediaCatalogue, encoders: Option<&MediaEncoders>) -> Self {
        Self {
            media_service: service_name(catalogue.service),
            profiles: catalogue
                .profiles
                .iter()
                .map(|profile| MediaProfile {
                    token: profile.token().to_owned(),
                    name: profile.name().to_owned(),
                    video_source_token: profile.source_token().map(str::to_owned),
                    video: encoders
                        .and_then(|encoders| profile_video(profile, encoders))
                        .map(Into::into),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct StreamUri {
    pub(super) uri: String,
    pub(super) profile: String,
    pub(super) media_service: &'static str,
}

#[derive(Debug, Serialize)]
pub(super) struct DeviceHealth {
    healthy: bool,
    summary: HealthCounts,
    checks: Vec<HealthCheck>,
}

#[derive(Debug, Serialize)]
struct HealthCounts {
    passed: usize,
    warned: usize,
    failed: usize,
    skipped: usize,
}

#[derive(Debug, Serialize)]
struct HealthCheck {
    id: String,
    category: String,
    status: &'static str,
    detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    elapsed_ms: Option<u64>,
}

impl From<HealthReport> for DeviceHealth {
    fn from(report: HealthReport) -> Self {
        let summary = HealthSummary::of(&report);
        Self {
            healthy: report.ok(),
            summary: HealthCounts {
                passed: summary.passed,
                warned: summary.warned,
                failed: summary.failed,
                skipped: summary.skipped,
            },
            checks: report.checks.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<CheckResult> for HealthCheck {
    fn from(check: CheckResult) -> Self {
        let (status, note) = match &check.status {
            CheckStatus::Pass => ("pass", None),
            CheckStatus::Warn(note) => ("warn", Some(note)),
            CheckStatus::Fail(note) => ("fail", Some(note)),
            CheckStatus::Skip(note) => ("skip", Some(note)),
        };
        let detail = match note {
            Some(note) if check.detail.is_empty() => note,
            _ => &check.detail,
        };
        Self {
            status,
            detail: without_userinfo(detail),
            category: check.category.label().to_ascii_lowercase(),
            id: check.id,
            elapsed_ms: check
                .elapsed
                .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX)),
        }
    }
}

/// Remove `user:password@` from every URL inside a text.
///
/// Works on text rather than on a parsed URL: cameras return URIs that no URL
/// parser accepts, and a health detail can hold one in the middle of a sentence.
pub(super) fn without_userinfo(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(scheme) = rest.find("://") {
        let (before, after) = rest.split_at(scheme + 3);
        clean.push_str(before);
        let authority = after
            .find(|c: char| {
                matches!(c, '/' | '?' | '#' | '"' | '\'' | '<' | '>') || c.is_whitespace()
            })
            .unwrap_or(after.len());
        // A password may itself hold a raw `/` or `?`, so an `@` after the
        // authority still counts while no other delimiter ended the URL.
        let end = after
            .find(|c: char| matches!(c, '"' | '\'' | '<' | '>') || c.is_whitespace())
            .unwrap_or(after.len());
        let userinfo = match after[..authority].rfind('@') {
            Some(at) => at + 1,
            None if after[..authority].contains(':') => {
                raw_password_end(&after[..end], authority).unwrap_or(0)
            }
            None => 0,
        };
        rest = &after[userinfo..];
    }
    clean.push_str(rest);
    clean
}

/// End of `user:pa/ss@` when what looks like a port is not a number.
fn raw_password_end(url: &str, authority: usize) -> Option<usize> {
    let port = url[..authority].rsplit(':').next()?;
    if port.bytes().all(|byte| byte.is_ascii_digit()) || url.starts_with('[') {
        return None;
    }
    url.find('@').map(|at| at + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_login_survives_in_a_uri_or_a_sentence() {
        for (text, clean) in [
            ("rtsp://viewer:pw-81@192.0.2.1/a", "rtsp://192.0.2.1/a"),
            ("rtsp://viewer@192.0.2.1/a", "rtsp://192.0.2.1/a"),
            ("rtsp://v:p@81@192.0.2.1:554/a", "rtsp://192.0.2.1:554/a"),
            ("rtsp://v:p/w?81@192.0.2.1/a", "rtsp://192.0.2.1/a"),
            (
                "tried rtsp://a:b@192.0.2.1/x and http://c:d@192.0.2.2/y",
                "tried rtsp://192.0.2.1/x and http://192.0.2.2/y",
            ),
            // Nothing to remove.
            (
                "rtsp://192.0.2.1:554/a?user=x@y",
                "rtsp://192.0.2.1:554/a?user=x@y",
            ),
            (
                "rtsp://[2001:db8::1]:554/a@b",
                "rtsp://[2001:db8::1]:554/a@b",
            ),
            ("contact ops@example.org", "contact ops@example.org"),
        ] {
            assert_eq!(without_userinfo(text), clean);
        }
    }

    #[test]
    fn a_camera_refusal_never_looks_like_a_wrong_service_token() {
        for reason in [
            DeviceFailureReason::Busy,
            DeviceFailureReason::CredentialUnavailable,
            DeviceFailureReason::AuthRejected,
            DeviceFailureReason::Fault,
            DeviceFailureReason::ResponseInvalid,
            DeviceFailureReason::Unreachable,
            DeviceFailureReason::Timeout,
        ] {
            let failure = Failure::from(DeviceFailure::new(reason, false));
            assert!(failure.status().is_server_error(), "{reason:?}");
            assert_eq!(failure.detail().reason, Some(reason.as_str()));
        }
    }

    #[test]
    fn frame_rates_keep_the_digits_the_device_sent() {
        let settings = |fps_limit| {
            VideoSettings::from(ProfileVideo {
                encoding: "H265".into(),
                width: 1,
                height: 1,
                fps_limit,
            })
            .fps_limit
        };
        assert_eq!(settings(Some(FrameRateLimit::Media2(29.97))), Some(29.97));
        assert_eq!(settings(Some(FrameRateLimit::Media1(25))), Some(25.0));
        assert_eq!(settings(Some(FrameRateLimit::Media2(f32::NAN))), None);
        assert_eq!(settings(None), None);
    }
}
