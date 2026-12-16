//! Every token-taking mock operation, asked twice with two different tokens.
//!
//! ## Why this exists
//!
//! `docs/done/mock-audit-2026-07.md` §8.2, and the companion to
//! `tests/mock_roundtrip.rs`. That table asks *did my write land?*; this one asks
//! **did the token I sent select the answer I got back?**
//!
//! Media1/Media2 SetSynchronizationPoint have no returned per-token value.
//! Their selector rows are asserted in `tests/mock_media_sync.rs`: two known
//! identities, unknown/trimmed/double-escaped selectors, scoped-field rejection
//! and unchanged snapshots. Equal empty receipts are not token-blind getters.
//!
//! They catch different bugs. A handler can persist state perfectly and still
//! answer for the wrong channel — which is the failure `CLAUDE.md`'s
//! multi-sensor rule is about, and the one that is silent by construction:
//!
//! > A device answering a token-less request is not obliged to say so — it
//! > answers for its *default* channel, and on a single-sensor camera the
//! > result is indistinguishable from correct.
//!
//! Measured on a real two-sensor device (2026-07-28): a token-less
//! `GetVideoEncoderConfigurationOptions` returned lens 0's list, which a caller
//! would then display for lens 1, whose real maximum is half as wide.
//!
//! ## How a row works
//!
//! Each row names **two tokens the fixture deliberately disagrees on** and a
//! probe that reduces the answer to a comparable fingerprint. Then:
//!
//! - [`Expect::Discriminates`] — the two fingerprints must **differ**.
//! - [`Expect::Blind`] — a declared static fixture (audit §5). The two
//!   fingerprints must be **identical**, and the row cites why.
//!
//! Both arms are asserted. Wire a `Blind` row to the state and this test goes
//! red telling you to move it, so the list cannot quietly become a blind spot —
//! the same contract as the round-trip table.
//!
//! A fingerprint includes the *error* when a call fails, because refusing one
//! token and answering the other is itself discrimination — `imaging`'s focus
//! operations on the fixed lens are exactly that.
#![cfg(feature = "mock-server")]

use std::future::Future;
use std::pin::Pin;

use oxvif::OnvifClient;
use oxvif::mock::MockServer;

// ── Expectation ──────────────────────────────────────────────────────────────

#[derive(Clone, Copy)]
enum Expect {
    /// Two tokens, two answers.
    Discriminates,
    /// A declared static fixture — one answer for every token. The `&str` is
    /// the audit section that says so.
    Blind(&'static str),
}

impl Expect {
    fn label(self) -> String {
        match self {
            Expect::Discriminates => "Discriminates".into(),
            Expect::Blind(why) => format!("Blind ({why})"),
        }
    }
}

/// Reduce a client result to a comparable string. `Err` is kept, not unwrapped:
/// answering one token and refusing the other *is* discrimination.
fn fingerprint<T: std::fmt::Debug, E: std::fmt::Display>(r: Result<T, E>) -> String {
    match r {
        Ok(v) => format!("{v:?}"),
        Err(e) => format!("ERR {e}"),
    }
}

// ── One device per row ───────────────────────────────────────────────────────

struct Dev {
    server: MockServer,
    client: OnvifClient,
}

impl Dev {
    async fn new() -> Self {
        let server = MockServer::start().await.expect("mock server starts");
        let client = OnvifClient::new(server.device_url());
        Self { server, client }
    }

