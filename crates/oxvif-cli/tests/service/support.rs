//! A camera whose traffic a test can see, and a service in front of it.

use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, Method, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use oxvif::mock::{DeviceState, MockServer};
use oxvif_cli::{
    Application, CommandRequest, CredentialStore, DeviceIdRequest, ExecutionOptions,
    MemoryCredentialStore, NewDevice, RegistryStore, SecretString, credential_reference,
    serve::{Cameras, Encryption, ServeOptions, Server},
};
use serde_json::{Value, json};

pub const TOKEN: &str = "service-token-4f1c";
pub const PASSWORD: &str = "camera-secret-7702";

/// One SOAP request as the camera received it.
#[derive(Clone)]
pub struct Seen {
    pub action: String,
    pub body: String,
}

struct Shared {
    upstream: MockServer,
    /// Answers what needs no login, see [`is_open`].
    open: MockServer,
    base: String,
    http: reqwest::Client,
    seen: Mutex<Vec<Seen>>,
    delay_ms: AtomicU64,
    running: AtomicUsize,
    most_running: AtomicUsize,
    image_status: Mutex<StatusCode>,
    is_down: AtomicBool,
}

/// A proxy in front of the oxvif mock. It records requests, can be slow, and
/// answers media URIs per profile, which the mock itself does not.
#[derive(Clone)]
pub struct Camera(Arc<Shared>);

struct Running<'a>(&'a Shared);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.running.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Camera {
    pub async fn start(password: Option<&str>) -> Self {
        let mut state = DeviceState::default();
        if let Some(password) = password {
            state.users[0].password = password.to_owned();
        }
        let upstream = MockServer::builder()
            .initial_state(state)
            .enforce_auth(password.is_some())
            .start()
            .await
            .unwrap();
        let open = MockServer::builder().start().await.unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let camera = Self(Arc::new(Shared {
            upstream,
            open,
            base: format!("http://{}", listener.local_addr().unwrap()),
            http: reqwest::Client::new(),
            seen: Mutex::default(),
            delay_ms: AtomicU64::new(0),
            running: AtomicUsize::new(0),
            most_running: AtomicUsize::new(0),
            image_status: Mutex::new(StatusCode::OK),
            is_down: AtomicBool::new(false),
        }));
        let router = Router::new().fallback(forward).with_state(camera.clone());
        tokio::spawn(async move { axum::serve(listener, router).await });
        camera
    }

    pub fn url(&self) -> String {
        format!("{}/onvif/device", self.0.base)
    }

    pub fn mock(&self) -> &MockServer {
        &self.0.upstream
    }

    pub fn seen(&self) -> Vec<Seen> {
        self.0.seen.lock().unwrap().clone()
    }

    pub fn count(&self, action: &str) -> usize {
        let suffix = format!("/{action}");
        self.seen()
            .iter()
            .filter(|seen| seen.action.ends_with(&suffix))
            .count()
    }

    /// Requests that carried a login.
    pub fn logins(&self) -> usize {
        self.with_login(|_| true)
    }

    /// Logins the camera had to check. It counts the wrong ones among them.
    pub fn checked_logins(&self) -> usize {
        self.with_login(|action| !is_open(action))
    }

    fn with_login(&self, counts: impl Fn(&str) -> bool) -> usize {
        self.seen()
            .iter()
            .filter(|seen| seen.body.contains("UsernameToken") && counts(&seen.action))
            .count()
    }

    pub fn set_delay(&self, delay: Duration) {
        let delay = u64::try_from(delay.as_millis()).unwrap();
        self.0.delay_ms.store(delay, Ordering::SeqCst);
    }

    pub fn most_running(&self) -> usize {
        self.0.most_running.load(Ordering::SeqCst)
    }

    pub fn set_image_status(&self, status: StatusCode) {
        *self.0.image_status.lock().unwrap() = status;
    }

    /// Answer every request with 503, like a camera that restarts.
    pub fn set_down(&self, is_down: bool) {
        self.0.is_down.store(is_down, Ordering::SeqCst);
    }

    pub fn set_password(&self, password: &str) {
        self.0
            .upstream
            .device()
            .modify(|state| state.users[0].password = password.to_owned());
    }
}

