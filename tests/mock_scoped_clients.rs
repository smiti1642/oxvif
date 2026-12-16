//! Client methods whose Action the mock did not route until after 0.18.0,
//! driven through `MockServer` by their public API.
//!
//! `src/mock/dispatch.rs` only proves that these Actions are routed. Each test
//! here asserts the value the client parsed or the exact fault the mock sent,
//! so a response the client cannot read fails here rather than in a user's
//! test suite.
#![cfg(feature = "mock-server")]

use std::time::Duration;

use oxvif::audio_configuration::{AudioConfigurations, AudioFamily, AudioSettings};
use oxvif::configuration_write::ConfigurationWriteError;
use oxvif::events::{EndpointPolicy, EventItem, QualifiedContent, QualifiedElement};
use oxvif::media_workflow::{MediaEncoders, MediaSelection, MediaService};
use oxvif::mock::{AckOnlyOperation, MockServer};
use oxvif::recording::{
    EventSearchReport, EventSearchRequest, ExportFileProgress, ExportPollOptions, ExportProgress,
    ExportRequest, ExportService, RecordingScope, RecordingSearchOptions, RecordingTimeline,
    RecordingTimestamp,
};
use oxvif::soap::SoapError;
use oxvif::transport::{HttpTransport, Transport};
use oxvif::{OnvifClient, OnvifError, OnvifSession};

const M1: &str = "http://www.onvif.org/ver10/media/wsdl";
const SEARCH: &str = "http://www.onvif.org/ver10/search/wsdl";
const REFUSAL: &str = "This mock does not model the requested effect; explicitly opt in to acknowledgment-only behavior";

async fn session(server: &MockServer) -> OnvifSession {
    OnvifSession::builder(server.device_url())
        .build()
        .await
        .expect("session against the mock")
}

/// Post one operation with `fields` as its body and return the response XML.
async fn post(server: &MockServer, service: &str, ns: &str, op: &str, fields: &str) -> String {
    let body = format!(
        "<s:Envelope xmlns:s='http://www.w3.org/2003/05/soap-envelope' xmlns:m='{ns}'><s:Body><m:{op}>{fields}</m:{op}></s:Body></s:Envelope>"
    );
    HttpTransport::new()
        .soap_post(
            &format!("{}/onvif/{service}", server.base_url()),
            &format!("{ns}/{op}"),
            body,
        )
        .await
        .expect("HTTP exchange")
}

/// Post one operation and return the parsed fault, panicking on success.
async fn raw_fault(
    server: &MockServer,
    service: &str,
    ns: &str,
    op: &str,
    fields: &str,
) -> SoapError {
    let xml = post(server, service, ns, op, fields).await;
    let envelope = oxvif::soap::parse_soap_body(&xml).expect("SOAP body");
    oxvif::soap::find_response(&envelope, "unused").expect_err("a fault")
}

#[track_caller]
fn assert_fault(error: SoapError, code: &str, subcode: &str, reason: &str) {
    match error {
        SoapError::Fault {
            code: got_code,
            subcode: got_subcode,
            reason: got_reason,
            ..
        } => {
            assert_eq!(got_code, code, "fault code");
            assert_eq!(got_subcode.as_deref(), Some(subcode), "fault subcode");
            assert_eq!(got_reason, reason, "fault reason");
        }
        other => panic!("expected a SOAP fault, got {other:?}"),
    }
}

fn encoder_tokens(encoders: MediaEncoders) -> Vec<String> {
    match encoders {
        MediaEncoders::Media1(list) => list.into_iter().map(|c| c.token).collect(),
        MediaEncoders::Media2(list) => list.into_iter().map(|c| c.token).collect(),
        other => panic!("unexpected encoder list {other:?}"),
    }
}

// ── Media1 GetCompatibleVideoEncoderConfigurations ──────────────────────────

