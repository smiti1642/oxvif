//! Client methods whose Action the mock did not route until after 0.18.0,
//! driven through `MockServer` by their public API.
//!
//! `src/mock/dispatch.rs` only proves that these Actions are routed. Each test
//! here asserts the value the client parsed or the exact fault the mock sent,
//! so a response the client cannot read fails here rather than in a user's
//! test suite.
#![cfg(feature = "mock-server")]

use std::time::Duration;

use oxvif::events::EndpointPolicy;
use oxvif::media_workflow::{MediaEncoders, MediaSelection};
use oxvif::mock::{AckOnlyOperation, MockServer};
use oxvif::soap::SoapError;
use oxvif::transport::{HttpTransport, Transport};
use oxvif::{OnvifClient, OnvifError, OnvifSession};

const M1: &str = "http://www.onvif.org/ver10/media/wsdl";
const REFUSAL: &str = "This mock does not model the requested effect; explicitly opt in to acknowledgment-only behavior";

async fn session(server: &MockServer) -> OnvifSession {
    OnvifSession::builder(server.device_url())
        .build()
        .await
        .expect("session against the mock")
}

/// Post one operation and return the parsed fault, panicking on success.
async fn raw_fault(
    server: &MockServer,
    service: &str,
    ns: &str,
    op: &str,
    fields: &str,
) -> SoapError {
    let body = format!(
        "<s:Envelope xmlns:s='http://www.w3.org/2003/05/soap-envelope' xmlns:m='{ns}'><s:Body><m:{op}>{fields}</m:{op}></s:Body></s:Envelope>"
    );
    let xml = HttpTransport::new()
        .soap_post(
            &format!("{}/onvif/{service}", server.base_url()),
            &format!("{ns}/{op}"),
            body,
        )
        .await
        .expect("HTTP exchange");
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