    fn url(&self, service: &str) -> String {
        format!("{}/onvif/{service}", self.server.base_url())
    }
}

// ── The table ────────────────────────────────────────────────────────────────

type Probe = for<'a> fn(&'a Dev, &'a str) -> Pin<Box<dyn Future<Output = String> + 'a>>;

struct Row {
    name: &'static str,
    expect: Expect,
    tokens: (&'static str, &'static str),
    probe: Probe,
}

/// `name => expectation, (token_a, token_b), async fn;`
macro_rules! rows {
    ($($name:literal => $expect:expr, $tokens:expr, $f:ident;)*) => {
        &[$(Row {
            name: $name,
            expect: $expect,
            tokens: $tokens,
            probe: {
                fn wrap<'a>(d: &'a Dev, t: &'a str)
                    -> Pin<Box<dyn Future<Output = String> + 'a>> { Box::pin($f(d, t)) }
                wrap
            },
        }),*]
    };
}

const ROWS: &[Row] = rows![
    // ── Media1 — per (sensor, stream) channel ───────────────────────────────
    "media1/encoder-options"      => Expect::Discriminates, ("VEC_1", "VEC_3"), m1_encoder_options;
    "media1/encoder-config"       => Expect::Discriminates, ("VEC_1", "VEC_3"), m1_encoder_config;
    "media1/source-options"       => Expect::Discriminates, ("VSC_1", "VSC_2"), m1_source_options;
    "media1/source-config"        => Expect::Discriminates, ("VSC_1", "VSC_2"), m1_source_config;
    "media1/profile"              => Expect::Discriminates, ("Profile_1", "Profile_3"), m1_profile;
    "media1/osds"                 => Expect::Discriminates, ("VSC_1", "VSC_2"), m1_osds;
    "media1/stream-uri"           => Expect::Blind("audit §5 — one canned RTSP URL"), ("Profile_1", "Profile_3"), m1_stream_uri;
    "media1/snapshot-uri"         => Expect::Blind("audit §5 — one canned URL"), ("Profile_1", "Profile_3"), m1_snapshot_uri;
    "media1/osd-options"          => Expect::Blind("audit §5 — static"), ("VSC_1", "VSC_2"), m1_osd_options;
    "media1/compatible-encoders"  => Expect::Blind("R35 — the whole catalogue, as Media2 answers"), ("Profile_1", "Profile_3"), m1_compatible_encoders;
    "media1/audio-source-config"  => Expect::Discriminates, ("ASC_1", "ASC_2"), m1_audio_source_config;
    "media1/audio-output-config"  => Expect::Discriminates, ("AOC_1", "AOC_2"), m1_audio_output_config;
    "media1/audio-decoder-config" => Expect::Discriminates, ("ADC_1", "ADC_2"), m1_audio_decoder_config;
    "media1/compatible-audio-sources"  => Expect::Blind("R35 — the whole catalogue for any existing profile"), ("Profile_1", "Profile_3"), m1_compatible_audio_sources;
    "media1/compatible-audio-outputs"  => Expect::Blind("R35 — the whole catalogue for any existing profile"), ("Profile_1", "Profile_3"), m1_compatible_audio_outputs;
    "media1/compatible-audio-decoders" => Expect::Blind("R35 — the whole catalogue for any existing profile"), ("Profile_1", "Profile_3"), m1_compatible_audio_decoders;
    "media1/audio-source-options"  => Expect::Blind("R35 — device-wide options"), ("ASC_1", "ASC_2"), m1_audio_source_options;
    "media1/audio-output-options"  => Expect::Blind("R35 — device-wide options"), ("AOC_1", "AOC_2"), m1_audio_output_options;
    "media1/audio-decoder-options" => Expect::Blind("R35 — device-wide options"), ("ADC_1", "ADC_2"), m1_audio_decoder_options;
    "media2/audio-source-options"  => Expect::Blind("R35 — device-wide options"), ("ASC_1", "ASC_2"), m2_audio_source_options;
    "media2/audio-output-options"  => Expect::Blind("R35 — device-wide options"), ("AOC_1", "AOC_2"), m2_audio_output_options;
    "media2/audio-decoder-options" => Expect::Blind("R35 — device-wide options"), ("ADC_1", "ADC_2"), m2_audio_decoder_options;
    "analytics/rules"             => Expect::Discriminates, ("VAC_1", "VAC_2"), analytics_rules;
    "analytics/modules"           => Expect::Discriminates, ("VAC_1", "VAC_2"), analytics_modules;
    "analytics/supported-rules"   => Expect::Blind("R35 — one engine serves every configuration"), ("VAC_1", "VAC_2"), analytics_supported_rules;
    "analytics/supported-modules" => Expect::Blind("R35 — one engine serves every configuration"), ("VAC_1", "VAC_2"), analytics_supported_modules;

    // ── Media2 ──────────────────────────────────────────────────────────────
    "media2/profile-selection"    => Expect::Discriminates, ("Profile_1", "Profile_3"), m2_profile_selection;
    "media2/encoder-options"      => Expect::Discriminates, ("VEC_1", "VEC_3"), m2_encoder_options;
    "media2/encoder-config"       => Expect::Discriminates, ("VEC_1", "VEC_3"), m2_encoder_config;
    "media2/source-options"       => Expect::Discriminates, ("VSC_1", "VSC_2"), m2_source_options;
    "media2/encoder-instances"    => Expect::Discriminates, ("VSC_1", "VSC_2"), m2_encoder_instances;
    "media2/stream-uri"           => Expect::Blind("audit §5 — one canned URL"), ("Profile_1", "Profile_3"), m2_stream_uri;
    "media2/video-source-modes"   => Expect::Blind("audit §5 — static"), ("VS_1", "VS_2"), m2_video_source_modes;
    "media2/metadata-config"      => Expect::Discriminates, ("MetaConf_1", "MetaConf_2"), m2_metadata_config;
    "media2/metadata-options"     => Expect::Discriminates, ("MetaConf_1", "MetaConf_2"), m2_metadata_options;

    // ── Audio — one catalogue, addressed by configuration token ─────────────
    // All three answered a single fixture regardless of the token until the
    // audio family was wired, and none of them had a row: the table only ever
    // covered what someone remembered to list.
    "media1/audio-encoder-config" => Expect::Discriminates, ("AEC_1", "AEC_2"), m1_audio_encoder_config;
    "media1/audio-encoder-options" => Expect::Discriminates, ("AEC_1", "AEC_2"), m1_audio_encoder_options;
    "media2/audio-encoder-options" => Expect::Discriminates, ("AEC_1", "AEC_2"), m2_audio_encoder_options;

    // ── Imaging — per physical lens ─────────────────────────────────────────
    "imaging/settings"            => Expect::Discriminates, ("VS_1", "VS_2"), img_settings;
    "imaging/options"             => Expect::Discriminates, ("VS_1", "VS_2"), img_options;
    "imaging/status"              => Expect::Discriminates, ("VS_1", "VS_2"), img_status;
    "imaging/move-options"        => Expect::Discriminates, ("VS_1", "VS_2"), img_move_options;

    // ── PTZ — per head ──────────────────────────────────────────────────────
    "ptz/status"                  => Expect::Discriminates, ("Profile_1", "Profile_3"), ptz_status;
    "ptz/presets"                 => Expect::Discriminates, ("Profile_1", "Profile_3"), ptz_presets;
    // `Profile_2` was the second token here until PTZ state was keyed by node.
    // It is the sub stream of `Profile_1`'s lens and therefore the same head, so
    // it now answers identically — a row that would have gone quietly Blind.
    "ptz/preset-tours"            => Expect::Discriminates, ("Profile_1", "Profile_3"), ptz_preset_tours;
    "ptz/preset-tour-options"     => Expect::Discriminates, ("Profile_1", "Profile_3"), ptz_preset_tour_options;
    "ptz/compatible-configs"      => Expect::Discriminates, ("Profile_1", "Profile_3"), ptz_compatible_configs;
    // These three take a *node* or *configuration* token, not a profile token,
    // and had no row at all while their handlers were string literals — the
    // table only ever covered what someone remembered to list.
    "ptz/node"                    => Expect::Discriminates, ("PTZNode_1", "PTZNode_2"), ptz_node;
    "ptz/config"                  => Expect::Discriminates, ("PTZConfig_1", "PTZConfig_2"), ptz_config;
    "ptz/config-options"          => Expect::Discriminates, ("PTZConfig_1", "PTZConfig_2"), ptz_config_options;

    // ── Recording — audit §4.2, no state at all ─────────────────────────────
    "recording/replay-uri"        => Expect::Discriminates, ("Rec_001", "Rec_002"), rec_replay_uri;
    "recording/job-state"         => Expect::Discriminates, ("Job_001", "Job_002"), rec_job_state;

    // ── Search timeline — per recording ─────────────────────────────────────
    "search/recording-information" => Expect::Discriminates, ("Rec_001", "Rec_002"), search_information;
    // At 2026-05-15 only Rec_002 holds data. A handler that ignored the
    // requested token would answer Rec_002 for both.
    "search/media-attributes"     => Expect::Discriminates, ("Rec_001", "Rec_002"), search_media_attributes;
    // The scope names the recordings, and each recording gets its own file.
    "recording/export"            => Expect::Discriminates, ("Rec_001", "Rec_002"), rec_export;
    // Two jobs on one device, one file each: the token picks the job.
    "recording/export-state"      => Expect::Discriminates, ("Export_001", "Export_002"), rec_export_state;
    "recording/export-stop"       => Expect::Discriminates, ("Export_001", "Export_002"), rec_export_stop;
];

// ── Raw Media2 selector probe ─────────────────────────────────────────────────

// The public full-profile client intentionally always requests all profiles.
// These source-selected fixture tokens exercise the mock's optional raw selector.
async fn m2_profile_selection(d: &Dev, t: &str) -> String {
    use oxvif::transport::{HttpTransport, Transport};
    let ns = "http://www.onvif.org/ver20/media/wsdl";
    let body = format!(
        "<s:Envelope xmlns:s='http://www.w3.org/2003/05/soap-envelope' xmlns:m='{ns}'><s:Body><m:GetProfiles><m:Token>{t}</m:Token><m:Type>All</m:Type></m:GetProfiles></s:Body></s:Envelope>"
    );
    let xml = HttpTransport::new()
        .soap_post(&d.url("media2"), &format!("{ns}/GetProfiles"), body)
        .await
        .unwrap();
    let body = oxvif::soap::parse_soap_body(&xml).unwrap();
    let response = oxvif::soap::find_response(&body, "GetProfilesResponse").unwrap();
    let profiles: Vec<_> = response.children_named("Profiles").collect();
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].attr("token"), Some(t));
    format!("{profiles:?}")
}