/// Media1's compatible list and Media2's profile-scoped list are two views of
/// one catalogue, so they must name the same encoders for the same profile.
#[tokio::test]
async fn media1_compatible_encoders_match_the_media2_profile_read() {
    let server = MockServer::start().await.unwrap();
    let session = session(&server).await;
    for profile in ["Profile_1", "Profile_3"] {
        let media1 = session
            .media_catalogue(MediaSelection::Media1)
            .await
            .unwrap()
            .select(Some(profile))
            .unwrap();
        let media2 = session
            .media_catalogue(MediaSelection::Media2)
            .await
            .unwrap()
            .select(Some(profile))
            .unwrap();
        let one = session
            .media_compatible_video_encoders(&media1)
            .await
            .unwrap();
        assert!(
            matches!(one, MediaEncoders::Media1(_)),
            "{profile}: {one:?}"
        );
        let one = encoder_tokens(one);
        let two = encoder_tokens(
            session
                .media_compatible_video_encoders(&media2)
                .await
                .unwrap(),
        );
        assert_eq!(one, ["VEC_1", "VEC_2", "VEC_3", "VEC_4"], "{profile}");
        assert_eq!(one, two, "{profile}: Media1 and Media2 disagree");
    }
}

#[tokio::test]
async fn media1_compatible_encoders_refuse_an_unknown_profile() {
    let server = MockServer::start().await.unwrap();
    let fault = raw_fault(
        &server,
        "media",
        M1,
        "GetCompatibleVideoEncoderConfigurations",
        "<m:ProfileToken>absent-5307</m:ProfileToken>",
    )
    .await;
    assert_fault(
        fault,
        "s:Sender",
        "ter:InvalidArgVal",
        "Profile not found: absent-5307",
    );
}

#[tokio::test]
async fn media1_compatible_encoders_require_a_profile_token() {
    let server = MockServer::start().await.unwrap();
    let fault = raw_fault(
        &server,
        "media",
        M1,
        "GetCompatibleVideoEncoderConfigurations",
        "",
    )
    .await;
    assert_fault(fault, "s:Sender", "ter:InvalidArgs", "Invalid Args");
}

// ── Events Seek on a referenced pull point ──────────────────────────────────

async fn seek(server: &MockServer) -> Result<(), OnvifError> {
    let client = OnvifClient::new(server.device_url());
    let policy = EndpointPolicy::default();
    let timeout = Duration::from_secs(5);
    let pull_point = client
        .create_referenced_pull_point(
            &format!("{}/onvif/events", server.base_url()),
            "PT60S",
            &policy,
            timeout,
        )
        .await
        .expect("create a pull point");
    client
        .seek_referenced_pull_point(
            &pull_point.reference,
            "2026-12-16T08:00:00Z",
            &policy,
            timeout,
        )
        .await
}

/// The mock keeps no event history to reposition into, so `Seek` is an
/// unmodeled effect: refused by default, a bare receipt once selected.
///
/// The referenced event commands report a fault subcode as `{namespace}local`
/// rather than with the prefix the device chose.
#[tokio::test]
async fn seek_is_refused_by_default() {
    let server = MockServer::start().await.unwrap();
    match seek(&server).await.unwrap_err() {
        OnvifError::Soap(fault) => assert_fault(
            fault,
            "s:Receiver",
            "{urn:oxvif:mock:error}UnmodeledEffect",
            REFUSAL,
        ),
        other => panic!("expected a SOAP fault, got {other:?}"),
    }
}

#[tokio::test]
async fn seek_is_acknowledged_once_selected() {
    let server = MockServer::builder()
        .with_acknowledgment_only(AckOnlyOperation::EventsSeek)
        .start()
        .await
        .unwrap();
    seek(&server).await.unwrap();
}

// ── Search: recording timeline ──────────────────────────────────────────────
//
// The fixture holds two recordings: `Rec_001` (one video track, stopped,
// 2026-01-01 to 2026-04-01) and `Rec_002` (no tracks, still recording,
// 2026-05-01 to 2026-06-01).

fn timeline(server: &MockServer) -> RecordingTimeline {
    OnvifClient::new(server.device_url())
        .recording_timeline(&format!("{}/onvif/search", server.base_url()))
        .expect("search endpoint on the device origin")
}

fn at(wire: &str) -> RecordingTimestamp {
    wire.parse().expect("valid timestamp")
}

fn elements(node: &QualifiedElement) -> impl Iterator<Item = &QualifiedElement> {
    node.content().iter().filter_map(|c| match c {
        QualifiedContent::Element(e) => Some(e),
        _ => None,
    })
}

fn text(node: &QualifiedElement) -> String {
    node.content()
        .iter()
        .filter_map(|c| match c {
            QualifiedContent::Text(t) => Some(t.as_str()),
            _ => None,
        })
        .collect()
}

/// The text of `name` under each `parent` child of `node`, in order.
fn texts(node: &QualifiedElement, parent: &str, name: &str) -> Vec<String> {
    elements(node)
        .filter(|e| e.local_name() == parent)
        .flat_map(|e| elements(e).filter(|c| c.local_name() == name).map(text))
        .collect()
}

