use std::time::{Duration, Instant};

use axum::http::StatusCode;
use oxvif_cli::{
    Application, DeviceUpdate, ExecutionOptions, MemoryCredentialStore, RegistryStore,
    SecretString,
    serve::{Cameras, Encryption, ServeOptions, Server, load_token},
};
use serde_json::{Value, json};

use crate::support::{
    Camera, PASSWORD, Service, Settings, TOKEN, check, document, image_of, violations,
};

fn reason(error: &Value) -> &str {
    error["reason"].as_str().unwrap()
}

#[tokio::test]
async fn every_documented_endpoint_answers_and_every_route_is_documented() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("yard", &camera.url(), Some(PASSWORD));
    let document = document();
    let profile = service.data("/v1/devices/yard/profiles").await["profiles"][0]["token"]
        .as_str()
        .unwrap()
        .to_owned();

    let mut called = 0;
    for (pattern, path) in document["paths"].as_object().unwrap() {
        if pattern.starts_with("/v1/mock/") {
            continue;
        }
        let mut url = pattern.replace("{id}", "yard");
        let parameters = path["get"]["parameters"].as_array();
        if parameters.is_some_and(|all| all.iter().any(|p| p["name"] == "profile")) {
            url = format!("{url}?profile={profile}");
        }
        if !pattern.starts_with("/v1/devices") && pattern.ends_with("/health") {
            // Lines of JSON, which have tests of their own.
            called += 1;
            continue;
        }
        let response = service.request(&url).send().await.unwrap();
        assert_eq!(response.status(), 200, "{url}");
        if pattern.ends_with("/snapshot") {
            assert_eq!(response.headers()["content-type"], "image/jpeg");
            assert_eq!(response.bytes().await.unwrap(), image_of(&profile));
        } else if pattern == "/metrics" {
            assert!(response.text().await.unwrap().starts_with("# HELP "));
        } else if pattern.ends_with("/events") {
            // The stream has no end; its records have tests of their own.
            assert_eq!(response.headers()["content-type"], "text/event-stream");
        } else {
            check(&url, response).await;
        }
        called += 1;
    }

    let routes = |source: &'static str| -> Vec<_> {
        source
            .split(".route(")
            .skip(1)
            .map(|rest| match rest.split_once(',').unwrap().0.trim() {
                "LIVENESS_PATH" => "/healthz",
                literal => literal.trim_matches('"'),
            })
            .collect()
    };
    let read = routes(include_str!("../../src/serve/api.rs"));
    assert_eq!(read.len(), called);
    let control = routes(include_str!("../../src/serve/control.rs"));
    let documented = document["paths"].as_object().unwrap().len();
    assert_eq!(read.len() + control.len(), documented);
    for route in read.into_iter().chain(control) {
        assert!(document["paths"][route].is_object(), "{route}");
    }
}

/// Generated clients parse everything else as one JSON value, and fail.
#[test]
fn answers_that_are_neither_json_nor_text_are_binary() {
    let document = document();
    let mut binary = Vec::new();
    for (pattern, path) in document["paths"].as_object().unwrap() {
        for operation in path.as_object().unwrap().values() {
            let Some(content) = operation["responses"]["200"]["content"].as_object() else {
                continue;
            };
            for (media_type, content) in content {
                if media_type != "application/json" && !media_type.starts_with("text/") {
                    assert_eq!(
                        content["schema"],
                        json!({"type": "string", "format": "binary"}),
                        "{pattern} {media_type}"
                    );
                    binary.push(media_type.as_str());
                }
            }
        }
    }
    binary.sort_unstable();
    let lines = "application/x-ndjson";
    assert_eq!(
        binary,
        [lines, lines, "image/bmp", "image/jpeg", "image/png"]
    );
}

