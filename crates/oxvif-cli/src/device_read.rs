//! Typed device reads shared by one-shot commands and long-running adapters.
//!
//! A read takes an established session. The caller decides how it obtained the
//! session and how it presents the result: commands turn it into their
//! diagnostic JSON, the HTTP service into its own contract.

use std::sync::Arc;

use oxvif::{
    OnvifError, OnvifSession, SnapshotUri, StreamUri,
    health::{CheckStatus, HealthCheck, HealthReport, snapshot},
    media_workflow::{
        MediaCatalogue, MediaEncoders, MediaService, MediaUri, NativeMediaProfile, StreamRequest,
    },
    session::{OnvifSessionBuilder, ServiceUrlSource},
    transport::Transport,
};

use crate::ExecutionOptions;
use crate::application::{ResolvedTarget, should_sync_clock};

/// Configure a session exactly as every command does.
pub(crate) fn session_builder(
    resolved: &ResolvedTarget,
    options: &ExecutionOptions,
    transport: Arc<dyn Transport>,
) -> OnvifSessionBuilder {
    let mut builder = OnvifSession::builder(&resolved.target)
        .with_transport(transport)
        .with_authentication_mode(options.soap_auth);
    if let (Some(username), Some(password)) = (resolved.username.as_deref(), resolved.password()) {
        builder = builder.with_credentials(username, password);
    }
    if syncs_clock(resolved, options) {
        builder = builder.with_clock_sync();
    }
    builder
}

/// Configure a health check exactly as every command does.
pub(crate) fn health_check(
    resolved: &ResolvedTarget,
    options: &ExecutionOptions,
    transport: Arc<dyn Transport>,
) -> HealthCheck {
    let mut check = HealthCheck::new(&resolved.target).with_authentication_mode(options.soap_auth);
    if let Some(service) = options.media_service {
        check = check.with_media_selection(service);
    }
    if let (Some(username), Some(password)) = (resolved.username.as_deref(), resolved.password()) {
        check = check.with_credentials(username, password);
    }
    check
        .with_transport(transport)
        .with_clock_sync(syncs_clock(resolved, options))
}

fn syncs_clock(resolved: &ResolvedTarget, options: &ExecutionOptions) -> bool {
    should_sync_clock(
        options.clock_sync,
        resolved.password.is_some() && options.soap_auth.uses_ws_security(),
    )
}

/// Check counts of one health report.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct HealthSummary {
    pub(crate) passed: usize,
    pub(crate) warned: usize,
    pub(crate) failed: usize,
    pub(crate) skipped: usize,
}

impl HealthSummary {
    pub(crate) fn of(report: &HealthReport) -> Self {
        let passed = report.count(|status| matches!(status, CheckStatus::Pass));
        let warned = report.count(|status| matches!(status, CheckStatus::Warn(_)));
        let failed = report.count(|status| matches!(status, CheckStatus::Fail(_)));
        Self {
            passed,
            warned,
            failed,
            skipped: report.checks.len() - passed - warned - failed,
        }
    }
}

/// Read profiles from the selected service, or from Media1 when none is selected.
pub(crate) async fn catalogue(
    session: &OnvifSession,
    options: &ExecutionOptions,
) -> Result<MediaCatalogue, OnvifError> {
    if let Some(service) = options.media_service {
        session
            .media_catalogue(service)
            .await
            .map_err(|error| error.cause)
    } else {
        let profiles = session.get_profiles().await?;
        Ok(MediaCatalogue {
            service: MediaService::Media1,
            endpoint_source: ServiceUrlSource::Capabilities,
            profiles: profiles
                .into_iter()
                .map(NativeMediaProfile::Media1)
                .collect(),
            attempts: Vec::new(),
        })
    }
}

/// Read the video encoder configurations that profiles refer to.
pub(crate) async fn encoders(
    session: &OnvifSession,
    options: &ExecutionOptions,
    service: MediaService,
) -> Result<MediaEncoders, OnvifError> {
    if options.media_service.is_some() {
        session.media_video_encoders(service).await
    } else {
        session
            .get_video_encoder_configurations()
            .await
            .map(MediaEncoders::Media1)
    }
}

/// Frame rate limit in the precision of its media service.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub(crate) enum FrameRateLimit {
    Media1(u32),
    Media2(f32),
}

/// Device-reported video configuration of one profile, not a measurement.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct ProfileVideo {
    pub(crate) encoding: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) fps_limit: Option<FrameRateLimit>,
}

/// Find the video configuration bound to one profile.
pub(crate) fn profile_video(
    profile: &NativeMediaProfile,
    encoders: &MediaEncoders,
) -> Option<ProfileVideo> {
    let token = profile.encoder_token()?;
    match encoders {
        MediaEncoders::Media1(configs) => {
            configs
                .iter()
                .find(|config| config.token == token)
                .map(|config| ProfileVideo {
                    encoding: config.encoding.to_string(),
                    width: config.resolution.width,
                    height: config.resolution.height,
                    fps_limit: config
                        .rate_control
                        .as_ref()
                        .map(|rate| FrameRateLimit::Media1(rate.frame_rate_limit)),
                })
        }
        MediaEncoders::Media2(configs) => {
            configs
                .iter()
                .find(|config| config.token == token)
                .map(|config| ProfileVideo {
                    encoding: config.encoding.to_string(),
                    width: config.resolution.width,
                    height: config.resolution.height,
                    fps_limit: config
                        .rate_control
                        .as_ref()
                        .map(|rate| FrameRateLimit::Media2(rate.frame_rate_limit)),
                })
        }
        _ => None,
    }
}

/// Read the RTSP URI of one profile token.
pub(crate) async fn stream_uri(
    session: &OnvifSession,
    options: &ExecutionOptions,
    token: &str,
) -> Result<MediaUri<StreamUri>, OnvifError> {
    if options.media_service.is_none() {
        return session.get_stream_uri(token).await.map(MediaUri::Media1);
    }
    let profile = catalogue(session, options).await?.select(Some(token))?;
    session
        .media_stream_uri(&profile, StreamRequest::Rtsp)
        .await
}

/// Read the snapshot URI of one profile token.
pub(crate) async fn snapshot_uri(
    session: &OnvifSession,
    options: &ExecutionOptions,
    token: &str,
) -> Result<MediaUri<SnapshotUri>, OnvifError> {
    if options.media_service.is_none() {
        return session.get_snapshot_uri(token).await.map(MediaUri::Media1);
    }
    let profile = catalogue(session, options).await?.select(Some(token))?;
    session.media_snapshot_uri(&profile).await
}

/// Download one image, returning its bytes and signature name.
pub(crate) async fn snapshot_image(
    uri: &str,
    resolved: &ResolvedTarget,
    options: &ExecutionOptions,
) -> Result<(Vec<u8>, &'static str), snapshot::SnapshotError> {
    snapshot::fetch(
        uri,
        &resolved.target,
        resolved.username.as_deref().zip(resolved.password()),
        &snapshot::SnapshotOptions {
            timeout: options.timeout,
            ca_certificates: options.ca_certificates.clone(),
        },
    )
    .await
}