#[tokio::test]
async fn timeline_summary_spans_every_recording() {
    let server = MockServer::start().await.unwrap();
    let summary = timeline(&server).summary().await.unwrap();
    assert_eq!(summary.from.as_str(), "2026-01-01T00:00:00Z");
    assert_eq!(summary.until.as_str(), "2026-06-01T00:00:00Z");
    assert_eq!(summary.count, 2);
}

/// `DataFrom` and `DataUntil` are required; with no recorded data there is
/// nothing to put in them, so the mock faults rather than invent a range.
#[tokio::test]
async fn timeline_summary_faults_without_recorded_data() {
    let mut device = oxvif::mock::MockState::new().read().clone();
    device.recording.recordings.clear();
    let server = MockServer::builder()
        .initial_state(device)
        .start()
        .await
        .unwrap();
    match timeline(&server).summary().await.unwrap_err() {
        OnvifError::Soap(SoapError::Fault {
            code,
            subcode,
            reason,
            ..
        }) => {
            assert_eq!(code, "s:Receiver");
            assert_eq!(subcode, None);
            assert_eq!(reason, "No recorded data on the mock device");
        }
        other => panic!("expected a SOAP fault, got {other:?}"),
    }
}

#[tokio::test]
async fn timeline_information_reports_source_and_tracks() {
    let server = MockServer::start().await.unwrap();
    let recording = timeline(&server).information("Rec_001").await.unwrap();
    let info = &recording.information;
    assert_eq!(info.recording_token, "Rec_001");
    assert_eq!(info.source_name, "MockCamera");
    assert_eq!(info.recording_status, "Stopped");
    assert_eq!(
        info.earliest_recording.as_deref(),
        Some("2026-01-01T00:00:00Z")
    );
    assert_eq!(texts(&recording.xml, "Track", "TrackToken"), ["VIDEO001"]);
    assert_eq!(
        texts(&recording.xml, "Track", "DataTo"),
        ["2026-04-01T00:00:00Z"]
    );
}

#[tokio::test]
async fn timeline_information_refuses_an_unknown_recording() {
    let server = MockServer::start().await.unwrap();
    match timeline(&server)
        .information("absent-5308")
        .await
        .unwrap_err()
    {
        OnvifError::Soap(fault) => assert_fault(
            fault,
            "s:Sender",
            "{http://www.onvif.org/ver10/error}InvalidArgVal",
            "Recording not found: absent-5308",
        ),
        other => panic!("expected a SOAP fault, got {other:?}"),
    }
}

#[tokio::test]
async fn timeline_media_attributes_follow_the_requested_time() {
    let server = MockServer::start().await.unwrap();
    let timeline = timeline(&server);
    let inside = timeline
        .media_attributes(&["Rec_001".into()], &at("2026-02-01T00:00:00Z"))
        .await
        .unwrap();
    assert_eq!(inside.len(), 1);
    assert_eq!(inside[0].recording_token, "Rec_001");
    assert_eq!(inside[0].from.as_str(), "2026-01-01T00:00:00Z");
    assert_eq!(inside[0].until.as_str(), "2026-04-01T00:00:00Z");
    assert_eq!(
        texts(&inside[0].tracks[0], "TrackInformation", "TrackType"),
        ["Video"]
    );
    assert_eq!(inside[0].tracks.len(), 1);
    // Rec_001 has stopped by mid-April; Rec_002 has not started.
    let gap = timeline
        .media_attributes(&["Rec_001".into()], &at("2026-04-15T00:00:00Z"))
        .await
        .unwrap();
    assert!(gap.is_empty(), "{gap:?}");
    let any = timeline
        .media_attributes(&[], &at("2026-05-15T00:00:00Z"))
        .await
        .unwrap();
    let tokens: Vec<_> = any.iter().map(|a| a.recording_token.as_str()).collect();
    assert_eq!(tokens, ["Rec_002"]);
}

#[tokio::test]
async fn timeline_media_attributes_refuse_an_unknown_recording() {
    let server = MockServer::start().await.unwrap();
    let error = timeline(&server)
        .media_attributes(&["absent-5309".into()], &at("2026-02-01T00:00:00Z"))
        .await
        .unwrap_err();
    match error {
        OnvifError::Soap(fault) => assert_fault(
            fault,
            "s:Sender",
            "{http://www.onvif.org/ver10/error}InvalidArgVal",
            "Recording not found: absent-5309",
        ),
        other => panic!("expected a SOAP fault, got {other:?}"),
    }
}