// The public path is `OnvifSession::media_compatible_video_encoders`, which
// needs a catalogue handle rather than a token, so this row posts the request.
fn m1_audio(d: &Dev) -> oxvif::audio_configuration::AudioConfigurations {
    d.client
        .audio_configurations(&d.url("media"), oxvif::media_workflow::MediaService::Media1)
        .unwrap()
}

/// Unwrapped: the client refuses an answer for a different configuration, and
/// a refusal would otherwise count as discrimination.
async fn m1_audio_get(d: &Dev, family: oxvif::audio_configuration::AudioFamily, t: &str) -> String {
    let config = m1_audio(d).get(family, t).await.unwrap();
    format!(
        "{:?}",
        (config.token, config.name, config.use_count, config.settings)
    )
}

async fn m1_audio_source_config(d: &Dev, t: &str) -> String {
    m1_audio_get(d, oxvif::audio_configuration::AudioFamily::Source, t).await
}

async fn m1_audio_output_config(d: &Dev, t: &str) -> String {
    m1_audio_get(d, oxvif::audio_configuration::AudioFamily::Output, t).await
}

async fn m1_audio_decoder_config(d: &Dev, t: &str) -> String {
    m1_audio_get(d, oxvif::audio_configuration::AudioFamily::Decoder, t).await
}

