//! What a service needs beyond one developer's machine: encryption, checks of many
//! cameras at once, and counters.

use std::{
    fs,
    time::{Duration, Instant},
};

use oxvif_cli::{
    DeviceFilter, MatchMode, NewGroup, NewSavedView,
    serve::{Certificate, Encryption},
};
use serde_json::{Value, json};

use crate::support::{
    Camera, EventStream, PASSWORD, Service, Settings, TOKEN, check, document, violations,
};

#[tokio::test]
async fn a_certificate_encrypts_every_connection() {
    let directory = tempfile::tempdir().unwrap();
    let (chain, key) = (
        directory.path().join("cert.pem"),
        directory.path().join("key.pem"),
    );
    let name = "Cameras.example";
    let certified = rcgen::generate_simple_self_signed(vec![name.to_lowercase()]).unwrap();
    fs::write(&chain, certified.cert.pem()).unwrap();
    fs::write(&key, certified.signing_key.serialize_pem()).unwrap();
    let service = Service::with(Settings {
        encryption: Encryption::Certificate(Certificate::load(&chain, &key).unwrap()),
        allowed_hosts: vec![name.to_owned()],
        ..Settings::default()
    })
    .await;
    let url = service.server.url().to_owned();
    let port = url.rsplit(':').next().unwrap().parse().unwrap();
    assert_eq!(url, format!("https://{name}:{port}"));
    assert!(service.server.ready_line().contains(&url));

    let client = |trusted: bool| {
        let address = std::net::SocketAddr::from(([127, 0, 0, 1], port));
        let mut client = reqwest::Client::builder().resolve(&name.to_lowercase(), address);
        if trusted {
            let pem = certified.cert.pem();
            let authority = reqwest::Certificate::from_pem(pem.as_bytes()).unwrap();
            client = client.add_root_certificate(authority);
        }
        client.build().unwrap()
    };
    let list = format!("{url}/v1/devices");
    let answer = client(true)
        .get(&list)
        .bearer_auth(TOKEN)
        .send()
        .await
        .unwrap();
    assert_eq!(check("/v1/devices", answer).await.0, 200);
    assert!(client(false).get(&list).send().await.is_err());
    // A name that was not allowed, over a valid connection.
    let request = client(true).get(&list).bearer_auth(TOKEN);
    let other = request
        .header("Host", "other.example")
        .send()
        .await
        .unwrap();
    assert_eq!(check("/v1/devices", other).await.0, 421);
    // Without encryption there is no answer to read.
    let plain = format!("http://127.0.0.1:{port}/healthz");
    assert!(reqwest::get(plain).await.is_err());
}

#[test]
fn an_unusable_certificate_is_named_without_its_content() {
    let directory = tempfile::tempdir().unwrap();
    let write = |name: &str, content: &str| {
        let path = directory.path().join(name);
        fs::write(&path, content).unwrap();
        path
    };
    let pair = || rcgen::generate_simple_self_signed(vec!["a.example".into()]).unwrap();
    let (one, other) = (pair(), pair());
    let chain = write("cert.pem", &one.cert.pem());
    let key = write("key.pem", &one.signing_key.serialize_pem());
    let other_key = write("other.pem", &other.signing_key.serialize_pem());
    let broken = write("broken.pem", "-----BEGIN PRIVATE KEY-----\nsecret-key-91");
    let absent = directory.path().join("absent.pem");
    assert!(Certificate::load(&chain, &key).is_ok());
    for (chain, key, expected) in [
        (&absent, &key, "Cannot read the TLS certificate file"),
        (&chain, &absent, "Cannot read the TLS key file"),
        (&key, &key, "no PEM certificate"),
        (&chain, &chain, "no unencrypted PEM private key"),
        (&chain, &broken, "no unencrypted PEM private key"),
        (&chain, &other_key, "cannot be used together"),
    ] {
        let message = Certificate::load(chain, key).err().unwrap().message;
        assert!(message.contains(expected), "{expected}: {message}");
        assert!(!message.contains("secret-key-91"));
    }
}