#[test]
fn the_contract_check_notices_a_wrong_answer() {
    let document = document();
    let schema = json!({"$ref": "#/components/schemas/StreamUriResponse"});
    let good = json!({
        "ok": true, "warnings": [],
        "data": {"uri": "rtsp://192.0.2.9/", "profile": "p", "media_service": "media1"},
        "meta": {"request_id": "r", "elapsed_ms": 1},
    });
    assert!(violations(&document, &schema, &good).is_empty());
    for (pointer, value) in [
        ("/data/media_service", json!("media3")),
        ("/data/uri", Value::Null),
        ("/data", json!({"uri": "u", "profile": "p"})),
        ("/meta/extra", json!(1)),
    ] {
        let mut bad = good.clone();
        match bad.pointer_mut(pointer) {
            Some(place) => *place = value,
            None => bad["meta"]["extra"] = value,
        }
        assert_eq!(violations(&document, &schema, &bad).len(), 1, "{pointer}");
    }
}

#[tokio::test]
async fn each_profile_gets_its_own_uri_and_image_and_none_is_assumed() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("yard", &camera.url(), Some(PASSWORD));
    let list = service.data("/v1/devices/yard/profiles").await;
    let profiles = list["profiles"].as_array().unwrap();
    let sources: std::collections::BTreeSet<_> = profiles
        .iter()
        .map(|profile| profile["video_source_token"].as_str().unwrap())
        .collect();
    assert_eq!(sources.len(), 2, "the fixture needs two lenses: {list}");
    let (first, last) = (&profiles[0], &profiles[profiles.len() - 1]);
    assert_ne!(first["video"], last["video"]);

    for profile in [first, last] {
        let token = profile["token"].as_str().unwrap();
        let uri = service
            .data(&format!("/v1/devices/yard/stream-uri?profile={token}"))
            .await;
        assert_eq!(uri["uri"], format!("rtsp://192.0.2.9:554/live/{token}"));
        assert_eq!(uri["profile"], token);
        assert_eq!(uri["media_service"], list["media_service"]);
        let image = service
            .request(&format!("/v1/devices/yard/snapshot?profile={token}"))
            .send()
            .await
            .unwrap();
        assert_eq!(image.bytes().await.unwrap(), image_of(token));
    }

    let before = camera.seen().len();
    for endpoint in ["stream-uri", "snapshot"] {
        for query in ["", "?profile=", "?profile=a&profile=b", "?token=x"] {
            let path = format!("/v1/devices/yard/{endpoint}{query}");
            let (status, error) = service.error(&path).await;
            assert_eq!((status, &error["code"]), (400, &json!("INVALID_ARGUMENT")));
        }
    }
    assert_eq!(
        camera.seen().len(),
        before,
        "a 400 must not reach the camera"
    );

    let (status, error) = service
        .error("/v1/devices/yard/stream-uri?profile=absent-31")
        .await;
    assert_eq!((status, &error["code"]), (404, &json!("PROFILE_NOT_FOUND")));
    let (status, error) = service.error("/v1/devices/absent/profiles").await;
    assert_eq!((status, &error["code"]), (404, &json!("DEVICE_NOT_FOUND")));
}

#[tokio::test]
async fn reads_share_a_session_until_the_address_or_password_changes() {
    let first = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("yard", &first.url(), Some(PASSWORD));

    // Also when the first requests arrive together.
    let (one, two) = tokio::join!(
        service.get("/v1/devices/yard/info"),
        service.get("/v1/devices/yard/capabilities"),
    );
    assert_eq!((one.0, two.0), (200, 200));
    service.data("/v1/devices/yard/profiles").await;
    assert_eq!(first.count("GetCapabilities"), 1);

    // A session the camera no longer accepts, for example because its clock
    // was set, is replaced without the caller noticing.
    first
        .mock()
        .inject_fault("GetDeviceInformation", "wsse:FailedAuthentication", "clock");
    service.data("/v1/devices/yard/info").await;
    assert_eq!(first.count("GetCapabilities"), 2);

    first.set_password("changed-41");
    service.login("yard", "changed-41");
    service.data("/v1/devices/yard/info").await;
    assert_eq!(first.count("GetCapabilities"), 3);

    let second = Camera::start(Some("changed-41")).await;
    second
        .mock()
        .device()
        .modify(|state| state.info.model = "Second-42".into());
    let update = DeviceUpdate {
        target: Some(second.url()),
        ..DeviceUpdate::default()
    };
    service.registry.update("yard", update).unwrap();
    let seen = first.seen().len();
    let info = service.data("/v1/devices/yard/info").await;
    assert_eq!(info["model"], "Second-42");
    assert_eq!(first.seen().len(), seen);

    // The camera alone changed: the session is replaced once, then the login
    // is known to be wrong.
    second.set_password("changed-43");
    let (status, error) = service.error("/v1/devices/yard/info").await;
    assert_eq!((status, reason(&error)), (502, "device_auth_rejected"));
}