async fn m1_compatible_audio(
    d: &Dev,
    family: oxvif::audio_configuration::AudioFamily,
    t: &str,
) -> String {
    let listed = m1_audio(d).list(family, Some(t)).await.unwrap();
    format!(
        "{:?}",
        listed.into_iter().map(|c| c.token).collect::<Vec<_>>()
    )
}

async fn m1_compatible_audio_sources(d: &Dev, t: &str) -> String {
    m1_compatible_audio(d, oxvif::audio_configuration::AudioFamily::Source, t).await
}

async fn m1_compatible_audio_outputs(d: &Dev, t: &str) -> String {
    m1_compatible_audio(d, oxvif::audio_configuration::AudioFamily::Output, t).await
}

async fn m1_compatible_audio_decoders(d: &Dev, t: &str) -> String {
    m1_compatible_audio(d, oxvif::audio_configuration::AudioFamily::Decoder, t).await
}

async fn audio_options(
    d: &Dev,
    service: oxvif::media_workflow::MediaService,
    family: oxvif::audio_configuration::AudioFamily,
    t: &str,
) -> String {
    let path = if service == oxvif::media_workflow::MediaService::Media1 {
        "media"
    } else {
        "media2"
    };
    let options = d
        .client
        .audio_configurations(&d.url(path), service)
        .unwrap()
        .options(family, Some(t), None)
        .await
        .unwrap();
    format!("{options:?}")
}