// ── Search: recorded events ─────────────────────────────────────────────────

fn request(start: &str, end: Option<&str>, include_start_state: bool) -> EventSearchRequest {
    EventSearchRequest {
        start: at(start),
        end: end.map(at),
        scope: RecordingScope::default(),
        topic: None,
        include_start_state,
    }
}

/// `(recording, time, IsRecording, start state)` for each event, in order.
fn summarize(report: &EventSearchReport) -> Vec<(String, String, String, bool)> {
    report
        .events()
        .iter()
        .map(|e| {
            let on = e.notification.data.iter().find_map(|item| match item {
                EventItem::Simple { name, value } if name == "IsRecording" => Some(value.clone()),
                _ => None,
            });
            (
                e.recording_token.clone().unwrap_or_default(),
                e.time.as_str().to_owned(),
                on.unwrap_or_default(),
                e.start_state,
            )
        })
        .collect()
}

fn row(recording: &str, time: &str, on: &str, start: bool) -> (String, String, String, bool) {
    (recording.into(), time.into(), on.into(), start)
}

async fn search(server: &MockServer, request: EventSearchRequest) -> EventSearchReport {
    timeline(server)
        .event_search(request, RecordingSearchOptions::default())
        .unwrap()
        .run()
        .await
        .unwrap()
}

/// The mock keeps no event history; it derives `RecordingHistory/Recording/State`
/// from each recording's stored range.
#[tokio::test]
async fn event_search_reports_recording_state_changes_in_order() {
    let server = MockServer::start().await.unwrap();
    let forward = search(
        &server,
        request("2026-01-01T00:00:00Z", Some("2026-12-31T00:00:00Z"), false),
    )
    .await;
    assert_eq!(
        summarize(&forward),
        [
            row("Rec_001", "2026-01-01T00:00:00Z", "true", false),
            row("Rec_001", "2026-04-01T00:00:00Z", "false", false),
            row("Rec_002", "2026-05-01T00:00:00Z", "true", false),
        ]
    );
    let event = &forward.events()[0];
    assert_eq!(event.track_token, None);
    assert_eq!(event.notification.property_operation, "Changed");
    // An EndPoint before the StartPoint searches backwards.
    let backward = search(
        &server,
        request("2026-12-31T00:00:00Z", Some("2026-02-01T00:00:00Z"), false),
    )
    .await;
    assert_eq!(
        summarize(&backward),
        [
            row("Rec_002", "2026-05-01T00:00:00Z", "true", false),
            row("Rec_001", "2026-04-01T00:00:00Z", "false", false),
        ]
    );
}

#[tokio::test]
async fn event_search_reports_start_state_first() {
    let server = MockServer::start().await.unwrap();
    let report = search(
        &server,
        request("2026-02-01T00:00:00Z", Some("2026-04-30T00:00:00Z"), true),
    )
    .await;
    assert_eq!(
        summarize(&report),
        [
            row("Rec_001", "2026-02-01T00:00:00Z", "true", true),
            row("Rec_002", "2026-02-01T00:00:00Z", "false", true),
            row("Rec_001", "2026-04-01T00:00:00Z", "false", false),
        ]
    );
    assert_eq!(
        report.events()[0].notification.property_operation,
        "Initialized"
    );
}

/// A token from one kind of search is not a cursor for the other.
#[tokio::test]
async fn event_results_refuse_a_recording_search_token() {
    let server = MockServer::start().await.unwrap();
    let xml = post(
        &server,
        "search",
        SEARCH,
        "FindRecordings",
        "<m:Scope/><m:KeepAliveTime>PT10S</m:KeepAliveTime>",
    )
    .await;
    let body = oxvif::soap::parse_soap_body(&xml).unwrap();
    let token = oxvif::soap::find_response(&body, "FindRecordingsResponse")
        .unwrap()
        .child("SearchToken")
        .unwrap()
        .text()
        .to_owned();
    let fault = raw_fault(
        &server,
        "search",
        SEARCH,
        "GetEventSearchResults",
        &format!("<m:SearchToken>{token}</m:SearchToken>"),
    )
    .await;
    assert_fault(
        fault,
        "s:Sender",
        "ter:InvalidArgVal",
        "Search token belongs to a different kind of search",
    );
}