#[tokio::test]
async fn a_wrong_password_is_tried_once_and_not_again() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("yard", &camera.url(), Some("wrong-51"));

    for round in 0..5 {
        for endpoint in ["info", "profiles", "health", "capabilities"] {
            let (status, error) = service.error(&format!("/v1/devices/yard/{endpoint}")).await;
            assert_eq!(
                (status, reason(&error), &error["retryable"]),
                (502, "device_auth_rejected", &json!(false)),
                "{round} {endpoint}"
            );
        }
    }
    assert_eq!(camera.checked_logins(), 1);

    service.login("yard", PASSWORD);
    service.data("/v1/devices/yard/info").await;
}

#[tokio::test]
async fn a_refused_image_download_pauses_downloads_only() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("yard", &camera.url(), Some(PASSWORD));
    let list = service.data("/v1/devices/yard/profiles").await;
    let token = list["profiles"][0]["token"].as_str().unwrap();
    let path = format!("/v1/devices/yard/snapshot?profile={token}");

    camera.set_image_status(StatusCode::UNAUTHORIZED);
    let (status, error) = service.error(&path).await;
    assert_eq!((status, reason(&error)), (502, "device_auth_rejected"));
    camera.set_image_status(StatusCode::OK);
    assert_eq!(service.error(&path).await.0, 502);
    service.data("/v1/devices/yard/info").await;

    camera.set_image_status(StatusCode::NOT_FOUND);
    camera.set_password("changed-52");
    service.login("yard", "changed-52");
    let (status, error) = service.error(&path).await;
    assert_eq!((status, reason(&error)), (502, "device_response_invalid"));
}

#[tokio::test]
async fn device_failures_say_who_has_to_act() {
    let camera = Camera::start(None).await;
    let service = Service::with(Settings {
        timeout: Duration::from_millis(2500),
        ..Settings::default()
    })
    .await;
    service.register("yard", &camera.url(), None);
    service.data("/v1/devices/yard/info").await;

    camera
        .mock()
        .inject_fault("GetDeviceInformation", "ter:Sensor-61", "text-62");
    let (status, error) = service.error("/v1/devices/yard/info").await;
    assert_eq!((status, reason(&error)), (502, "device_fault"));
    assert_eq!(error["fault"], json!({"code": "ter:Sensor-61"}));
    assert!(!error.to_string().contains("text-62"));

    service.register("locked", &camera.url(), None);
    service
        .registry
        .set_credentials("locked", "admin", "device/locked")
        .unwrap();
    let seen = camera.seen().len();
    let (status, error) = service.error("/v1/devices/locked/info").await;
    assert_eq!((status, reason(&error)), (503, "credential_unavailable"));
    assert_eq!(camera.seen().len(), seen);

    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let target = format!("http://{}/onvif", closed.local_addr().unwrap());
    service.register("silent", &target, None);
    let (status, error) = service.error("/v1/devices/silent/info").await;
    assert_eq!((status, reason(&error)), (504, "device_timeout"));
    drop(closed);
    // Windows retries a refused loopback connection for about two seconds.
    let (status, error) = service.error("/v1/devices/silent/info").await;
    assert_eq!((status, reason(&error)), (502, "device_unreachable"));

    let logged: Vec<_> = service
        .log()
        .into_iter()
        .filter_map(|line| line["reason"].as_str().map(str::to_owned))
        .collect();
    assert_eq!(
        logged,
        [
            "device_fault",
            "credential_unavailable",
            "device_timeout",
            "device_unreachable"
        ]
    );
}