async fn m1_audio_source_options(d: &Dev, t: &str) -> String {
    use oxvif::{audio_configuration::AudioFamily, media_workflow::MediaService};
    audio_options(d, MediaService::Media1, AudioFamily::Source, t).await
}

async fn m1_audio_output_options(d: &Dev, t: &str) -> String {
    use oxvif::{audio_configuration::AudioFamily, media_workflow::MediaService};
    audio_options(d, MediaService::Media1, AudioFamily::Output, t).await
}

async fn m1_audio_decoder_options(d: &Dev, t: &str) -> String {
    use oxvif::{audio_configuration::AudioFamily, media_workflow::MediaService};
    audio_options(d, MediaService::Media1, AudioFamily::Decoder, t).await
}

async fn m2_audio_source_options(d: &Dev, t: &str) -> String {
    use oxvif::{audio_configuration::AudioFamily, media_workflow::MediaService};
    audio_options(d, MediaService::Media2, AudioFamily::Source, t).await
}

async fn m2_audio_output_options(d: &Dev, t: &str) -> String {
    use oxvif::{audio_configuration::AudioFamily, media_workflow::MediaService};
    audio_options(d, MediaService::Media2, AudioFamily::Output, t).await
}

async fn m2_audio_decoder_options(d: &Dev, t: &str) -> String {
    use oxvif::{audio_configuration::AudioFamily, media_workflow::MediaService};
    audio_options(d, MediaService::Media2, AudioFamily::Decoder, t).await
}

fn analytics(d: &Dev) -> oxvif::analytics::AnalyticsService {
    d.client.analytics(&d.url("analytics")).unwrap()
}

async fn analytics_rules(d: &Dev, t: &str) -> String {
    let kind = oxvif::analytics::AnalyticsKind::Rule;
    format!("{:?}", analytics(d).configurations(kind, t).await.unwrap())
}

async fn analytics_modules(d: &Dev, t: &str) -> String {
    let kind = oxvif::analytics::AnalyticsKind::Module;
    format!("{:?}", analytics(d).configurations(kind, t).await.unwrap())
}

async fn analytics_supported_rules(d: &Dev, t: &str) -> String {
    let kind = oxvif::analytics::AnalyticsKind::Rule;
    format!("{:?}", analytics(d).supported(kind, t).await.unwrap())
}

async fn analytics_supported_modules(d: &Dev, t: &str) -> String {
    let kind = oxvif::analytics::AnalyticsKind::Module;
    format!("{:?}", analytics(d).supported(kind, t).await.unwrap())
}

async fn m1_compatible_encoders(d: &Dev, t: &str) -> String {
    use oxvif::transport::{HttpTransport, Transport};
    let ns = "http://www.onvif.org/ver10/media/wsdl";
    let body = format!(
        "<s:Envelope xmlns:s='http://www.w3.org/2003/05/soap-envelope' xmlns:m='{ns}'><s:Body><m:GetCompatibleVideoEncoderConfigurations><m:ProfileToken>{t}</m:ProfileToken></m:GetCompatibleVideoEncoderConfigurations></s:Body></s:Envelope>"
    );
    let xml = HttpTransport::new()
        .soap_post(
            &d.url("media"),
            &format!("{ns}/GetCompatibleVideoEncoderConfigurations"),
            body,
        )
        .await
        .unwrap();
    let body = oxvif::soap::parse_soap_body(&xml).unwrap();
    let response =
        oxvif::soap::find_response(&body, "GetCompatibleVideoEncoderConfigurationsResponse")
            .unwrap();
    let tokens: Vec<_> = response
        .children_named("Configurations")
        .map(|c| c.attr("token").unwrap_or_default().to_owned())
        .collect();
    assert!(!tokens.is_empty(), "{t}: no configurations");
    format!("{tokens:?}")
}

