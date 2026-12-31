//! The settings page of a mock camera.
//!
//! A real camera has a web page for its settings next to ONVIF. The mock has
//! one too, so that a person can look at a simulated camera and change it by
//! hand while a client is under test. The page reads and writes the same
//! [`DeviceState`] that the ONVIF handlers use, as one JSON document.
//!
//! Like the other test hooks of the mock, the page asks for no login. What it
//! does do is keep other web sites out: see [`refuse_cross_site`].

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Map, Value, json};

use super::Ctx;
use crate::mock::services::media;
use crate::mock::state::DeviceState;
use crate::mock::video;

const PAGE: &str = include_str!("web/index.html");
/// Requests that one answer of the request log holds.
const SHOWN_REQUESTS: usize = 100;

/// A file of the page, by its path below `/mock/web/`.
struct Asset {
    path: &'static str,
    body: &'static str,
}

macro_rules! assets {
    ($($path:literal),* $(,)?) => {
        &[$(Asset { path: $path, body: include_str!(concat!("web/", $path)) }),*]
    };
}

/// The files that `index.html` and its modules load. The script is split into
/// ES modules that the browser loads by their paths, so the paths here are the
/// paths on disk. `every_file_of_the_page_is_served` fails when a file below
/// `web/` is missing here.
const ASSETS: &[Asset] = assets![
    "app.css",
    "js/api.mjs",
    "js/app.mjs",
    "js/controls.mjs",
    "js/dom.mjs",
    "js/format.mjs",
    "js/live.mjs",
    "js/main.mjs",
    "js/pages/common.mjs",
    "js/pages/events.mjs",
    "js/pages/image.mjs",
    "js/pages/index.mjs",
    "js/pages/network.mjs",
    "js/pages/ptz.mjs",
    "js/pages/security.mjs",
    "js/pages/system.mjs",
    "js/pages/testing.mjs",
    "js/pages/video.mjs",
    "js/patch.mjs",
    "js/path.mjs",
    "js/route.mjs",
    "js/setup.mjs",
    "js/store.mjs",
    "js/toast.mjs",
];

/// What every answer of the page tells the browser.
///
/// The policy names each kind of thing the page loads, all of it from the mock
/// itself: no inline script or style, no frame around the page, nothing from
/// elsewhere. The page builds its content from text nodes only, and this is
/// the second line behind that.
const BROWSER_RULES: [(header::HeaderName, &str); 5] = [
    (
        header::CONTENT_SECURITY_POLICY,
        "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self'; \
         connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
    ),
    (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
    (header::REFERRER_POLICY, "no-referrer"),
    // The state holds the passwords of the mock users: no other site embeds it.
    (
        header::HeaderName::from_static("cross-origin-resource-policy"),
        "same-origin",
    ),
    (header::CACHE_CONTROL, "no-store"),
];

pub(super) fn routes() -> Router<Arc<Ctx>> {
    let mut router = Router::new()
        .route("/", get(|| async { file("index.html", PAGE) }))
        .route(
            "/mock/web/state",
            get(read_state).patch(patch_state).put(replace_state),
        )
        .route("/mock/web/reset", post(reset))
        .route("/mock/web/faults", get(read_faults))
        .route(
            "/mock/web/requests",
            get(read_requests).delete(clear_requests),
        );
    for asset in ASSETS {
        router = router.route(
            &format!("/mock/web/{}", asset.path),
            get(move || async move { file(asset.path, asset.body) }),
        );
    }
    router.layer(middleware::map_response(with_browser_rules))
}

fn media_type(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        _ => "text/javascript; charset=utf-8",
    }
}

fn file(path: &str, body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, media_type(path))], body).into_response()
}

async fn with_browser_rules(mut response: Response) -> Response {
    for (name, value) in BROWSER_RULES {
        response
            .headers_mut()
            .insert(name, HeaderValue::from_static(value));
    }
    response
}

/// Whether a request is a write that a page of another site sent.
///
/// A browser says where a request comes from: `Sec-Fetch-Site` on addresses it
/// trusts, which include this computer, and `Origin` on every write. A program
/// that is no browser sends neither, and is never refused.
fn is_cross_site(method: &Method, headers: &HeaderMap) -> bool {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return false;
    }
    let text = |name: &str| headers.get(name).and_then(|value| value.to_str().ok());
    match text("sec-fetch-site") {
        // `none` is the person: an address that was typed, or a bookmark.
        Some("same-origin" | "none") => false,
        Some(_) => true,
        None => text("origin").is_some_and(|origin| {
            let authority = origin.split_once("://").map(|(_, authority)| authority);
            authority.is_none() || authority != text("host")
        }),
    }
}

/// Refuse a write that a page of another site sent.
///
/// The hooks of the mock ask for no login, and since the mock has a page it is
/// open in a browser. Without this, any site that the same browser shows could
/// reset the mock, trip its inputs or queue faults, by a plain form or `fetch`
/// to its address. ONVIF requests are not covered: the mock answers them as a
/// camera does.
pub(super) async fn refuse_cross_site(request: Request, next: Next) -> Response {
    if is_cross_site(request.method(), request.headers()) {
        return (
            StatusCode::FORBIDDEN,
            "The mock takes this request only from its own page or from a program.",
        )
            .into_response();
    }
    next.run(request).await
}

