use std::time::{Duration, Instant};

use oxvif_cli::DeviceUpdate;
use serde_json::json;

use crate::support::{Camera, EventStream, PASSWORD, Record, Service, Settings};

async fn camera_and_service() -> (Camera, Service) {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("gate", &camera.url(), Some(PASSWORD));
    (camera, service)
}

fn subscriptions(camera: &Camera) -> (usize, usize) {
    (
        camera.count("CreatePullPointSubscriptionRequest"),
        camera.count("UnsubscribeRequest"),
    )
}

async fn wait_until(what: &str, is_true: impl Fn() -> bool) {
    let started = Instant::now();
    while !is_true() {
        assert!(started.elapsed() < Duration::from_secs(15), "{what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

fn assert_contiguous(records: &[Record]) {
    for pair in records.windows(2) {
        assert_eq!(pair[1].number(), pair[0].number() + 1, "{pair:?}");
    }
}

#[tokio::test]
async fn clients_share_one_subscription_that_ends_after_the_last_one() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::with(Settings {
        max_per_device: 1,
        max_concurrent: 1,
        ..Settings::default()
    })
    .await;
    service.register("gate", &camera.url(), Some(PASSWORD));

    let (mut first, mut second) = tokio::join!(
        EventStream::open(&service, "gate", None),
        EventStream::open(&service, "gate", None),
    );
    let seen = first.next().await.unwrap();
    assert_eq!(seen.event, "notification");
    assert_eq!(seen.data["delivery"], "live");
    assert_eq!(seen.data["topic"], "tns1:VideoSource/MotionAlarm");
    assert_eq!(
        seen.data["source"],
        json!([{"kind": "simple", "name": "VideoSourceToken", "value": "VS_1"}])
    );
    let mut same = second.next().await.unwrap();
    let mut other = seen;
    while same.number() != other.number() {
        let behind = same.number() < other.number();
        let (stream, record) = if behind {
            (&mut second, &mut same)
        } else {
            (&mut first, &mut other)
        };
        *record = stream.next().await.unwrap();
    }
    assert_eq!(same, other);
    assert_eq!(subscriptions(&camera), (1, 0));

    // Waiting for events takes no place from other requests.
    service.data("/v1/devices/gate/info").await;

    drop(first);
    let rest = [second.next().await.unwrap(), second.next().await.unwrap()];
    assert_contiguous(&rest);
    drop(second);
    wait_until("no unsubscribe", || subscriptions(&camera) == (1, 1)).await;

    // The next client learns nothing of the pause, one that was here before does.
    let mut returning = EventStream::open(&service, "gate", Some(&rest[1].id)).await;
    let gap = &returning.until("event_gap").await;
    assert_eq!(
        gap.last().unwrap().data,
        json!({"reason": "not_subscribed"})
    );
    assert_eq!(subscriptions(&camera), (2, 1));
}

#[tokio::test]
async fn a_client_that_reconnects_misses_nothing() {
    let (camera, service) = camera_and_service().await;
    let mut stream = EventStream::open(&service, "gate", None).await;
    let last = stream.next().await.unwrap();
    drop(stream);
    tokio::time::sleep(Duration::from_secs(2)).await;

    let mut stream = EventStream::open(&service, "gate", Some(&last.id)).await;
    let mut records = vec![last];
    for _ in 0..4 {
        records.push(stream.next().await.unwrap());
    }
    assert!(records.iter().all(|record| record.event == "notification"));
    assert_contiguous(&records);
    assert_eq!(subscriptions(&camera), (1, 0));

    // An ID of an earlier service run says nothing about this one.
    let mut stream = EventStream::open(&service, "gate", Some("0000000000000001-3")).await;
    let gap = stream.next().await.unwrap();
    assert_eq!(gap.event, "event_gap");
    assert_eq!(gap.data["reason"], "replay_incomplete");
}

#[tokio::test]
async fn an_interrupted_camera_leaves_a_gap_and_comes_back() {
    let (camera, service) = camera_and_service().await;
    let mut stream = EventStream::open(&service, "gate", None).await;
    let mut other = EventStream::open(&service, "gate", None).await;
    stream.next().await.unwrap();

    camera.set_down(true);
    let mut records = stream.until("event_gap").await;
    assert_eq!(
        records.last().unwrap().data["reason"],
        "subscription_recovery"
    );
    tokio::time::sleep(Duration::from_secs(2)).await;
    camera.set_down(false);
    records.extend(stream.until("event_resumed").await);
    records.extend(stream.until("notification").await);
    assert_contiguous(&records);
    assert_eq!(
        other.until("event_resumed").await.last(),
        records
            .iter()
            .find(|record| record.event == "event_resumed")
    );
}

#[tokio::test]
async fn a_subscription_that_the_camera_ends_is_replaced() {
    let (camera, service) = camera_and_service().await;
    let mut stream = EventStream::open(&service, "gate", None).await;
    stream.next().await.unwrap();
    camera
        .mock()
        .inject_fault("PullMessagesRequest", "ter:Action", "pull-refused-6120");
    let mut records = stream.until("event_gap").await;
    assert_eq!(records.last().unwrap().data["reason"], "subscription_lost");
    records.extend(stream.until("event_resumed").await);
    records.extend(stream.until("notification").await);
    assert_contiguous(&records);
    assert_eq!(subscriptions(&camera), (2, 1));
}

#[tokio::test]
async fn a_stop_unsubscribes_and_ends_the_streams() {
    let (camera, service) = camera_and_service().await;
    let mut stream = EventStream::open(&service, "gate", None).await;
    stream.next().await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), service.server.shutdown())
        .await
        .expect("the service does not stop")
        .unwrap();
    assert_eq!(subscriptions(&camera), (1, 1));
    stream.until_end().await;
}