// ── Media1 probes ────────────────────────────────────────────────────────────

async fn m1_encoder_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_video_encoder_configuration_options(&d.url("media"), t)
            .await,
    )
}

async fn m1_encoder_config(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_video_encoder_configuration(&d.url("media"), t)
            .await,
    )
}

async fn m1_source_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_video_source_configuration_options(&d.url("media"), t)
            .await,
    )
}

async fn m1_source_config(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_video_source_configuration(&d.url("media"), t)
            .await,
    )
}

async fn m1_profile(d: &Dev, t: &str) -> String {
    fingerprint(d.client.get_profile(&d.url("media"), t).await)
}

async fn m1_osds(d: &Dev, t: &str) -> String {
    fingerprint(d.client.get_osds(&d.url("media"), Some(t)).await)
}

async fn m1_stream_uri(d: &Dev, t: &str) -> String {
    fingerprint(d.client.get_stream_uri(&d.url("media"), t).await)
}

async fn m1_snapshot_uri(d: &Dev, t: &str) -> String {
    fingerprint(d.client.get_snapshot_uri(&d.url("media"), t).await)
}

async fn m1_osd_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_osd_options(&d.url("media"), t)
            .await
            .map(|mut options| {
                // Debug output of a populated HashMap has randomized order.
                // Compare every quota in sorted order, alongside all other fields.
                let quotas: std::collections::BTreeMap<_, _> =
                    std::mem::take(&mut options.max_per_text_type)
                        .into_iter()
                        .collect();
                (options, quotas)
            }),
    )
}

// ── Media2 probes ────────────────────────────────────────────────────────────

async fn m2_encoder_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_video_encoder_configuration_options_media2(&d.url("media2"), t)
            .await,
    )
}

async fn m2_encoder_config(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_video_encoder_configuration_media2(&d.url("media2"), t)
            .await,
    )
}

async fn m2_source_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_video_source_configuration_options_media2(&d.url("media2"), t)
            .await,
    )
}

async fn m2_encoder_instances(d: &Dev, t: &str) -> String {
    let instances = d
        .client
        .get_video_encoder_instances_media2(&d.url("media2"), t)
        .await
        .expect("both seeded source configurations must report encoder capacity");
    let (total, codecs) = match t {
        "VSC_1" => (4, vec![("JPEG", 2), ("H264", 2), ("H265", 2)]),
        "VSC_2" => (2, vec![("JPEG", 2), ("H264", 2)]),
        _ => panic!("encoder-instance probe needs an explicit fixture expectation: {t}"),
    };
    assert_eq!(instances.total, total, "{t}");
    assert_eq!(
        instances
            .encodings
            .iter()
            .map(|c| (c.encoding.as_str(), c.number))
            .collect::<Vec<_>>(),
        codecs,
        "{t}"
    );
    format!("{instances:?}")
}

async fn m2_stream_uri(d: &Dev, t: &str) -> String {
    fingerprint(d.client.get_stream_uri_media2(&d.url("media2"), t).await)
}

async fn m2_video_source_modes(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_video_source_modes_media2(&d.url("media2"), t)
            .await,
    )
}

async fn m2_metadata_config(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_metadata_configurations_media2(&d.url("media2"), Some(t), None)
            .await,
    )
}

/// The options getter is addressed by the same token as the configuration
/// getter. Before 0.15 it was a static fixture, so it answered identically for
/// every configuration. What it discriminates on is
/// `PTZStatusFilterOptions/PanTiltStatusSupported` and `ZoomStatusSupported`,
/// the two members that type requires; the seeds invert both, so a renderer
/// emitting a constant for either fails one token or the other.
async fn m2_metadata_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_metadata_configuration_options_media2(&d.url("media2"), Some(t), None)
            .await,
    )
}

// ── Audio probes ─────────────────────────────────────────────────────────────

async fn m1_audio_encoder_config(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_audio_encoder_configuration(&d.url("media"), t)
            .await,
    )
}

async fn m1_audio_encoder_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_audio_encoder_configuration_options(&d.url("media"), t)
            .await,
    )
}