/// What the server says about itself next to the state.
#[derive(serde::Serialize)]
struct Meta<'a> {
    address: &'a str,
    version: &'static str,
    auth_enforced: bool,
    records_requests: bool,
    replays_recording: bool,
    uptime_s: u64,
    unix_time: u64,
    /// The profiles that have a stream, in their order.
    streams: Vec<Stream>,
    /// The name of the file that plays in place of the test picture.
    video_file: Option<&'a str>,
}

/// Where a player finds the video of a profile.
#[derive(serde::Serialize)]
struct Stream {
    profile: String,
    address: String,
    /// False where RTSP answers 404: the test picture cannot have the size of
    /// the encoder.
    plays: bool,
}

#[derive(serde::Serialize)]
struct Document<'a> {
    state: &'a DeviceState,
    meta: Meta<'a>,
}

/// The state with what the page shows besides it.
///
/// Written from the state itself and not by way of a [`Value`]: a `Value` holds
/// every number as `f64`, so an `f32` of `0.2` would reach the page as
/// `0.20000000298023224`.
fn document(ctx: &Ctx) -> Response {
    #[cfg(feature = "metamorph")]
    let replays_recording = ctx.replay.is_some();
    #[cfg(not(feature = "metamorph"))]
    let replays_recording = false;
    let state = ctx.state.read();
    // The profiles `GetStreamUri` gives an address for.
    let with_stream = state.profiles.profiles.iter();
    let with_stream = with_stream.filter(|profile| profile.video_encoder_config_token.is_some());
    let streams = with_stream.map(|profile| Stream {
        address: media::stream_address(&ctx.state.stream_base, &profile.token),
        plays: ctx.video_file.is_some() || video::setup(&state, &profile.token).is_some(),
        profile: profile.token.clone(),
    });
    let document = Document {
        state: &state,
        meta: Meta {
            address: &ctx.base,
            version: env!("CARGO_PKG_VERSION"),
            auth_enforced: ctx.enforce_auth,
            records_requests: ctx.requests.is_some(),
            replays_recording,
            uptime_s: ctx.started.elapsed().as_secs(),
            unix_time: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_secs()),
            streams: streams.collect(),
            video_file: ctx.video_file.as_deref(),
        },
    };
    match serde_json::to_string(&document) {
        Ok(body) => ([(header::CONTENT_TYPE, "application/json")], body).into_response(),
        Err(error) => (StatusCode::INTERNAL_SERVER_ERROR, error.to_string()).into_response(),
    }
}

fn refusal(message: String) -> Response {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(json!({ "error": message })),
    )
        .into_response()
}

/// Apply a JSON merge patch (RFC 7396): objects merge member by member, `null`
/// removes a member, and anything else, arrays included, replaces the target.
fn merge(target: &mut Value, patch: &Value) {
    let Value::Object(changes) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    if let Value::Object(members) = target {
        for (name, change) in changes {
            if change.is_null() {
                members.remove(name);
            } else {
                merge(members.entry(name.clone()).or_insert(Value::Null), change);
            }
        }
    }
}

/// Change the state as a JSON document. A document that is no valid state
/// changes nothing. Queued events and the event counter are not part of the
/// document, so they are carried over.
fn change(device: &mut DeviceState, patch: &Value) -> Result<(), String> {
    let mut document = serde_json::to_value(&*device).map_err(|error| error.to_string())?;
    merge(&mut document, patch);
    let mut next: DeviceState =
        serde_json::from_value(document).map_err(|error| error.to_string())?;
    next.event_seq = device.event_seq;
    next.event_filter = device.event_filter.take();
    next.pending_io_events = std::mem::take(&mut device.pending_io_events);
    *device = next;
    Ok(())
}

/// `GET /mock/web/state`
async fn read_state(State(ctx): State<Arc<Ctx>>) -> Response {
    document(&ctx)
}

/// `PATCH /mock/web/state` with a JSON merge patch. ONVIF reads see the change
/// at once; subscriptions stay.
async fn patch_state(State(ctx): State<Arc<Ctx>>, Json(patch): Json<Value>) -> Response {
    let changed = ctx
        .state
        .modify_returning_if(|device| change(device, &patch), Result::is_ok);
    match changed {
        Ok(()) => document(&ctx),
        Err(message) => refusal(message),
    }
}

/// `PUT /mock/web/state` with a whole state, as exported by the page. The
/// camera behaves as if it had been restarted with it.
async fn replace_state(State(ctx): State<Arc<Ctx>>, Json(state): Json<Value>) -> Response {
    match serde_json::from_value::<DeviceState>(state) {
        Ok(state) => {
            ctx.state.replace(state);
            document(&ctx)
        }
        Err(error) => refusal(error.to_string()),
    }
}

/// `POST /mock/web/reset`: back to the state the server started with, without
/// queued faults and recorded requests.
async fn reset(State(ctx): State<Arc<Ctx>>) -> Response {
    ctx.state.replace(ctx.initial.clone());
    ctx.faults.clear_all();
    if let Some(requests) = &ctx.requests {
        requests.clear();
    }
    document(&ctx)
}