// ── Recording export ────────────────────────────────────────────────────────
//
// The mock holds no storage, so an export writes nothing: it is refused unless
// `RecordingExport` is selected, and a selected job reports itself complete.

async fn exporting() -> MockServer {
    MockServer::builder()
        .with_acknowledgment_only(AckOnlyOperation::RecordingExport)
        .start()
        .await
        .unwrap()
}

fn exports(server: &MockServer) -> ExportService {
    OnvifClient::new(server.device_url())
        .recording_exports(&format!("{}/onvif/recording", server.base_url()))
        .expect("recording endpoint on the device origin")
}

fn export_request(recordings: &[&str], storage: &str, directory: Option<&str>) -> ExportRequest {
    ExportRequest {
        start: None,
        end: None,
        scope: RecordingScope {
            recordings: recordings.iter().map(|t| (*t).to_owned()).collect(),
            ..RecordingScope::default()
        },
        file_format: "MP4".into(),
        storage_token: storage.into(),
        relative_directory: directory.map(str::to_owned),
    }
}

/// The fault inside a refused export. `ScopedService` reports the subcode as
/// `{namespace}local`.
#[track_caller]
fn refused(error: ConfigurationWriteError) -> SoapError {
    match error {
        ConfigurationWriteError::Refused(OnvifError::Soap(fault)) => fault,
        other => panic!("expected a refused write, got {other:?}"),
    }
}

#[tokio::test]
async fn export_is_refused_by_default() {
    let server = MockServer::start().await.unwrap();
    let error = exports(&server)
        .start(&export_request(&[], "SD_01", None))
        .await
        .err()
        .expect("refused");
    assert_fault(
        refused(error),
        "s:Receiver",
        "{urn:oxvif:mock:error}UnmodeledEffect",
        REFUSAL,
    );
}

#[tokio::test]
async fn export_job_reports_its_files_complete_until_stopped() {
    let server = exporting().await;
    let service = exports(&server);
    let mut job = service
        .start(&export_request(
            &["Rec_002"],
            "NAS_01",
            Some("exports/day1"),
        ))
        .await
        .unwrap();
    assert_eq!(job.token(), "Export_001");
    let file = "exports/day1/Export_001_Rec_002.mp4".to_owned();
    assert_eq!(job.initial_file_names().unwrap(), [file.as_str()]);
    let complete = ExportProgress {
        progress: 1.0,
        files: vec![ExportFileProgress {
            file_name: file,
            progress: 1.0,
        }],
    };
    assert_eq!(job.progress().await.unwrap(), complete);
    let options = ExportPollOptions {
        timeout: Duration::from_secs(5),
        interval: Duration::from_millis(100),
        max_polls: 1,
    };
    assert_eq!(
        job.wait_until(options, std::future::pending())
            .await
            .unwrap(),
        complete
    );
    assert_eq!(job.cancel().await.unwrap(), complete);
    // Stopped: the operation token no longer names a job.
    match job.progress().await.unwrap_err() {
        OnvifError::Soap(fault) => assert_fault(
            fault,
            "s:Sender",
            "{http://www.onvif.org/ver10/error}InvalidArgVal",
            "Export operation not found: Export_001",
        ),
        other => panic!("expected a SOAP fault, got {other:?}"),
    }
}

#[tokio::test]
async fn export_without_a_scope_covers_every_recording() {
    let server = exporting().await;
    let job = exports(&server)
        .start(&export_request(&[], "SD_01", None))
        .await
        .unwrap();
    assert_eq!(
        job.initial_file_names().unwrap(),
        ["Export_001_Rec_001.mp4", "Export_001_Rec_002.mp4"]
    );
}

#[tokio::test]
async fn export_refuses_an_unknown_storage_configuration() {
    let server = exporting().await;
    let error = exports(&server)
        .start(&export_request(&[], "NAS_404", None))
        .await
        .err()
        .expect("refused");
    assert_fault(
        refused(error),
        "s:Sender",
        "{http://www.onvif.org/ver10/error}InvalidArgVal",
        "Storage configuration not found: NAS_404",
    );
}

#[tokio::test]
async fn export_refuses_an_unknown_recording() {
    let server = exporting().await;
    let error = exports(&server)
        .start(&export_request(&["Rec_001", "Rec_404"], "SD_01", None))
        .await
        .err()
        .expect("refused");
    assert_fault(
        refused(error),
        "s:Sender",
        "{http://www.onvif.org/ver10/error}InvalidArgVal",
        "Recording not found: Rec_404",
    );
}