/// What a camera tells anyone, without checking a login that comes along.
fn is_open(action: &str) -> bool {
    ["/GetCapabilities", "/GetServices", "/GetSystemDateAndTime"]
        .iter()
        .any(|open| action.ends_with(open))
}

/// The markers of a JPEG file around something to recognize it by.
pub fn image_of(profile: &str) -> Vec<u8> {
    [b"\xFF\xD8\xFF\xE0", profile.as_bytes(), b"\xFF\xD9"].concat()
}

async fn forward(
    State(Camera(shared)): State<Camera>,
    uri: Uri,
    headers: HeaderMap,
    body: Bytes,
) -> Response {
    let running = shared.running.fetch_add(1, Ordering::SeqCst) + 1;
    let _running = Running(&shared);
    shared.most_running.fetch_max(running, Ordering::SeqCst);
    let delay = shared.delay_ms.load(Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(delay)).await;

    if let Some(profile) = uri.path().strip_prefix("/image/") {
        let status = *shared.image_status.lock().unwrap();
        return (status, image_of(profile)).into_response();
    }
    let body = String::from_utf8(body.to_vec()).unwrap();
    let content_type = headers[header::CONTENT_TYPE].to_str().unwrap().to_owned();
    let action = content_type
        .split_once("action=\"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map_or("", |(action, _)| action)
        .to_owned();
    shared.seen.lock().unwrap().push(Seen {
        action: action.clone(),
        body: body.clone(),
    });
    if shared.is_down.load(Ordering::SeqCst) {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    }
    let upstream = if is_open(&action) {
        &shared.open
    } else {
        &shared.upstream
    };
    let answer = shared
        .http
        .post(format!("{}{uri}", upstream.base_url()))
        .header(header::CONTENT_TYPE, content_type)
        .body(body.clone())
        .send()
        .await
        .unwrap();
    let status = answer.status();
    let mut xml = answer
        .text()
        .await
        .unwrap()
        .replace(upstream.base_url(), &shared.base);
    if status.is_success()
        && let Some(profile) = body
            .split_once("ProfileToken>")
            .and_then(|(_, rest)| rest.split_once('<'))
            .map(|(profile, _)| profile)
    {
        // Cameras do put the login into the stream URI.
        for mock_uri in ["/mock/stream", "/mock/h265"] {
            xml = xml.replace(
                &format!("rtsp://127.0.0.1:554{mock_uri}"),
                &format!("rtsp://admin:{PASSWORD}@192.0.2.9:554/live/{profile}"),
            );
        }
        xml = xml.replace("/mock/snapshot.jpg", &format!("/image/{profile}"));
    }
    (
        status,
        [(header::CONTENT_TYPE, "application/soap+xml; charset=utf-8")],
        xml,
    )
        .into_response()
}

/// A running service with a registry, credentials and log of its own.
pub struct Service {
    pub server: Server,
    pub registry: RegistryStore,
    pub credentials: Arc<MemoryCredentialStore>,
    log: Arc<Mutex<Vec<String>>>,
    http: reqwest::Client,
    _directory: tempfile::TempDir,
}

pub struct Settings {
    pub timeout: Duration,
    pub max_per_device: usize,
    pub max_concurrent: usize,
    pub encryption: Encryption,
    pub allowed_hosts: Vec<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(10),
            max_per_device: 2,
            max_concurrent: 32,
            encryption: Encryption::None,
            allowed_hosts: Vec::new(),
        }
    }
}

impl Service {
    pub async fn start() -> Self {
        Self::with(Settings::default()).await
    }