/// Lines of a batch answer by device, each checked against the contract.
fn lines(text: &str) -> Vec<(String, Value)> {
    let document = document();
    text.lines()
        .map(|line| {
            let line: Value = serde_json::from_str(line).unwrap();
            let name = if line["ok"] == true {
                "DeviceHealthResponse"
            } else {
                "ErrorResponse"
            };
            let schema = json!({ "$ref": format!("#/components/schemas/{name}") });
            assert_eq!(violations(&document, &schema, &line), [""; 0], "{line}");
            (line["meta"]["device_id"].as_str().unwrap().to_owned(), line)
        })
        .collect()
}

fn group(service: &Service, id: &str, members: &[&str]) {
    let group = NewGroup {
        id: id.into(),
        name: None,
    };
    service.registry.create_group(group).unwrap();
    for member in members {
        service
            .registry
            .add_group_member(id, member, member)
            .unwrap();
    }
}

#[tokio::test]
async fn one_request_checks_a_group_or_view_and_reports_each_camera() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("yard", &camera.url(), Some(PASSWORD));
    service.register("locked", &camera.url(), Some("wrong-92"));
    service.register("alone", &camera.url(), Some(PASSWORD));
    group(&service, "outside", &["yard", "locked"]);
    group(&service, "nobody", &[]);
    let filter: DeviceFilter = "id=alone".parse().unwrap();
    let view = NewSavedView {
        id: "rest".into(),
        name: None,
        filters: vec![filter],
        match_mode: MatchMode::All,
    };
    service.registry.create_view(view).unwrap();

    let answer = service
        .request("/v1/groups/outside/health")
        .send()
        .await
        .unwrap();
    assert_eq!(answer.status(), 200);
    assert_eq!(answer.headers()["content-type"], "application/x-ndjson");
    let mut answers = lines(&answer.text().await.unwrap());
    answers.sort_by(|a, b| a.0.cmp(&b.0));
    let [(locked, refusal), (yard, health)] = &answers[..] else {
        panic!("{answers:?}");
    };
    assert_eq!((locked.as_str(), yard.as_str()), ("locked", "yard"));
    assert_eq!(refusal["error"]["reason"], "device_auth_rejected");
    let single = service.data("/v1/devices/yard/health").await;
    assert_eq!(health["data"]["counts"], single["counts"]);
    assert_eq!(refusal["meta"]["request_id"], health["meta"]["request_id"]);

    let answer = service
        .request("/v1/views/rest/health")
        .send()
        .await
        .unwrap();
    let answers = lines(&answer.text().await.unwrap());
    assert_eq!(answers.len(), 1);
    assert_eq!(
        (answers[0].0.as_str(), &answers[0].1["ok"]),
        ("alone", &json!(true))
    );
    let empty = service
        .request("/v1/groups/nobody/health")
        .send()
        .await
        .unwrap();
    assert_eq!(
        (empty.status().as_u16(), empty.text().await.unwrap()),
        (200, String::new())
    );

    for (path, code) in [
        ("/v1/groups/rest/health", "GROUP_NOT_FOUND"),
        ("/v1/groups/No%20ID/health", "GROUP_NOT_FOUND"),
        ("/v1/views/outside/health", "VIEW_NOT_FOUND"),
        ("/v1/views/%FF/health", "VIEW_NOT_FOUND"),
    ] {
        let (status, error) = service.error(path).await;
        assert_eq!((status, &error["code"]), (404, &json!(code)), "{path}");
    }
}

