//! The settings page of a mock camera.
//!
//! A real camera has a web page for its settings next to ONVIF. The mock has
//! one too, so that a person can look at a simulated camera and change it by
//! hand while a client is under test. The page reads and writes the same
//! [`DeviceState`] that the ONVIF handlers use, as one JSON document.
//!
//! Like the other test hooks of the mock, the page asks for no login.

use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::{
    Json, Router,
    extract::State,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde_json::{Map, Value, json};

use super::Ctx;
use crate::mock::state::DeviceState;

const PAGE: &str = include_str!("web/index.html");
const STYLE: &str = include_str!("web/app.css");
const SCRIPT: &str = include_str!("web/app.js");
/// The page loads nothing from elsewhere and runs no inline script.
const CONTENT_SECURITY_POLICY: &str = "default-src 'self'; img-src 'self' data:";
/// Requests that one answer of the request log holds.
const SHOWN_REQUESTS: usize = 100;

pub(super) fn routes() -> Router<Arc<Ctx>> {
    Router::new()
        .route("/", get(page))
        .route("/mock/web/app.css", get(style))
        .route("/mock/web/app.js", get(script))
        .route(
            "/mock/web/state",
            get(read_state).patch(patch_state).put(replace_state),
        )
        .route("/mock/web/reset", post(reset))
        .route("/mock/web/faults", get(read_faults))
        .route(
            "/mock/web/requests",
            get(read_requests).delete(clear_requests),
        )
}

fn asset(content_type: &'static str, body: &'static str) -> Response {
    (
        [
            (header::CONTENT_TYPE, content_type),
            (header::CACHE_CONTROL, "no-cache"),
            (header::CONTENT_SECURITY_POLICY, CONTENT_SECURITY_POLICY),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        body,
    )
        .into_response()
}

async fn page() -> Response {
    asset("text/html; charset=utf-8", PAGE)
}

async fn style() -> Response {
    asset("text/css; charset=utf-8", STYLE)
}

async fn script() -> Response {
    asset("text/javascript; charset=utf-8", SCRIPT)
}

/// The state with what the page shows besides it.
fn document(ctx: &Ctx) -> Value {
    let state = serde_json::to_value(&*ctx.state.read()).unwrap_or(Value::Null);
    #[cfg(feature = "metamorph")]
    let replays_recording = ctx.replay.is_some();
    #[cfg(not(feature = "metamorph"))]
    let replays_recording = false;
    json!({
        "state": state,
        "meta": {
            "address": ctx.base,
            "version": env!("CARGO_PKG_VERSION"),
            "auth_enforced": ctx.enforce_auth,
            "records_requests": ctx.requests.is_some(),
            "replays_recording": replays_recording,
            "uptime_s": ctx.started.elapsed().as_secs(),
            "unix_time": SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |time| time.as_secs()),
        },
    })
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
async fn read_state(State(ctx): State<Arc<Ctx>>) -> Json<Value> {
    Json(document(&ctx))
}

/// `PATCH /mock/web/state` with a JSON merge patch. ONVIF reads see the change
/// at once; subscriptions stay.
async fn patch_state(State(ctx): State<Arc<Ctx>>, Json(patch): Json<Value>) -> Response {
    let changed = ctx
        .state
        .modify_returning_if(|device| change(device, &patch), Result::is_ok);
    match changed {
        Ok(()) => Json(document(&ctx)).into_response(),
        Err(message) => refusal(message),
    }
}

/// `PUT /mock/web/state` with a whole state, as exported by the page. The
/// camera behaves as if it had been restarted with it.
async fn replace_state(State(ctx): State<Arc<Ctx>>, Json(state): Json<Value>) -> Response {
    match serde_json::from_value::<DeviceState>(state) {
        Ok(state) => {
            ctx.state.replace(state);
            Json(document(&ctx)).into_response()
        }
        Err(error) => refusal(error.to_string()),
    }
}

/// `POST /mock/web/reset`: back to the state the server started with, without
/// queued faults and recorded requests.
async fn reset(State(ctx): State<Arc<Ctx>>) -> Json<Value> {
    ctx.state.replace(ctx.initial.clone());
    ctx.faults.clear_all();
    if let Some(requests) = &ctx.requests {
        requests.clear();
    }
    Json(document(&ctx))
}

/// `GET /mock/web/faults`: the faults that wait for a request.
async fn read_faults(State(ctx): State<Arc<Ctx>>) -> Json<Value> {
    let faults: Vec<Value> = ctx
        .faults
        .pending_snapshot()
        .into_iter()
        .map(|fault| json!({"action": fault.action_suffix, "code": fault.code, "reason": fault.reason}))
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
    use serde_json::{Value, json};

    use super::merge;
    use crate::OnvifClient;
    use crate::mock::{DeviceState, MockServer};

    /// A minimal HTTP/1.1 client: the crate has none for plain requests.
    async fn call(
        server: &MockServer,
        method: &str,
        path: &str,
        body: Option<&Value>,
    ) -> (u16, String, String) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let authority = server.base_url().trim_start_matches("http://").to_owned();
        let mut stream = tokio::net::TcpStream::connect(&authority).await.unwrap();
        let body = body.map(Value::to_string).unwrap_or_default();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: {authority}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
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
    async fn the_page_and_its_files_are_served_with_their_types() {
        let server = MockServer::start().await.unwrap();
        for (path, content_type, marker) in [
            ("/", "content-type: text/html", "<title>Mock camera</title>"),
            ("/mock/web/app.css", "content-type: text/css", ".sidebar"),
            (
                "/mock/web/app.js",
                "content-type: text/javascript",
                "/mock/web/state",
            ),
        ] {
            let (status, head, content) = call(&server, "GET", path, None).await;
            assert_eq!(status, 200, "{path}");
            assert!(head.contains(content_type), "{path}: {head}");
            assert!(
                head.contains("content-security-policy: default-src 'self'"),
                "{head}"
            );
            assert!(content.contains(marker), "{path}");
        }
        // The page names its files by the paths that serve them.
        let (_, _, page) = call(&server, "GET", "/", None).await;
        assert!(page.contains("href=\"/mock/web/app.css\""));
        assert!(page.contains("src=\"/mock/web/app.js\""));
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
            json!([{"action": "GetProfiles", "code": "ter:NotAuthorized", "reason": "Injected-54"}])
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
