//! Control of simulated cameras, seen from the service and from a client that
//! connects to a camera itself.

use std::fs;

use axum::http::Method;
use oxvif::{OnvifClient, OnvifError, soap::SoapError};
use oxvif_cli::{
    ExecutionOptions, SecretString,
    serve::{Cameras, Encryption, ServeOptions, Server},
};
use reqwest::RequestBuilder;
use serde_json::{Value, json};

use crate::support::{EventStream, Service, TOKEN, check_method, document};

/// Two simulated cameras behind a service.
struct Mock {
    server: Server,
    http: reqwest::Client,
}

impl Mock {
    async fn start() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let manifest = directory.path().join("fleet.toml");
        let content = "schema_version = 1\n[[devices]]\nid = 'gate'\nmodel = 'Dome-51'\n[[devices]]\nid = 'yard'\n";
        fs::write(&manifest, content).unwrap();
        let server = Server::start(
            Cameras::mock(&manifest).await.unwrap(),
            ExecutionOptions::default(),
            ServeOptions {
                listen: "127.0.0.1:0".parse().unwrap(),
                encryption: Encryption::None,
                allowed_hosts: Vec::new(),
                token: SecretString::new(TOKEN).unwrap(),
                max_per_device: 2,
                max_concurrent: 32,
                log: None,
            },
        )
        .await
        .unwrap();
        Self {
            server,
            http: reqwest::Client::new(),
        }
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http
            .request(method, format!("{}{path}", self.server.url()))
            .bearer_auth(TOKEN)
    }

    async fn send(&self, method: Method, path: &str, body: Option<&Value>) -> (u16, Value) {
        let mut request = self.request(method.clone(), path);
        if let Some(body) = body {
            request = request
                .header("content-type", "application/json")
                .body(body.to_string());
        }
        check_method(&method, path, request.send().await.unwrap()).await
    }

    async fn done(&self, method: Method, path: &str, body: Option<&Value>) {
        let (status, answer) = self.send(method, path, body).await;
        assert_eq!(status, 204, "{path}: {answer}");
    }

    async fn data(&self, path: &str) -> Value {
        let (status, mut body) = self.send(Method::GET, path, None).await;
        assert_eq!(status, 200, "{path}: {body}");
        body["data"].take()
    }

    /// The program under test: it knows only the address of the camera.
    async fn client(&self, id: &str) -> OnvifClient {
        let device = self.data(&format!("/v1/devices/{id}")).await;
        OnvifClient::new(device["target"].as_str().unwrap())
            .with_credentials("tester-52", "pass-53")
    }

    async fn last_request(&self, id: &str) -> String {
        let recorded = self.data(&format!("/v1/mock/devices/{id}/requests")).await;
        let requests = recorded["requests"].as_array().unwrap();
        requests.last().unwrap()["body"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn actions(&self, id: &str) -> Vec<String> {
        let recorded = self.data(&format!("/v1/mock/devices/{id}/requests")).await;
        assert_eq!(recorded["dropped"], 0);
        let requests = recorded["requests"].as_array().unwrap();
        let name = |request: &Value| {
            let action = request["action"].as_str().unwrap();
            action.rsplit('/').next().unwrap().to_owned()
        };
        requests.iter().map(name).collect()
    }
}

const RESET: &str = "/v1/mock/reset";
const STATE: &str = "/v1/mock/devices/gate/state";
const FAULTS: &str = "/v1/mock/devices/gate/faults";
const REQUESTS: &str = "/v1/mock/devices/gate/requests";
const INPUT: &str = "/v1/mock/devices/gate/digital-inputs/DigitalInput_1";

#[tokio::test]
async fn a_test_prepares_a_camera_and_the_next_one_finds_no_trace() {
    let mock = Mock::start().await;
    let client = mock.client("gate").await;
    let other = mock.client("yard").await;

    let mut state = mock.data(STATE).await;
    assert_eq!(state["info"]["model"], "Dome-51");
    state["info"]["model"] = json!("Prepared-54");
    mock.done(Method::PUT, STATE, Some(&state)).await;
    let fault = json!({"action": "GetHostname", "code": "s:Receiver", "reason": "injected-55"});
    mock.done(Method::POST, FAULTS, Some(&fault)).await;

    assert_eq!(client.get_device_info().await.unwrap().model, "Prepared-54");
    let error = client.get_hostname().await.unwrap_err();
    assert!(
        matches!(&error, OnvifError::Soap(SoapError::Fault { reason, .. }) if reason == "injected-55"),
        "{error:?}"
    );
    client.get_hostname().await.unwrap();
    assert_eq!(
        mock.actions("gate").await,
        ["GetDeviceInformation", "GetHostname", "GetHostname"]
    );
    let recorded = mock.data(REQUESTS).await.to_string();
    assert!(recorded.contains("tester-52") && recorded.contains("[masked]"));
    assert_eq!(mock.actions("yard").await, [""; 0]);

    // One that is left over must not hit the next test.
    mock.done(Method::POST, FAULTS, Some(&fault)).await;
    client.set_hostname("renamed-56").await.unwrap();
    other.set_hostname("renamed-57").await.unwrap();
    mock.done(Method::POST, RESET, None).await;

    assert_eq!(mock.actions("gate").await, [""; 0]);
    assert_eq!(client.get_device_info().await.unwrap().model, "Dome-51");
    for (client, name) in [(&client, "gate"), (&other, "yard")] {
        let hostname = client.get_hostname().await.unwrap().name;
        assert_eq!(hostname.as_deref(), Some(name));
    }
    mock.done(Method::DELETE, REQUESTS, None).await;
    assert_eq!(mock.actions("gate").await, [""; 0]);
    mock.done(Method::POST, FAULTS, Some(&fault)).await;
    mock.done(Method::DELETE, FAULTS, None).await;
    client.get_hostname().await.unwrap();
}

#[tokio::test]
async fn the_service_itself_sees_a_new_state_at_once() {
    let mock = Mock::start().await;
    let info = "/v1/devices/gate/info";
    assert_eq!(mock.data(info).await["model"], "Dome-51");
    assert!(mock.last_request("gate").await.contains(">admin</"));

    // TOML is what a state file holds; what it leaves out has its default.
    let mut state = oxvif::mock::DeviceState::default();
    state.info.model = "FromToml-61".into();
    state.users.truncate(1);
    state.users[0].username = "chief-58".into();
    state.users[0].password = "chief-pass-59".into();
    let request = mock
        .request(Method::PUT, STATE)
        .header("content-type", "application/toml")
        .body(toml::to_string(&state).unwrap());
    let (status, _) = check_method(&Method::PUT, STATE, request.send().await.unwrap()).await;
    assert_eq!(status, 204);
    assert_eq!(mock.data(info).await["model"], "FromToml-61");
    let body = mock.last_request("gate").await;
    assert!(body.contains("chief-58") && !body.contains("chief-pass-59"));

    // Without an administrator, the registry has no login to use.
    let mut state = mock.data(STATE).await;
    state["users"] = json!([]);
    mock.done(Method::PUT, STATE, Some(&state)).await;
    let device = "/v1/devices/gate";
    assert_eq!(mock.data(device).await["has_credentials"], false);
    mock.done(Method::POST, RESET, None).await;
    assert_eq!(mock.data(device).await["has_credentials"], true);
    assert_eq!(mock.data(info).await["model"], "Dome-51");
    assert!(mock.last_request("gate").await.contains(">admin</"));

    // The pause after a refused login does not outlast the test that caused it.
    let refusal = json!({"action": "GetDeviceInformation", "code": "ter:NotAuthorized"});
    mock.done(Method::POST, RESET, None).await;
    mock.done(Method::POST, FAULTS, Some(&refusal)).await;
    for _ in 0..2 {
        let (status, answer) = mock.send(Method::GET, info, None).await;
        assert_eq!(
            (status, &answer["error"]["reason"]),
            (502, &json!("device_auth_rejected"))
        );
    }
    mock.done(Method::POST, RESET, None).await;
    assert_eq!(mock.data(info).await["model"], "Dome-51");
}

#[tokio::test]
async fn a_digital_input_becomes_an_event_and_a_reset_a_gap() {
    let mock = Mock::start().await;
    let request = mock.request(Method::GET, "/v1/devices/gate/events");
    let mut events = EventStream::of(request).await;
    events.next().await.unwrap();
    mock.done(Method::POST, INPUT, Some(&json!({"state": "pulse"})))
        .await;
    for value in ["true", "false"] {
        let input = events
            .until_match("the input event", |record| {
                record.data["topic"] == "tns1:Device/Trigger/DigitalInput"
            })
            .await
            .pop()
            .unwrap();
        assert_eq!(input.data["source"][0]["value"], "DigitalInput_1");
        assert_eq!(input.data["data"][0]["value"], value);
    }
    let active = json!({"state": "active"});
    mock.done(Method::POST, INPUT, Some(&active)).await;
    let state = mock.data(STATE).await;
    assert_eq!(state["digital_inputs"][0]["logical_state"], "active");

    mock.done(Method::POST, RESET, None).await;
    let gap = events.until("event_gap").await;
    assert_eq!(gap.last().unwrap().data["reason"], "subscription_lost");
    events.until("event_resumed").await;
}

#[tokio::test]
async fn wrong_control_requests_name_the_mistake_and_change_nothing() {
    let mock = Mock::start().await;
    let before = mock.data(STATE).await;
    let secret = json!({"users": "secret-60"});
    for (method, path, body) in [
        (Method::PUT, STATE, &secret),
        (Method::POST, FAULTS, &json!({})),
        (Method::POST, FAULTS, &json!({"action": ""})),
        (Method::POST, FAULTS, &json!({"action": "X", "coed": "s:R"})),
        (Method::POST, INPUT, &json!({"state": "open"})),
    ] {
        let (status, answer) = mock.send(method, path, Some(body)).await;
        assert_eq!(
            (status, &answer["error"]["code"]),
            (400, &json!("INVALID_ARGUMENT")),
            "{path} {body}"
        );
        assert!(!answer.to_string().contains("secret-60"));
    }
    let active = json!({"state": "active"});
    let unknown_input = INPUT.replace("DigitalInput_1", "DigitalInput_9");
    let (status, answer) = mock.send(Method::POST, &unknown_input, Some(&active)).await;
    assert_eq!(
        (status, &answer["error"]["code"]),
        (404, &json!("DIGITAL_INPUT_NOT_FOUND"))
    );
    for (method, path, body) in [
        (Method::GET, STATE, None),
        (Method::PUT, STATE, Some(&before)),
        (Method::POST, INPUT, Some(&active)),
        (Method::GET, REQUESTS, None),
    ] {
        let path = path.replace("gate", "cellar");
        let (status, answer) = mock.send(method, &path, body).await;
        assert_eq!(
            (status, &answer["error"]["code"]),
            (404, &json!("DEVICE_NOT_FOUND"))
        );
    }
    for (content_type, body) in [
        ("text/plain", "{}"),
        ("application/toml", "users = 'secret-60'"),
    ] {
        let request = mock.request(Method::PUT, STATE);
        let request = request.header("content-type", content_type).body(body);
        let (status, answer) =
            check_method(&Method::PUT, STATE, request.send().await.unwrap()).await;
        assert_eq!(status, 400, "{content_type}");
        assert!(!answer.to_string().contains("secret-60"));
    }
    assert_eq!(mock.data(STATE).await, before);
    mock.client("gate").await.get_hostname().await.unwrap();
}

#[tokio::test]
async fn real_cameras_have_no_control_endpoints() {
    let service = Service::start().await;
    let http = reqwest::Client::new();
    let document = document();
    let mut paths = 0;
    for (path, methods) in document["paths"].as_object().unwrap() {
        if !path.starts_with("/v1/mock/") {
            continue;
        }
        paths += 1;
        let url = path
            .replace("{id}", "gate")
            .replace("{token}", "DigitalInput_1");
        for method in [Method::GET, Method::POST, Method::PUT, Method::DELETE] {
            let request = http
                .request(method.clone(), format!("{}{url}", service.server.url()))
                .bearer_auth(TOKEN);
            let answer = request.send().await.unwrap();
            assert_eq!(answer.status(), 404, "{method} {url}");
            let body: Value = serde_json::from_str(&answer.text().await.unwrap()).unwrap();
            assert_eq!(body["error"]["code"], "NOT_FOUND");
        }
        assert!(!methods.as_object().unwrap().is_empty());
    }
    assert_eq!(paths, 5);

    // They need the token like all others.
    let mock = Mock::start().await;
    let url = format!("{}{RESET}", mock.server.url());
    assert_eq!(http.post(url).send().await.unwrap().status(), 401);
}

/// A manifest with one camera, and the service over it.
async fn cameras(directory: &std::path::Path, device: &str) -> Result<Cameras, String> {
    let manifest = directory.join("fleet.toml");
    let content = format!("schema_version = 1\n[[devices]]\nid = 'gate'\n{device}\n");
    fs::write(&manifest, content).unwrap();
    let started = Cameras::mock(&manifest).await;
    started.map_err(|error| error.message)
}

#[tokio::test]
async fn a_camera_serves_its_video_at_the_rtsp_port_of_the_manifest() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    // A port that was free a moment ago.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let directory = tempfile::tempdir().unwrap();
    let cameras = cameras(directory.path(), &format!("rtsp_port = {port}")).await;
    let _cameras = cameras.unwrap();

    let address = format!("rtsp://127.0.0.1:{port}/mock/stream/Profile_1");
    let mut player = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let request = format!("DESCRIBE {address} RTSP/1.0\r\nCSeq: 71\r\n\r\n");
    player.write_all(request.as_bytes()).await.unwrap();
    let mut answer = String::new();
    while !answer.contains("a=rtpmap:") {
        let mut part = [0; 2048];
        let read = player.read(&mut part).await.unwrap();
        assert_ne!(read, 0, "the answer ended early: {answer}");
        answer.push_str(std::str::from_utf8(&part[..read]).unwrap());
    }
    assert!(answer.starts_with("RTSP/1.0 200 OK\r\n"), "{answer}");
    for part in [
        format!("\r\nContent-Base: {address}/\r\n"),
        "\r\nCSeq: 71\r\n".into(),
        "\r\na=rtpmap:96 H264/90000".into(),
    ] {
        assert!(answer.contains(&part), "{part}: {answer}");
    }
}

#[tokio::test]
async fn a_video_file_is_looked_for_beside_the_manifest_and_must_play() {
    let directory = tempfile::tempdir().unwrap();
    fs::create_dir(directory.path().join("films")).unwrap();
    // As the manifest writes it. `Path::join` keeps the separator it is given.
    let film = directory.path().join("films/minutes-72.mp4");
    fs::write(&film, "These are the minutes of a meeting, not a film.").unwrap();

    let device = "video_file = 'films/minutes-72.mp4'";
    let error = cameras(directory.path(), device).await.err().unwrap();
    assert_eq!(
        error,
        format!(
            "Mock fleet: startup failed: video file {}: the box at byte 0 does not fit the file: \
             not an MP4 or MOV file, or a damaged one",
            film.display()
        )
    );
    // Without the file the reason is another one, so the path was the right one.
    fs::remove_file(&film).unwrap();
    let error = cameras(directory.path(), device).await.err().unwrap();
    assert!(
        error.starts_with(&format!(
            "Mock fleet: startup failed: video file {}: ",
            film.display()
        )) && !error.contains("does not fit"),
        "{error}"
    );
}