/// `GET /mock/web/faults`: the faults that wait for a request.
async fn read_faults(State(ctx): State<Arc<Ctx>>) -> Json<Value> {
    let faults: Vec<Value> = ctx
        .faults
        .pending_snapshot()
        .into_iter()
        .map(|fault| {
            json!({
                "action": fault.action_suffix,
                "code": fault.code,
                "subcode": fault.subcode,
                "reason": fault.reason,
            })
        })
        .collect();
    Json(json!({ "faults": faults }))
}

/// `GET /mock/web/requests`: the latest recorded requests, oldest first.
async fn read_requests(State(ctx): State<Arc<Ctx>>) -> Json<Value> {
    let Some(log) = &ctx.requests else {
        return Json(json!({"recording": false, "total": 0, "dropped": 0, "requests": []}));
    };
    let recorded = log.snapshot();
    let total = recorded.requests.len();
    let first = total.saturating_sub(SHOWN_REQUESTS);
    let requests: Vec<Value> = recorded.requests[first..]
        .iter()
        .enumerate()
        .map(|(index, request)| {
            json!({
                "number": recorded.dropped + (first + index) as u64 + 1,
                "action": request.action,
                "path": request.path,
                "body": request.body,
            })
        })
        .collect();
    Json(json!({
        "recording": true,
        "total": total,
        "dropped": recorded.dropped,
        "requests": requests,
    }))
}