#[tokio::test]
async fn one_slow_camera_does_not_take_the_places_of_the_others() {
    let slow = Camera::start(None).await;
    let quick = Camera::start(None).await;
    let service = Service::with(Settings {
        max_per_device: 2,
        max_concurrent: 3,
        ..Settings::default()
    })
    .await;
    service.register("slow", &slow.url(), None);
    service.register("quick", &quick.url(), None);
    service.data("/v1/devices/slow/info").await;
    service.data("/v1/devices/quick/info").await;

    slow.set_delay(Duration::from_secs(7));
    let started = Instant::now();
    let slow_reads =
        futures::future::join_all((0..6).map(|_| service.get("/v1/devices/slow/info")));
    let quick_reads = async {
        tokio::time::sleep(Duration::from_millis(300)).await;
        for _ in 0..5 {
            service.data("/v1/devices/quick/info").await;
        }
        started.elapsed()
    };
    let (answers, quick_done) = tokio::join!(slow_reads, quick_reads);
    assert!(quick_done < Duration::from_secs(4), "{quick_done:?}");
    assert_eq!(slow.most_running(), 2);

    let (done, busy): (Vec<_>, Vec<_>) =
        answers.into_iter().partition(|(status, _)| *status == 200);
    assert_eq!((done.len(), busy.len()), (2, 4));
    for (status, body) in busy {
        assert_eq!((status, reason(&body["error"])), (503, "busy"));
        assert_eq!(body["error"]["retryable"], true);
    }
}

#[tokio::test]
async fn only_this_machine_with_the_token_is_admitted() {
    let camera = Camera::start(None).await;
    let service = Service::start().await;
    service.register("yard", &camera.url(), None);
    let url = format!("{}/v1/devices/yard/info", service.server.url());
    let http = reqwest::Client::new();

    for authorization in [
        None,
        Some("Bearer wrong-token-71-abcdef".to_owned()),
        Some(format!("Basic {TOKEN}")),
        Some(format!("Bearer {TOKEN}x")),
        Some(TOKEN.to_owned()),
    ] {
        let mut request = http.get(&url);
        if let Some(value) = &authorization {
            request = request.header("Authorization", value);
        }
        let response = request.send().await.unwrap();
        assert_eq!(response.headers()["www-authenticate"], "Bearer");
        let (status, body) = check("/v1/devices/yard/info", response).await;
        assert_eq!(
            (status, &body["error"]["code"]),
            (401, &json!("UNAUTHORIZED"))
        );
    }
    // An unknown path does not tell a stranger that it is unknown.
    let response = http.get(format!("{}/v1/nothing", service.server.url()));
    assert_eq!(response.send().await.unwrap().status(), 401);

    for host in [
        "attacker.example",
        "127.0.0.1.attacker.example:80",
        "192.0.2.1",
        "",
    ] {
        let request = service.request("/v1/devices/yard/info");
        let response = request.header("Host", host).send().await.unwrap();
        // hyper itself refuses an empty Host.
        assert!(matches!(response.status().as_u16(), 421 | 400), "{host}");
    }
    for host in ["localhost", "LOCALHOST:1", "127.0.0.1", "[::1]:9"] {
        let request = service.request("/healthz").header("Host", host);
        assert_eq!(request.send().await.unwrap().status(), 200, "{host}");
    }
    assert!(camera.seen().is_empty());

    let alive = http.get(format!("{}/healthz", service.server.url()));
    let (status, body) = check("/healthz", alive.send().await.unwrap()).await;
    assert_eq!((status, body), (200, json!({"status": "ok"})));

    let (status, body) = service.get("/v1/nothing").await;
    assert_eq!((status, &body["error"]["code"]), (404, &json!("NOT_FOUND")));
    let posted = http.post(&url).bearer_auth(TOKEN).send().await.unwrap();
    let (status, body) = check("/v1/devices/yard/info", posted).await;
    assert_eq!(
        (status, &body["error"]["code"]),
        (405, &json!("METHOD_NOT_ALLOWED"))
    );
}