#[tokio::test]
async fn a_group_leaves_places_for_others_and_waits_for_its_own() {
    let camera = Camera::start(None).await;
    let service = Service::with(Settings {
        max_per_device: 1,
        max_concurrent: 2,
        ..Settings::default()
    })
    .await;
    let members = ["one", "two", "three"];
    for id in members {
        service.register(id, &camera.url(), None);
    }
    group(&service, "all", &members);
    let check_all = || async {
        let request = service.request("/v1/groups/all/health");
        let answers = lines(&request.send().await.unwrap().text().await.unwrap());
        assert_eq!(answers.len(), 3);
        assert!(answers.iter().all(|(_, line)| line["ok"] == true));
    };
    let running = || async {
        let text = service.request("/metrics").send().await.unwrap();
        let text = text.text().await.unwrap();
        let name = "oxvif_device_requests_running ";
        let value = text.lines().find_map(|line| line.strip_prefix(name));
        value.unwrap().parse::<usize>().unwrap()
    };

    // One request holds the only place of a member for longer than another single
    // request would wait.
    camera.set_delay(Duration::from_millis(5500));
    let holder = async { service.data("/v1/devices/one/info").await };
    let started = Instant::now();
    let checks = async {
        while camera.most_running() == 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        camera.set_delay(Duration::ZERO);
        check_all().await;
        assert!(started.elapsed() > Duration::from_millis(5500));
    };
    tokio::join!(holder, checks);

    camera.set_delay(Duration::from_millis(100));
    let others = async {
        for _ in 0..4 {
            tokio::time::sleep(Duration::from_millis(100)).await;
            assert_eq!(running().await, 1);
        }
    };
    tokio::join!(check_all(), others);

    // A client that leaves does not keep the cameras busy.
    let request = service.request("/v1/groups/all/health");
    let mut answer = request.send().await.unwrap();
    answer.chunk().await.unwrap().unwrap();
    drop(answer);
    let idle = async {
        while running().await > 0 {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    };
    let idle = tokio::time::timeout(Duration::from_millis(300), idle).await;
    idle.expect("the checks go on");
}

#[tokio::test]
async fn counters_show_failing_cameras_and_no_address() {
    let camera = Camera::start(Some(PASSWORD)).await;
    let service = Service::start().await;
    service.register("yard", &camera.url(), Some(PASSWORD));
    service.register("locked", &camera.url(), Some("wrong-93"));
    group(&service, "all", &["yard", "locked"]);
    service.data("/v1/devices/yard/info").await;
    service.data("/v1/devices/yard").await;
    service.error("/v1/devices/locked/info").await;
    service.error("/v1/devices/locked/profiles").await;
    service.error("/v1/devices/secret-94/info").await;
    service.error("/v1/secret-95").await;
    let batch = service
        .request("/v1/groups/all/health")
        .send()
        .await
        .unwrap();
    batch.text().await.unwrap();
    let mut events = EventStream::open(&service, "yard", None).await;
    events.next().await.unwrap();

    let answer = service.request("/metrics").send().await.unwrap();
    let content_type = answer.headers()["content-type"].to_str().unwrap();
    assert_eq!(content_type, "text/plain; version=0.0.4; charset=utf-8");
    let text = answer.text().await.unwrap();
    for line in [
        r#"oxvif_http_requests_total{endpoint="/v1/devices/{id}/info",status="200"} 1"#,
        r#"oxvif_http_requests_total{endpoint="/v1/devices/{id}/info",status="404"} 1"#,
        r#"oxvif_http_requests_total{endpoint="/v1/devices/{id}/info",status="502"} 1"#,
        r#"oxvif_http_requests_total{endpoint="unknown",status="404"} 1"#,
        r#"oxvif_http_request_duration_seconds_count{endpoint="/v1/devices/{id}/info"} 3"#,
        // Its own request, its place in a group, and the event stream. Reading the
        // registry does not count.
        r#"oxvif_device_requests_total{device_id="yard",result="ok"} 3"#,
        r#"oxvif_device_requests_total{device_id="locked",result="device_auth_rejected"} 3"#,
        "oxvif_device_requests_running 0",
        r#"oxvif_event_clients{device_id="yard"} 1"#,
        r#"oxvif_event_gaps_total{device_id="yard"} 0"#,
    ] {
        assert!(text.lines().any(|found| found == line), "{line}\n{text}");
    }
    assert!(!text.contains("secret-9") && !text.contains("127.0.0.1"));
    let sum = r#"oxvif_http_request_duration_seconds_sum{endpoint="/v1/devices/{id}/info"} "#;
    let sum = text
        .lines()
        .find_map(|line| line.strip_prefix(sum))
        .unwrap();
    assert!(sum.parse::<f64>().unwrap() > 0.0, "{sum}");

    // Every sample belongs to the family announced last, as the format demands.
    let mut family = "";
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("# TYPE ") {
            family = rest.split(' ').next().unwrap();
        } else if !line.starts_with('#') {
            assert!(line.starts_with(family), "{family}: {line}");
        }
    }
    let http = reqwest::Client::new();
    let url = format!("{}/metrics", service.server.url());
    assert_eq!(http.get(url).send().await.unwrap().status(), 401);
}