#[tokio::test]
async fn a_stream_that_cannot_start_is_an_error() {
    let (camera, service) = camera_and_service().await;
    service.login("gate", "wrong-password-88");
    for _ in 0..2 {
        let (status, error) = service.error("/v1/devices/gate/events").await;
        assert_eq!(
            (status, &error["reason"]),
            (502, &json!("device_auth_rejected"))
        );
    }
    assert_eq!(camera.checked_logins(), 1);
    assert_eq!(subscriptions(&camera), (0, 0));
    let (status, error) = service.error("/v1/devices/cellar/events").await;
    assert_eq!((status, &error["code"]), (404, &json!("DEVICE_NOT_FOUND")));

    // The failed attempts leave nothing behind.
    service.login("gate", PASSWORD);
    let mut stream = EventStream::open(&service, "gate", None).await;
    assert_eq!(stream.next().await.unwrap().number(), 1);
}

#[tokio::test]
async fn a_device_that_moves_is_followed() {
    let (camera, service) = camera_and_service().await;
    let replacement = Camera::start(Some(PASSWORD)).await;
    let mut stream = EventStream::open(&service, "gate", None).await;
    stream.next().await.unwrap();
    service
        .registry
        .update(
            "gate",
            DeviceUpdate {
                target: Some(replacement.url()),
                ..DeviceUpdate::default()
            },
        )
        .unwrap();
    let records = stream.until("event_resumed").await;
    let gap = &records[records.len() - 2];
    assert_eq!(gap.data, json!({"reason": "device_changed"}));
    assert_eq!(subscriptions(&camera), (1, 1));
    assert_eq!(subscriptions(&replacement), (1, 0));
}

#[tokio::test]
async fn a_device_that_is_removed_ends_its_streams() {
    let (camera, service) = camera_and_service().await;
    let mut stream = EventStream::open(&service, "gate", None).await;
    service.remove("gate").await;
    stream.until_end().await;
    wait_until("no unsubscribe", || subscriptions(&camera) == (1, 1)).await;
}