async fn m2_audio_encoder_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_audio_encoder_configuration_options_media2(&d.url("media2"), t)
            .await,
    )
}

// ── Imaging probes ───────────────────────────────────────────────────────────

async fn img_settings(d: &Dev, t: &str) -> String {
    fingerprint(d.client.get_imaging_settings(&d.url("imaging"), t).await)
}

async fn img_options(d: &Dev, t: &str) -> String {
    fingerprint(d.client.get_imaging_options(&d.url("imaging"), t).await)
}

async fn img_status(d: &Dev, t: &str) -> String {
    fingerprint(d.client.imaging_get_status(&d.url("imaging"), t).await)
}

/// `VS_2` has no focus motor and refuses. Refusing one token and answering the
/// other is discrimination — the fingerprint keeps the error for that reason.
async fn img_move_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .imaging_get_move_options(&d.url("imaging"), t)
            .await,
    )
}

// ── PTZ probes ───────────────────────────────────────────────────────────────

async fn ptz_status(d: &Dev, t: &str) -> String {
    fingerprint(d.client.ptz_get_status(&d.url("ptz"), t).await)
}

async fn ptz_presets(d: &Dev, t: &str) -> String {
    fingerprint(d.client.ptz_get_presets(&d.url("ptz"), t).await)
}

async fn ptz_preset_tours(d: &Dev, t: &str) -> String {
    fingerprint(d.client.ptz_get_preset_tours(&d.url("ptz"), t).await)
}

async fn ptz_preset_tour_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .ptz_get_preset_tour_options(&d.url("ptz"), t, None)
            .await,
    )
}

async fn ptz_compatible_configs(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .ptz_get_compatible_configurations(&d.url("ptz"), t)
            .await,
    )
}

async fn ptz_node(d: &Dev, t: &str) -> String {
    fingerprint(d.client.ptz_get_node(&d.url("ptz"), t).await)
}

async fn ptz_config(d: &Dev, t: &str) -> String {
    fingerprint(d.client.ptz_get_configuration(&d.url("ptz"), t).await)
}

async fn ptz_config_options(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .ptz_get_configuration_options(&d.url("ptz"), t)
            .await,
    )
}

// ── Recording probes ─────────────────────────────────────────────────────────

async fn rec_replay_uri(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_replay_uri(&d.url("replay"), t, "RTP-Unicast", "RTSP")
            .await,
    )
}

async fn rec_job_state(d: &Dev, t: &str) -> String {
    fingerprint(
        d.client
            .get_recording_job_state(&d.url("recording"), t)
            .await,
    )
}

// ── Search timeline probes ───────────────────────────────────────────────────

fn search_timeline(d: &Dev) -> oxvif::recording::RecordingTimeline {
    d.client.recording_timeline(&d.url("search")).unwrap()
}

async fn search_information(d: &Dev, t: &str) -> String {
    // Unwrapped: the client refuses an answer for a different recording, and a
    // refusal would otherwise count as discrimination.
    let recording = search_timeline(d).information(t).await.unwrap();
    format!("{:?}", recording.information)
}

async fn search_media_attributes(d: &Dev, t: &str) -> String {
    let at = "2026-05-15T00:00:00Z".parse().unwrap();
    let attributes = search_timeline(d)
        .media_attributes(&[t.to_owned()], &at)
        .await
        .unwrap();
    let rows: Vec<_> = attributes
        .iter()
        .map(|a| (&a.recording_token, a.from.as_str(), a.until.as_str()))
        .collect();
    format!("{rows:?}")
}

// ── Recording export probes ──────────────────────────────────────────────────

/// A device that accepts exports. `Dev` keeps the default policy, which refuses
/// them, so these probes start their own.
async fn export_service() -> (MockServer, oxvif::recording::ExportService) {
    let server = MockServer::builder()
        .with_acknowledgment_only(oxvif::mock::AckOnlyOperation::RecordingExport)
        .start()
        .await
        .unwrap();
    let service = OnvifClient::new(server.device_url())
        .recording_exports(&format!("{}/onvif/recording", server.base_url()))
        .unwrap();
    (server, service)
}