    pub async fn with(settings: Settings) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let registry = RegistryStore::at(directory.path());
        let credentials = Arc::new(MemoryCredentialStore::default());
        let application = Application::with_stores(registry.clone(), credentials.clone());
        let log = Arc::new(Mutex::new(Vec::new()));
        let sink = log.clone();
        let server = Server::start(
            Cameras::registered(application),
            ExecutionOptions {
                timeout: settings.timeout,
                ..ExecutionOptions::default()
            },
            ServeOptions {
                listen: "127.0.0.1:0".parse().unwrap(),
                encryption: settings.encryption,
                allowed_hosts: settings.allowed_hosts,
                token: SecretString::new(TOKEN).unwrap(),
                max_per_device: settings.max_per_device,
                max_concurrent: settings.max_concurrent,
                log: Some(Arc::new(move |line: &str| {
                    sink.lock().unwrap().push(line.to_owned());
                })),
            },
        )
        .await
        .unwrap();
        Self {
            server,
            registry,
            credentials,
            log,
            http: reqwest::Client::new(),
            _directory: directory,
        }
    }

    pub fn register(&self, id: &str, target: &str, password: Option<&str>) {
        self.registry
            .add(NewDevice {
                id: id.into(),
                name: Some(format!("Camera {id}")),
                target: target.into(),
                tags: vec!["lab".into()],
            })
            .unwrap();
        if let Some(password) = password {
            self.login(id, password);
        }
    }

    pub fn login(&self, id: &str, password: &str) {
        let reference = credential_reference(id);
        self.credentials.set(&reference, password).unwrap();
        self.registry
            .set_credentials(id, "admin", &reference)
            .unwrap();
    }

    /// Remove a device the way another oxvif process would.
    pub async fn remove(&self, id: &str) {
        Application::with_stores(self.registry.clone(), self.credentials.clone())
            .execute(
                CommandRequest::DeviceRemove(DeviceIdRequest { id: id.into() }),
                &ExecutionOptions::default(),
            )
            .await
            .unwrap();
    }

    pub fn log(&self) -> Vec<Value> {
        self.log
            .lock()
            .unwrap()
            .iter()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    pub fn request(&self, path: &str) -> reqwest::RequestBuilder {
        self.http
            .get(format!("{}{path}", self.server.url()))
            .bearer_auth(TOKEN)
    }

    /// Get a JSON answer. Every answer of every test must fit the contract.
    pub async fn get(&self, path: &str) -> (u16, Value) {
        check(path, self.request(path).send().await.unwrap()).await
    }

    /// Get an answer that has to be 200 and return its data.
    pub async fn data(&self, path: &str) -> Value {
        let (status, mut body) = self.get(path).await;
        assert_eq!(status, 200, "{path}: {body}");
        body["data"].take()
    }

    /// Get an answer that has to be an error and return its status and detail.
    pub async fn error(&self, path: &str) -> (u16, Value) {
        let (status, mut body) = self.get(path).await;
        assert_eq!(body["ok"], false, "{path}: {body}");
        (status, body["error"].take())
    }
}

/// One server-sent event.
#[derive(Debug, PartialEq)]
pub struct Record {
    pub id: String,
    pub event: String,
    pub data: Value,
}

impl Record {
    /// Numbers of one service run count up without a hole.
    pub fn number(&self) -> u64 {
        self.id.split_once('-').unwrap().1.parse().unwrap()
    }
}

/// An open event stream.
pub struct EventStream {
    response: reqwest::Response,
    buffer: String,
}

impl EventStream {
    pub async fn open(service: &Service, id: &str, last_event_id: Option<&str>) -> Self {
        let mut request = service.request(&format!("/v1/devices/{id}/events"));
        if let Some(id) = last_event_id {
            request = request.header("Last-Event-ID", id);
        }
        Self::of(request).await
    }

    pub async fn of(request: reqwest::RequestBuilder) -> Self {
        let response = request.send().await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(
            response.headers()[header::CONTENT_TYPE],
            "text/event-stream"
        );
        assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
        Self {
            response,
            buffer: String::new(),
        }
    }

    /// The next record, checked against the contract, or `None` at the end.
    pub async fn next(&mut self) -> Option<Record> {
        let read = async {
            loop {
                if let Some((block, rest)) = self.buffer.split_once("\n\n") {
                    let block = block.to_owned();
                    self.buffer = rest.to_owned();
                    if !block.starts_with(':') {
                        return Some(parse(&block));
                    }
                    continue;
                }
                let chunk = self.response.chunk().await.unwrap()?;
                self.buffer.push_str(std::str::from_utf8(&chunk).unwrap());
            }
        };
        tokio::time::timeout(Duration::from_secs(20), read)
            .await
            .expect("no event for 20 seconds")
    }

    /// Read up to and including the first record with this event name.
    pub async fn until(&mut self, event: &str) -> Vec<Record> {
        self.until_match(event, |record| record.event == event)
            .await
    }