/// `DELETE /mock/web/requests`
async fn clear_requests(State(ctx): State<Arc<Ctx>>) -> StatusCode {
    if let Some(requests) = &ctx.requests {
        requests.clear();
    }
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use axum::http::{HeaderMap, HeaderName, HeaderValue, Method};
    use serde_json::{Value, json};

    use super::{ASSETS, PAGE, is_cross_site, merge};
    use crate::mock::{DeviceState, MockServer};
    use crate::soap::SoapError;
    use crate::{OnvifClient, OnvifError};

    /// What a browser adds to a request that a page of another site makes.
    const FROM_ANOTHER_SITE: &[(&str, &str)] = &[
        ("Sec-Fetch-Site", "cross-site"),
        ("Origin", "http://other-site.example"),
    ];

    /// A minimal HTTP/1.1 client: the crate has none for plain requests. Gives
    /// the status, the head in lower case, and the body.
    async fn send(
        server: &MockServer,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: &str,
    ) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let authority = server.base_url().trim_start_matches("http://").to_owned();
        let mut stream = tokio::net::TcpStream::connect(&authority).await.unwrap();
        let headers: String = headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}\r\n"))
            .collect();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).await.unwrap();
        let answer = String::from_utf8_lossy(&answer).into_owned();
        let (head, content) = answer.split_once("\r\n\r\n").unwrap_or((&answer, ""));
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, head.to_ascii_lowercase(), content.to_owned())
    }

    /// A request as a program sends it, with a JSON body if any.
    async fn call(
        server: &MockServer,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, String, String) {
        let body = body.map(Value::to_string).unwrap_or_default();
        let headers = [("Content-Type", "application/json")];
        send(server, method, path, &headers, &body).await
    }

    /// The files below `web/` that the browser loads by a path, by that path.
    fn files_of_the_page() -> Vec<String> {
        fn walk(folder: &Path, root: &Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().to_str().unwrap();
                let name = name.replace('\\', "/");
                // The page itself is served at `/`; the rest is for whoever edits the script.
                if ["index.html", "jsconfig.json", "test"].contains(&name.as_str()) {
                    continue;
                }
                if path.is_dir() {
                    walk(&path, root, found);
                } else {
                    found.push(name);
                }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/mock/server/web");
        let mut found = Vec::new();
        walk(&root, &root, &mut found);
        found.sort();
        found
    }

    async fn json_of(
        server: &MockServer,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, Value) {
        let (status, _, content) = call(server, method, path, body).await;
        (
            status,
            serde_json::from_str(&content).unwrap_or(Value::Null),
        )
    }

    #[test]
    fn a_merge_patch_merges_objects_replaces_arrays_and_removes_on_null() {
        let mut target =
            json!({"a": {"b": 1, "c": 2}, "list": [1, 2, 3], "gone": true, "kept": "x"});
        merge(
            &mut target,
            &json!({"a": {"b": 7, "d": {"e": 9}}, "list": [4], "gone": null, "new": "y"}),
        );
        assert_eq!(
            target,
            json!({"a": {"b": 7, "c": 2, "d": {"e": 9}}, "list": [4], "kept": "x", "new": "y"})
        );
        // A patch that is no object replaces the target.
        merge(&mut target, &json!([1]));
        assert_eq!(target, json!([1]));
    }

    #[tokio::test]
    async fn every_file_of_the_page_is_served() {
        // A module that is on disk but not in `ASSETS` compiles and passes
        // every other test, and is a 404 in the browser.
        let mut listed: Vec<_> = ASSETS.iter().map(|asset| asset.path.to_owned()).collect();
        listed.sort();
        assert_eq!(listed, files_of_the_page());

        let server = MockServer::start().await.unwrap();
        for asset in ASSETS {
            let path = format!("/mock/web/{}", asset.path);
            let (status, head, content) = call(&server, "GET", &path, None).await;
            assert_eq!(status, 200, "{path}");
            let media = if asset.path.ends_with(".css") {
                "text/css"
            } else {
                // A browser runs a module only under a JavaScript media type.
                "text/javascript"
            };
            assert!(
                head.contains(&format!("content-type: {media}; charset=utf-8")),
                "{path}: {head}"
            );
            assert_eq!(content, asset.body, "{path}");
        }

        let (status, head, page) = call(&server, "GET", "/", None).await;
        assert_eq!(status, 200);
        assert!(head.contains("content-type: text/html; charset=utf-8"));
        assert_eq!(page, PAGE);
        // The page names its files by the paths that serve them.
        assert!(page.contains("<link rel=\"stylesheet\" href=\"/mock/web/app.css\">"));
        assert!(page.contains("<script type=\"module\" src=\"/mock/web/js/main.mjs\"></script>"));
        // A path that names no file is ONVIF to the mock, which takes POST only.
        assert_eq!(
            call(&server, "GET", "/mock/web/js/absent.mjs", None)
                .await
                .0,
            405
        );
    }

    #[test]
    fn every_import_names_a_file_of_the_page() {
        // A browser loads a module by the path that the import spells out, so
        // each one has to be the path of a served file. The types that the
        // comments import are held to the same.
        let mut imports = 0;
        for asset in ASSETS.iter().filter(|asset| asset.path.ends_with(".mjs")) {
            let folder: Vec<&str> = asset.path.split('/').rev().skip(1).collect();
            for (_, rest) in asset
                .body
                .match_indices(" from '")
                .map(|(at, hit)| (at, &asset.body[at + hit.len()..]))
            {
                let name = rest.split('\'').next().unwrap();
                assert!(
                    name.starts_with("./") || name.starts_with("../"),
                    "{} imports {name}, which no browser can find",
                    asset.path
                );
                let mut path: Vec<&str> = folder.iter().rev().copied().collect();
                for part in name.split('/') {
                    match part {
                        "." => {}
                        ".." => assert!(path.pop().is_some(), "{} imports {name}", asset.path),
                        part => path.push(part),
                    }
                }
                let path = path.join("/");
                assert!(
                    ASSETS.iter().any(|other| other.path == path),
                    "{} imports {name}, and {path} is not served",
                    asset.path
                );
                imports += 1;
            }
        }
        // Proof that the search finds the imports at all.
        assert!(imports > 40, "{imports} imports found");
    }

    #[test]
    fn the_page_writes_text_and_never_markup() {
        // What the page shows comes from the camera, and a client under test
        // wrote it there. The script keeps it harmless by building the page
        // from text nodes; nothing in it may turn a string into markup or code.
        let scripts = ASSETS.iter().filter(|asset| asset.path.ends_with(".mjs"));
        for asset in scripts {
            for forbidden in [
                "innerHTML",
                "outerHTML",
                "insertAdjacentHTML",
                "document.write",
                "srcdoc",
                "eval(",
                "Function(",
                "javascript:",
            ] {
                assert!(
                    !asset.body.contains(forbidden),
                    "{} uses {forbidden}",
                    asset.path
                );
            }
        }
        // The policy of the page forbids inline script and style; the page has none.
        assert_eq!(PAGE.matches("<script").count(), 1);
        for forbidden in ["<style", "style=", " onclick", " onload", " onerror"] {
            assert!(!PAGE.contains(forbidden), "index.html has {forbidden}");
        }
    }

    #[tokio::test]
    async fn every_answer_of_the_page_tells_the_browser_its_rules() {
        let server = MockServer::start().await.unwrap();
        for (method, path) in [
            ("GET", "/"),
            ("GET", "/mock/web/app.css"),
            ("GET", "/mock/web/js/main.mjs"),
            ("GET", "/mock/web/state"),
            ("GET", "/mock/web/faults"),
            ("GET", "/mock/web/requests"),
            ("POST", "/mock/web/reset"),
            ("PATCH", "/mock/web/state"),
        ] {
            let (_, head, _) = call(&server, method, path, None).await;
            for rule in [
                "content-security-policy: default-src 'none'; script-src 'self'; \
                 style-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; \
                 form-action 'none'; frame-ancestors 'none'\r\n",
                "x-content-type-options: nosniff\r\n",
                "referrer-policy: no-referrer\r\n",
                "cross-origin-resource-policy: same-origin\r\n",
                "cache-control: no-store\r\n",
            ] {
                assert!(head.contains(rule), "{method} {path} lacks {rule}: {head}");
            }
        }
        // The picture is what a camera serves, and another page may show it.
        let (status, head, _) = call(&server, "GET", "/mock/snapshot.jpg", None).await;
        assert_eq!(status, 200);
        assert!(!head.contains("cross-origin-resource-policy"), "{head}");
    }

    #[test]
    fn only_a_write_from_another_site_is_cross_site() {
        fn headers(pairs: &[(&'static str, &'static str)]) -> HeaderMap {
            pairs
                .iter()
                .map(|(name, value)| {
                    (
                        HeaderName::from_static(name),
                        HeaderValue::from_static(value),
                    )
                })
                .collect()
        }
        const HOST: (&str, &str) = ("host", "192.0.2.5:8080");
        let cases: &[(&[(&str, &str)], bool)] = &[
            // A program names no site at all.
            (&[], false),
            (&[HOST], false),
            // A browser on an address it trusts says it outright.
            (&[("sec-fetch-site", "same-origin"), HOST], false),
            (&[("sec-fetch-site", "none"), HOST], false),
            (&[("sec-fetch-site", "cross-site"), HOST], true),
            (&[("sec-fetch-site", "same-site"), HOST], true),
            // And then that is what counts, whatever the origin reads.
            (
                &[
                    ("sec-fetch-site", "same-origin"),
                    ("origin", "http://other-site.example"),
                    HOST,
                ],
                false,
            ),
            (
                &[
                    ("sec-fetch-site", "cross-site"),
                    ("origin", "http://192.0.2.5:8080"),
                    HOST,
                ],
                true,
            ),
            // Elsewhere it names the origin of a write: the page of the mock, or not.
            (&[("origin", "http://192.0.2.5:8080"), HOST], false),
            (&[("origin", "http://192.0.2.5:9090"), HOST], true),
            (&[("origin", "http://other-site.example"), HOST], true),
            (&[("origin", "null"), HOST], true),
            (&[("origin", "null")], true),
            (&[("origin", "http://192.0.2.5:8080")], true),
        ];
        for (pairs, expected) in cases {
            for method in [Method::POST, Method::PUT, Method::PATCH, Method::DELETE] {
                assert_eq!(
                    is_cross_site(&method, &headers(pairs)),
                    *expected,
                    "{method} {pairs:?}"
                );
            }
            // A read changes nothing, and the browser keeps its answer from the other site.
            for method in [Method::GET, Method::HEAD, Method::OPTIONS] {
                assert!(
                    !is_cross_site(&method, &headers(pairs)),
                    "{method} {pairs:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn another_site_cannot_change_the_mock() {
        let state = DeviceState {
            hostname: "kept-91".into(),
            ..DeviceState::default()
        };
        let server = MockServer::builder()
            .initial_state(state)
            .record_requests(true)
            .start()
            .await
            .unwrap();
        let token = server.device().read().digital_inputs[0].token.clone();
        server.inject_fault("GetProfiles", "ter:NotAuthorized", "Waiting-92");
        let client = OnvifClient::new(server.device_url());
        client.get_hostname().await.unwrap();

        let rename = json!({"hostname": "taken-93"}).to_string();
        let set_input = format!("/mock/digital-input/{token}/set?state=active");
        let pulse_input = format!("/mock/digital-input/{token}/pulse");
        let writes = [
            ("POST", "/mock/web/reset", ""),
            ("PATCH", "/mock/web/state", rename.as_str()),
            ("PUT", "/mock/web/state", rename.as_str()),
            ("DELETE", "/mock/web/requests", ""),
            ("POST", "/admin/clear_faults", ""),
            (
                "POST",
                "/admin/inject_fault?action=GetHostname&code=env:Receiver&reason=Planted-94",
                "",
            ),
            ("POST", set_input.as_str(), ""),
            ("POST", pulse_input.as_str(), ""),
        ];
        for (method, path, body) in writes {
            let mut headers = FROM_ANOTHER_SITE.to_vec();
            headers.push(("Content-Type", "application/json"));
            let (status, _, answer) = send(&server, method, path, &headers, body).await;
            assert_eq!(status, 403, "{method} {path}");
            assert!(
                answer.contains("only from its own page or from a program"),
                "{method} {path}: {answer}"
            );
        }
        // Nothing of it happened.
        {
            let state = server.device().read();
            assert_eq!(state.hostname, "kept-91");
            assert_eq!(state.digital_inputs[0].logical_state, "inactive");
            assert!(state.pending_io_events.is_empty());
        }
        assert_eq!(server.requests().requests.len(), 1);
        let (_, faults) = json_of(&server, "GET", "/mock/web/faults", None).await;
        assert_eq!(
            faults["faults"],
            json!([{
                "action": "GetProfiles",
                "code": "ter:NotAuthorized",
                "subcode": null,
                "reason": "Waiting-92",
            }])
        );

        // The page of the mock sends the same writes, and they happen.
        let own_page = [("Sec-Fetch-Site", "same-origin")];
        for (method, path, _) in [writes[6], writes[4], writes[3]] {
            let (status, _, _) = send(&server, method, path, &own_page, "").await;
            assert!(status == 200 || status == 204, "{method} {path}: {status}");
        }
        assert_eq!(
            server.device().read().digital_inputs[0].logical_state,
            "active"
        );
        assert!(server.requests().requests.is_empty());
        let (_, faults) = json_of(&server, "GET", "/mock/web/faults", None).await;
        assert_eq!(faults["faults"], json!([]));

        // ONVIF is answered as a camera answers it, wherever the request is from.
        let envelope = "<s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\"><s:Body>\
                        <tds:GetHostname xmlns:tds=\"http://www.onvif.org/ver10/device/wsdl\"/>\
                        </s:Body></s:Envelope>";
        let mut headers = FROM_ANOTHER_SITE.to_vec();
        headers.push((
            "Content-Type",
            "application/soap+xml; charset=utf-8; \
             action=\"http://www.onvif.org/ver10/device/wsdl/GetHostname\"",
        ));
        let (status, _, answer) = send(&server, "POST", "/onvif/device", &headers, envelope).await;
        assert_eq!(status, 200, "{answer}");
        assert!(answer.contains("kept-91"), "{answer}");
    }

    /// What a failed call of the client reports, as code, subcode and reason.
    fn fault_of(error: OnvifError) -> (String, Option<String>, String, bool) {
        match error {
            OnvifError::Soap(fault) => {
                let denied = fault.not_authorized();
                match fault {
                    SoapError::Fault {
                        code,
                        subcode,
                        reason,
                        ..
                    } => (code, subcode, reason, denied),
                    other => panic!("expected a fault, got {other:?}"),
                }
            }
            other => panic!("expected a fault, got {other:?}"),
        }
    }

    #[tokio::test]
    async fn a_fault_with_a_subcode_is_answered_as_a_camera_answers() {
        let server = MockServer::start().await.unwrap();
        let client = OnvifClient::new(server.device_url());
        let inject = |reason: &str| {
            format!(
                "/admin/inject_fault?action=GetHostname&code=env:Sender\
                 &subcode=ter:NotAuthorized&reason={reason}"
            )
        };

        let (status, _, _) = call(&server, "POST", &inject("Denied-72"), None).await;
        assert_eq!(status, 200);
        let (_, faults) = json_of(&server, "GET", "/mock/web/faults", None).await;
        assert_eq!(
            faults["faults"],
            json!([{
                "action": "GetHostname",
                "code": "env:Sender",
                "subcode": "ter:NotAuthorized",
                "reason": "Denied-72",
            }])
        );

        // On the wire: the error under the SOAP code, and the status of a
        // Sender fault.
        let envelope = "<s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\"><s:Body>\
                        <tds:GetHostname xmlns:tds=\"http://www.onvif.org/ver10/device/wsdl\"/>\
                        </s:Body></s:Envelope>";
        let headers = [(
            "Content-Type",
            "application/soap+xml; charset=utf-8; \
             action=\"http://www.onvif.org/ver10/device/wsdl/GetHostname\"",
        )];
        let (status, _, answer) = send(&server, "POST", "/onvif/device", &headers, envelope).await;
        assert_eq!(status, 400);
        assert!(
            answer.contains(
                "<s:Code><s:Value>env:Sender</s:Value><s:Subcode>\
                 <s:Value>ter:NotAuthorized</s:Value></s:Subcode></s:Code>"
            ),
            "{answer}"
        );
        assert!(answer.contains(">Denied-72</s:Text>"), "{answer}");

        // Through the client: the subcode is where its helpers look for it.
        call(&server, "POST", &inject("Denied-73"), None).await;
        assert_eq!(
            fault_of(client.get_hostname().await.unwrap_err()),
            (
                "env:Sender".into(),
                Some("ter:NotAuthorized".into()),
                "Denied-73".into(),
                true
            )
        );

        // A fault without a subcode is still the flat one, with the code alone.
        server.inject_fault("GetHostname", "ter:NotAuthorized", "Flat-74");
        assert_eq!(
            fault_of(client.get_hostname().await.unwrap_err()),
            ("ter:NotAuthorized".into(), None, "Flat-74".into(), false)
        );
        assert_eq!(
            client.get_hostname().await.unwrap().name,
            Some("mock-camera".into())
        );
    }

    #[tokio::test]
    async fn a_subcode_that_cannot_be_written_queues_nothing() {
        const NEEDS_CODE: &str = "a subcode needs the code env:Sender or env:Receiver\n";
        const NEEDS_NAME: &str = "the subcode must be ter:<Name>\n";
        let server = MockServer::start().await.unwrap();
        for (query, problem) in [
            ("code=ter:NoProfile&subcode=ter:NotAuthorized", NEEDS_CODE),
            (
                "code=env:MustUnderstand&subcode=ter:NotAuthorized",
                NEEDS_CODE,
            ),
            ("code=env:Sender&subcode=NotAuthorized", NEEDS_NAME),
            (
                "code=env:Sender&subcode=wsse:FailedAuthentication",
                NEEDS_NAME,
            ),
            ("code=env:Sender&subcode=ter:", NEEDS_NAME),
            ("code=env:Sender&subcode=ter:9Lives", NEEDS_NAME),
            ("code=env:Sender&subcode=ter:A%3Cb", NEEDS_NAME),
            ("code=env:Sender&subcode=", NEEDS_NAME),
        ] {
            let path = format!("/admin/inject_fault?action=GetHostname&{query}");
            let (status, _, answer) = call(&server, "POST", &path, None).await;
            assert_eq!((status, answer.as_str()), (400, problem), "{query}");
        }
        let (_, faults) = json_of(&server, "GET", "/mock/web/faults", None).await;
        assert_eq!(faults["faults"], json!([]));

        // The code that an absent `code` stands for takes a subcode.
        let path = "/admin/inject_fault?action=GetHostname&subcode=ter:Action-_.75";
        let (status, _, _) = call(&server, "POST", path, None).await;
        assert_eq!(status, 200);
        let (_, faults) = json_of(&server, "GET", "/mock/web/faults", None).await;
        assert_eq!(
            faults["faults"],
            json!([{
                "action": "GetHostname",
                "code": "s:Receiver",
                "subcode": "ter:Action-_.75",
                "reason": "Injected fault",
            }])
        );
    }

    #[tokio::test]
    async fn a_change_on_the_page_is_what_onvif_reads() {
        let state = DeviceState {
            hostname: "before-21".into(),
            ..DeviceState::default()
        };
        let server = MockServer::builder()
            .initial_state(state)
            .start()
            .await
            .unwrap();
        let client = OnvifClient::new(server.device_url());

        let (status, read) = json_of(&server, "GET", "/mock/web/state", None).await;
        assert_eq!(status, 200);
        assert_eq!(read["state"]["hostname"], "before-21");
        assert_eq!(read["meta"]["address"], server.base_url());
        assert_eq!(read["meta"]["auth_enforced"], false);
        assert_eq!(read["meta"]["records_requests"], false);

        let patch = json!({
            "hostname": "after-22",
            "info": {"model": "Dome-23"},
            "users": [{"username": "viewer-24", "level": "User", "password": "secret-25"}],
        });
        let (status, changed) = json_of(&server, "PATCH", "/mock/web/state", Some(&patch)).await;
        assert_eq!(status, 200, "{changed}");
        assert_eq!(changed["state"]["hostname"], "after-22");

        assert_eq!(
            client.get_hostname().await.unwrap().name.as_deref(),
            Some("after-22")
        );
        let info = client.get_device_info().await.unwrap();
        assert_eq!(info.model, "Dome-23");
        // The member that the patch did not name is as before.
        assert_eq!(info.manufacturer, DeviceState::default().info.manufacturer);
        let users: Vec<_> = client
            .get_users()
            .await
            .unwrap()
            .into_iter()
            .map(|user| (user.username, user.user_level))
            .collect();
        assert_eq!(users, [("viewer-24".to_owned(), "User".to_owned())]);
    }

    #[tokio::test]
    async fn the_page_needs_no_login_and_says_what_the_server_does() {
        let server = MockServer::builder()
            .enforce_auth(true)
            .record_requests(true)
            .start()
            .await
            .unwrap();
        // ONVIF asks for a login here; the page and its state do not.
        let refused = OnvifClient::new(server.device_url()).get_users().await;
        assert!(refused.is_err());
        let (status, read) = json_of(&server, "GET", "/mock/web/state", None).await;
        assert_eq!(status, 200);
        assert_eq!(read["meta"]["auth_enforced"], true);
        assert_eq!(read["meta"]["records_requests"], true);
        assert_eq!(read["meta"]["replays_recording"], false);
        assert_eq!(read["meta"]["version"], env!("CARGO_PKG_VERSION"));
        assert!(read["meta"]["unix_time"].as_u64().unwrap() > 1_700_000_000);
        let patch = json!({"hostname": "open-door-61"});
        assert_eq!(
            json_of(&server, "PATCH", "/mock/web/state", Some(&patch))
                .await
                .0,
            200
        );
        assert_eq!(server.device().read().hostname, "open-door-61");
    }

    #[tokio::test]
    async fn a_change_that_is_no_valid_state_changes_nothing() {
        let server = MockServer::start().await.unwrap();
        let before = server.device().read().clone();
        for patch in [
            json!({"interface": {"mtu": "wide-31"}}),
            json!({"users": "nobody-32"}),
            json!({"video_encoders": [{"token": "only-33"}]}),
        ] {
            let (status, answer) = json_of(&server, "PATCH", "/mock/web/state", Some(&patch)).await;
            assert_eq!(status, 422, "{patch}");
            assert!(
                answer["error"]
                    .as_str()
                    .is_some_and(|message| !message.is_empty())
            );
            let now = server.device().read();
            assert_eq!(now.interface.mtu, before.interface.mtu);
            assert_eq!(now.users.len(), before.users.len());
            assert_eq!(now.video_encoders.len(), before.video_encoders.len());
        }
    }

    #[tokio::test]
    async fn a_change_keeps_the_events_that_wait() {
        let server = MockServer::start().await.unwrap();
        let token = server.device().read().digital_inputs[0].token.clone();
        let (status, _, _) = call(
            &server,
            "POST",
            &format!("/mock/digital-input/{token}/set?state=active"),
            None,
        )
        .await;
        assert_eq!(status, 200);
        let waiting = server.device().read().pending_io_events.len();
        assert_eq!(waiting, 1);
        server.device().modify(|state| {
            state.event_seq = 41;
            state.event_filter = Some(vec!["topic-42".into()]);
        });
        let patch = json!({"hostname": "renamed-41"});
        assert_eq!(
            json_of(&server, "PATCH", "/mock/web/state", Some(&patch))
                .await
                .0,
            200
        );
        let state = server.device().read();
        assert_eq!(state.hostname, "renamed-41");
        assert_eq!(state.pending_io_events.len(), waiting);
        assert_eq!(state.event_seq, 41);
        assert_eq!(
            state.event_filter.as_deref(),
            Some(&["topic-42".to_owned()][..])
        );
        assert_eq!(state.digital_inputs[0].logical_state, "active");
    }

    #[tokio::test]
    async fn a_whole_state_can_be_exported_replaced_and_reset() {
        let initial = DeviceState {
            hostname: "factory-51".into(),
            ..DeviceState::default()
        };
        let server = MockServer::builder()
            .initial_state(initial)
            .record_requests(true)
            .start()
            .await
            .unwrap();
        let (_, exported) = json_of(&server, "GET", "/mock/web/state", None).await;
        let mut state = exported["state"].clone();
        state["hostname"] = "imported-52".into();
        state["users"] = json!([]);
        let (status, replaced) = json_of(&server, "PUT", "/mock/web/state", Some(&state)).await;
        assert_eq!(status, 200, "{replaced}");
        assert_eq!(server.device().read().hostname, "imported-52");
        assert!(server.device().read().users.is_empty());

        let (status, answer) = json_of(
            &server,
            "PUT",
            "/mock/web/state",
            Some(&json!({"users": 53})),
        )
        .await;
        assert_eq!(status, 422);
        assert!(answer["error"].is_string());
        assert_eq!(server.device().read().hostname, "imported-52");

        server.inject_fault("GetProfiles", "ter:NotAuthorized", "Injected-54");
        let (_, faults) = json_of(&server, "GET", "/mock/web/faults", None).await;
        assert_eq!(
            faults["faults"],
            json!([{
                "action": "GetProfiles",
                "code": "ter:NotAuthorized",
                "subcode": null,
                "reason": "Injected-54",
            }])
        );
        OnvifClient::new(server.device_url())
            .get_hostname()
            .await
            .unwrap();
        assert_eq!(server.requests().requests.len(), 1);

        let (status, reset) = json_of(&server, "POST", "/mock/web/reset", None).await;
        assert_eq!(status, 200);
        assert_eq!(reset["state"]["hostname"], "factory-51");
        assert_eq!(
            server.device().read().users.len(),
            DeviceState::default().users.len()
        );
        let (_, faults) = json_of(&server, "GET", "/mock/web/faults", None).await;
        assert_eq!(faults["faults"], json!([]));
        assert!(server.requests().requests.is_empty());
    }

    #[tokio::test]
    async fn a_number_reads_on_the_page_as_the_camera_holds_it() {
        let server = MockServer::start().await.unwrap();
        server
            .device()
            .modify(|state| state.video_encoders[0].quality = 0.2);
        // 0.2 as `f32` is 0.20000000298023224 once it is widened to `f64`.
        let (_, _, read) = call(&server, "GET", "/mock/web/state", None).await;
        assert!(read.contains("\"quality\":0.2,"), "{read}");
        assert!(!read.contains("0.2000000"), "{read}");

        // What the page sends back is that same number, and stays it.
        let patch = json!({"hostname": "decimal-95"});
        let (_, _, changed) = call(&server, "PATCH", "/mock/web/state", Some(&patch)).await;
        assert!(changed.contains("\"quality\":0.2,"), "{changed}");
        let mut encoders =
            serde_json::from_str::<Value>(&changed).unwrap()["state"]["video_encoders"].clone();
        encoders[0]["name"] = "renamed-96".into();
        let patch = json!({ "video_encoders": encoders });
        let (status, _, _) = call(&server, "PATCH", "/mock/web/state", Some(&patch)).await;
        assert_eq!(status, 200);
        let state = server.device().read();
        assert_eq!(state.video_encoders[0].name, "renamed-96");
        assert_eq!(state.video_encoders[0].quality, 0.2);
    }

    #[tokio::test]
    async fn the_request_log_shows_what_arrived_or_says_that_nothing_is_recorded() {
        let silent = MockServer::start().await.unwrap();
        let (status, log) = json_of(&silent, "GET", "/mock/web/requests", None).await;
        assert_eq!(status, 200);
        assert_eq!(
            log,
            json!({"recording": false, "total": 0, "dropped": 0, "requests": []})
        );

        let server = MockServer::builder()
            .record_requests(true)
            .start()
            .await
            .unwrap();
        let client = OnvifClient::new(server.device_url());
        client.get_hostname().await.unwrap();
        client.get_device_info().await.unwrap();
        let (_, log) = json_of(&server, "GET", "/mock/web/requests", None).await;
        assert_eq!(log["recording"], true);
        assert_eq!(log["total"], 2);
        let rows: Vec<_> = log["requests"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                let action = row["action"].as_str().unwrap();
                (
                    row["number"].as_u64().unwrap(),
                    action.rsplit('/').next().unwrap().to_owned(),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                (1, "GetHostname".to_owned()),
                (2, "GetDeviceInformation".to_owned())
            ]
        );
        assert!(
            log["requests"][0]["body"]
                .as_str()
                .unwrap()
                .contains("GetHostname")
        );

        assert_eq!(
            call(&server, "DELETE", "/mock/web/requests", None).await.0,
            204
        );
        let (_, log) = json_of(&server, "GET", "/mock/web/requests", None).await;
        assert_eq!(log["total"], 0);
    }
}