// ── Media1 audio configuration reads ────────────────────────────────────────
//
// Two source (`ASC_1`/`ASC_2`), output (`AOC_1`/`AOC_2`) and decoder
// (`ADC_1`/`ADC_2`) configurations, shared with Media2.

fn media1_audio(server: &MockServer) -> AudioConfigurations {
    OnvifClient::new(server.device_url())
        .audio_configurations(
            &format!("{}/onvif/media", server.base_url()),
            MediaService::Media1,
        )
        .expect("media endpoint on the device origin")
}

#[tokio::test]
async fn media1_audio_get_reads_the_requested_configuration() {
    let server = MockServer::start().await.unwrap();
    let audio = media1_audio(&server);
    let cases = [
        (
            AudioFamily::Source,
            "ASC_2",
            "AudioSourceConfig2",
            AudioSettings::Source {
                source_token: "AudioSrc_2".into(),
            },
        ),
        (
            AudioFamily::Output,
            "AOC_2",
            "AudioOutput2",
            AudioSettings::Output {
                output_token: "AudioOut_2".into(),
                send_primacy: None,
                level: 20,
            },
        ),
        (
            AudioFamily::Decoder,
            "ADC_2",
            "AudioDecoder2",
            AudioSettings::Decoder,
        ),
    ];
    for (family, token, name, settings) in cases {
        let config = audio.get(family, token).await.unwrap();
        assert_eq!(
            (
                config.token.as_str(),
                config.name.as_str(),
                config.use_count,
                config.settings
            ),
            (token, name, 0, settings),
            "{family:?}"
        );
        assert!(config.unmodeled.is_none(), "{family:?}");
    }
}

#[tokio::test]
async fn media1_audio_get_refuses_an_unknown_configuration() {
    let server = MockServer::start().await.unwrap();
    match media1_audio(&server)
        .get(AudioFamily::Output, "AOC_404")
        .await
        .unwrap_err()
    {
        OnvifError::Soap(fault) => assert_fault(
            fault,
            "s:Sender",
            "{http://www.onvif.org/ver10/error}InvalidArgVal",
            "Configuration not found: AOC_404",
        ),
        other => panic!("expected a SOAP fault, got {other:?}"),
    }
}

#[tokio::test]
async fn media1_audio_get_requires_a_configuration_token() {
    let server = MockServer::start().await.unwrap();
    let fault = raw_fault(&server, "media", M1, "GetAudioDecoderConfiguration", "").await;
    assert_fault(fault, "s:Sender", "ter:InvalidArgs", "Invalid Args");
}

/// Every configuration is compatible with every profile, so the list is the
/// whole catalogue for any profile that exists.
#[tokio::test]
async fn media1_compatible_audio_configurations_list_the_catalogue() {
    let server = MockServer::start().await.unwrap();
    let audio = media1_audio(&server);
    for (family, tokens) in [
        (AudioFamily::Source, ["ASC_1", "ASC_2"]),
        (AudioFamily::Output, ["AOC_1", "AOC_2"]),
        (AudioFamily::Decoder, ["ADC_1", "ADC_2"]),
    ] {
        let listed: Vec<_> = audio
            .list(family, Some("Profile_3"))
            .await
            .unwrap()
            .into_iter()
            .map(|c| c.token)
            .collect();
        assert_eq!(listed, tokens, "{family:?}");
    }
}

#[tokio::test]
async fn media1_compatible_audio_configurations_refuse_an_unknown_profile() {
    let server = MockServer::start().await.unwrap();
    match media1_audio(&server)
        .list(AudioFamily::Source, Some("Profile_404"))
        .await
        .unwrap_err()
    {
        OnvifError::Soap(fault) => assert_fault(
            fault,
            "s:Sender",
            "{http://www.onvif.org/ver10/error}InvalidArgVal",
            "Profile not found: Profile_404",
        ),
        other => panic!("expected a SOAP fault, got {other:?}"),
    }
}

#[tokio::test]
async fn media1_compatible_audio_configurations_require_a_profile_token() {
    let server = MockServer::start().await.unwrap();
    let fault = raw_fault(
        &server,
        "media",
        M1,
        "GetCompatibleAudioOutputConfigurations",
        "",
    )
    .await;
    assert_fault(fault, "s:Sender", "ter:InvalidArgs", "Invalid Args");
}