    pub async fn until_match(
        &mut self,
        what: &str,
        is_match: impl Fn(&Record) -> bool,
    ) -> Vec<Record> {
        let read = async {
            let mut records = Vec::new();
            while !records.last().is_some_and(&is_match) {
                records.push(self.next().await.expect("the stream ended"));
            }
            records
        };
        bounded(what, read).await
    }

    pub async fn until_end(&mut self) {
        bounded("the end", async { while self.next().await.is_some() {} }).await;
    }
}

/// Other events keep arriving, so waiting for one needs a limit of its own.
async fn bounded<T>(what: &str, read: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(20), read)
        .await
        .unwrap_or_else(|_| panic!("no sign of {what} for 20 seconds"))
}

fn parse(block: &str) -> Record {
    let lines: Vec<_> = block.split('\n').collect();
    let [id, event, data] = lines[..] else {
        panic!("{block}");
    };
    let record = Record {
        id: id.strip_prefix("id: ").unwrap().to_owned(),
        event: event.strip_prefix("event: ").unwrap().to_owned(),
        data: serde_json::from_str(data.strip_prefix("data: ").unwrap()).unwrap(),
    };
    let schema = match record.event.as_str() {
        "notification" => "EventNotification",
        "event_gap" => "EventGap",
        "event_resumed" => "EventResumed",
        other => panic!("undocumented event {other}"),
    };
    let schema = json!({"$ref": format!("#/components/schemas/{schema}")});
    let errors = violations(&document(), &schema, &record.data);
    assert!(errors.is_empty(), "{errors:?}\n{record:?}");
    record
}

pub fn document() -> Value {
    serde_json::from_str(oxvif_cli::serve::OPENAPI).unwrap()
}

/// The path of the contract that a request path belongs to.
pub fn documented_path(document: &Value, path: &str) -> Option<String> {
    let path = path.split('?').next().unwrap();
    document["paths"]
        .as_object()
        .unwrap()
        .keys()
        .find(|pattern| {
            pattern.split('/').count() == path.split('/').count()
                && pattern
                    .split('/')
                    .zip(path.split('/'))
                    .all(|(pattern, part)| pattern.starts_with('{') || pattern == part)
        })
        .cloned()
}

pub async fn check(path: &str, response: reqwest::Response) -> (u16, Value) {
    check_method(&Method::GET, path, response).await
}

/// Compare an answer with the contract. Undocumented fields are errors here,
/// although clients have to accept them.
pub async fn check_method(
    method: &Method,
    path: &str,
    response: reqwest::Response,
) -> (u16, Value) {
    let status = response.status().as_u16();
    let method = method.as_str().to_lowercase();
    if status == 204 {
        let document = document();
        let pattern = documented_path(&document, path).unwrap();
        let documented = &document["paths"][&pattern][&method]["responses"]["204"];
        assert!(documented.is_object(), "{method} {pattern}");
        return (status, Value::Null);
    }
    let content_type = response.headers()[header::CONTENT_TYPE]
        .to_str()
        .unwrap()
        .to_owned();
    assert_eq!(response.headers()[header::CACHE_CONTROL], "no-store");
    assert_eq!(content_type, "application/json", "{path}");
    let body: Value = serde_json::from_str(&response.text().await.unwrap()).unwrap();
    let document = document();
    let schema = match documented_path(&document, path) {
        Some(pattern) if status != 405 => {
            let content = &document["paths"][&pattern][&method]["responses"][status.to_string()];
            assert!(content.is_object(), "{pattern} does not document {status}");
            content["content"]["application/json"]["schema"].clone()
        }
        _ => json!({"$ref": "#/components/schemas/ErrorResponse"}),
    };
    let errors = violations(&document, &schema, &body);
    assert!(errors.is_empty(), "{path} {status}: {errors:?}\n{body:#}");
    (status, body)
}

pub fn violations(document: &Value, schema: &Value, body: &Value) -> Vec<String> {
    let mut components = document["components"].clone();
    for schema in components["schemas"].as_object_mut().unwrap().values_mut() {
        if schema.get("properties").is_some() {
            schema["additionalProperties"] = json!(false);
        }
    }
    let schema = json!({"allOf": [schema], "components": components});
    jsonschema::validator_for(&schema)
        .unwrap()
        .iter_errors(body)
        .map(|error| error.to_string())
        .collect()
}