fn export_of(recording: &str) -> oxvif::recording::ExportRequest {
    oxvif::recording::ExportRequest {
        start: None,
        end: None,
        scope: oxvif::recording::RecordingScope {
            recordings: vec![recording.to_owned()],
            ..Default::default()
        },
        file_format: "MP4".into(),
        storage_token: "SD_01".into(),
        relative_directory: None,
    }
}

async fn rec_export(_: &Dev, t: &str) -> String {
    let (_server, service) = export_service().await;
    let job = service.start(&export_of(t)).await.unwrap();
    format!("{:?}", job.initial_file_names())
}

/// `Export_001` exports Rec_001 and `Export_002` Rec_002. Each probe reads the
/// job whose token is `t`, so a handler that ignored the token would report
/// the same job for both.
async fn export_jobs() -> (MockServer, Vec<oxvif::recording::ExportJob>) {
    let (server, service) = export_service().await;
    let mut jobs = Vec::new();
    for recording in ["Rec_001", "Rec_002"] {
        jobs.push(service.start(&export_of(recording)).await.unwrap());
    }
    (server, jobs)
}

async fn rec_export_state(_: &Dev, t: &str) -> String {
    let (_server, jobs) = export_jobs().await;
    let job = jobs.iter().find(|job| job.token() == t).unwrap();
    fingerprint(job.progress().await)
}

async fn rec_export_stop(_: &Dev, t: &str) -> String {
    let (_server, mut jobs) = export_jobs().await;
    let job = jobs.iter_mut().find(|job| job.token() == t).unwrap();
    format!("{:?}", job.cancel().await)
}

// ── The test ─────────────────────────────────────────────────────────────────

#[tokio::test]
async fn every_token_taking_operation_matches_its_declared_expectation() {
    // Guard on the guard: a gutted table makes every assertion below vacuous.
    //
    // An exact pin rather than a floor, for the reason spelled out in
    // `mock_roundtrip.rs`: a floor cannot notice the count *growing* away from
    // the prose that quotes it, and that is how the published figures went stale.
    let declared_discriminating = ROWS
        .iter()
        .filter(|r| matches!(r.expect, Expect::Discriminates))
        .count();
    assert_eq!(
        (ROWS.len(), declared_discriminating),
        (57, 40),
        "the table's shape changed (rows, declared-Discriminates). If that was \
         deliberate, update this expectation **and** the counts in \
         docs/mock-server.md §12, docs/mock-server_zh.md §12 and \
         docs/done/mock-audit-2026-07.md §2 in the \
         same commit.",
    );

    let mut mismatches = Vec::new();
    let mut discriminating = 0usize;

    for row in ROWS {
        let dev = Dev::new().await;
        let (ta, tb) = row.tokens;
        let a = (row.probe)(&dev, ta).await;
        let b = (row.probe)(&dev, tb).await;

        match (a == b, row.expect) {
            (false, Expect::Discriminates) => discriminating += 1,
            (true, Expect::Blind(_)) => {}
            (true, Expect::Discriminates) => mismatches.push(format!(
                "{}: declared Discriminates but {ta} and {tb} got the same answer.\n      \
                 Either the handler ignores the token, or the fixture does not \
                 disagree about anything this probe reads.\n      answer: {a}",
                row.name,
            )),
            (false, Expect::Blind(_)) => mismatches.push(format!(
                "{}: declared {} but {ta} and {tb} now differ.\n      \
                 If you just wired this up, move the row to \
                 `Expect::Discriminates` (and strike it from \
                 docs/done/mock-audit-2026-07.md).\n      {ta}: {a}\n      {tb}: {b}",
                row.name,
                row.expect.label(),
            )),
        }
    }

    assert!(
        mismatches.is_empty(),
        "{} of {} token probes disagree with the table:\n  {}",
        mismatches.len(),
        ROWS.len(),
        mismatches.join("\n  "),
    );

    // And the positive side is not vacuous: every row declared `Discriminates`
    // really did answer differently for its two tokens.
    assert_eq!(
        discriminating, declared_discriminating,
        "{discriminating} operations discriminated but {declared_discriminating} \
         rows declare Discriminates — the tally and the table disagree",
    );
}