#[tokio::test]
async fn a_public_address_and_a_weak_token_are_refused_at_startup() {
    let directory = tempfile::tempdir().unwrap();
    for listen in ["0.0.0.0:0", "192.0.2.1:0", "[::]:0"] {
        let application = Application::with_stores(
            RegistryStore::at(directory.path()),
            std::sync::Arc::new(MemoryCredentialStore::default()),
        );
        let error = Server::start(
            Cameras::registered(application),
            ExecutionOptions::default(),
            ServeOptions {
                listen: listen.parse().unwrap(),
                encryption: Encryption::None,
                allowed_hosts: vec!["cameras.example".to_owned()],
                token: SecretString::new(TOKEN).unwrap(),
                max_per_device: 1,
                max_concurrent: 1,
                log: None,
            },
        )
        .await
        .err()
        .unwrap();
        assert!(error.message.contains("--tls-cert"), "{listen}");
    }

    let file = directory.path().join("token");
    assert!(load_token(&file).unwrap_err().message.contains("missing"));
    for weak in [
        "",
        "\n",
        "fifteen-letters",
        "has a space in the middle",
        "two-lines-of\ntext-here",
    ] {
        std::fs::write(&file, weak).unwrap();
        let error = load_token(&file).unwrap_err();
        assert!(weak.len() < 5 || !error.message.contains(weak));
    }
    std::fs::write(&file, format!("{TOKEN}\r\n")).unwrap();
    assert_eq!(load_token(&file).unwrap().expose_secret(), TOKEN);
}

#[tokio::test]
async fn answers_and_logs_hold_no_secret() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("yard", &camera.url(), Some(PASSWORD));
    let token = service.data("/v1/devices/yard/profiles").await["profiles"][0]["token"]
        .as_str()
        .unwrap()
        .to_owned();

    let mut answers = String::new();
    for path in [
        "/v1/devices".to_owned(),
        "/v1/devices/yard".into(),
        "/v1/devices/yard/info".into(),
        "/v1/devices/yard/capabilities".into(),
        "/v1/devices/yard/health".into(),
        format!("/v1/devices/yard/stream-uri?profile={token}"),
        "/v1/devices/yard/stream-uri?profile=misplaced-81".into(),
        format!("/v1/devices/{PASSWORD}/stream-uri"),
        format!("/v1/devices/{PASSWORD}"),
        format!("/v1/{PASSWORD}/{TOKEN}"),
    ] {
        answers += &service.get(&path).await.1.to_string();
    }
    let device = service.data("/v1/devices/yard").await;
    assert_eq!(device["has_credentials"], true);
    assert!(answers.contains("rtsp://192.0.2.9:554/live/"));

    let log = service.log();
    let lines = serde_json::to_string(&log).unwrap();
    for (place, text) in [("answer", &answers), ("log", &lines)] {
        for secret in [PASSWORD, TOKEN, "admin", "device/yard"] {
            let found = text.find(secret);
            let around = found.map(|at| &text[at.saturating_sub(60)..(at + 60).min(text.len())]);
            assert_eq!(around, None, "{place} holds {secret}");
        }
    }
    for secret in ["misplaced-81", "192.0.2.9", "127.0.0.1"] {
        assert!(!lines.contains(secret), "log holds {secret}");
    }
    let line = log
        .iter()
        .find(|line| line["endpoint"] == "/v1/devices/{id}/info")
        .unwrap();
    assert_eq!(
        (&line["method"], &line["device_id"], &line["status"]),
        (&json!("GET"), &json!("yard"), &json!(200))
    );
    assert!(line["request_id"].is_string() && line["elapsed_ms"].is_u64());
}

#[tokio::test]
async fn health_reports_failed_checks_as_a_result() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("yard", &camera.url(), Some(PASSWORD));
    camera
        .mock()
        .inject_fault("GetDNS", "ter:Broken-91", "resolver text 92");
    let health = service.data("/v1/devices/yard/health").await;
    assert_eq!(health["healthy"], false);
    let checks = health["checks"].as_array().unwrap();
    let resolver = checks
        .iter()
        .find(|check| check["id"] == "get_dns")
        .unwrap();
    assert_eq!(
        (&resolver["status"], &resolver["category"]),
        (&json!("fail"), &json!("network"))
    );
    assert!(resolver["detail"].as_str().unwrap().contains("Broken-91"));
    let failed = checks.iter().filter(|check| check["status"] == "fail");
    assert_eq!(health["summary"]["failed"], failed.count());
    let total: u64 = ["passed", "warned", "failed", "skipped"]
        .iter()
        .map(|name| health["summary"][*name].as_u64().unwrap())
        .sum();
    assert_eq!(total, checks.len() as u64);
}
