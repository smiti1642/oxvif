//! Endpoints that control the simulated cameras of `--mock`.

use std::sync::Arc;

use axum::{
    Json, Router,
    body::Bytes,
    extract::{
        DefaultBodyLimit, Extension, Path, State,
        rejection::{BytesRejection, JsonRejection, PathRejection},
    },
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use oxvif::mock::{DeviceState, MockServer};
use serde::{Deserialize, Serialize};

use super::{
    Service,
    api::{Call, ResourceId},
    contract::Failure,
    fleet::{MAX_FILE_BYTES, MockFleet, parse_state},
};
use crate::ErrorCode;

pub(super) fn router() -> Router<Arc<Service>> {
    Router::new()
        .route("/v1/mock/reset", post(reset))
        .route("/v1/mock/devices/{id}/state", get(state).put(set_state))
        .route(
            "/v1/mock/devices/{id}/faults",
            post(inject_fault).delete(clear_faults),
        )
        .route(
            "/v1/mock/devices/{id}/digital-inputs/{token}",
            post(set_digital_input),
        )
        .route(
            "/v1/mock/devices/{id}/requests",
            get(requests).delete(clear_requests),
        )
        .layer(DefaultBodyLimit::max(MAX_FILE_BYTES as usize))
}

/// A SOAP fault for the next request with a matching action.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InjectedFault {
    action: String,
    #[serde(default = "receiver")]
    code: String,
    #[serde(default = "injected")]
    reason: String,
}

fn receiver() -> String {
    "s:Receiver".to_owned()
}

fn injected() -> String {
    "Injected fault".to_owned()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DigitalInput {
    state: DigitalInputState,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum DigitalInputState {
    Active,
    Inactive,
    Pulse,
}

#[derive(Serialize)]
struct RecordedRequests {
    requests: Vec<RecordedRequest>,
    dropped: u64,
}

#[derive(Serialize)]
struct RecordedRequest {
    action: String,
    path: String,
    body: String,
}

impl Service {
    /// Run an operation on the simulated cameras. It can write to the temporary
    /// registry, which blocks.
    async fn control<T: Send + 'static>(
        &self,
        operation: impl FnOnce(&MockFleet) -> Result<T, Failure> + Send + 'static,
    ) -> Result<T, Failure> {
        let fleet = self.fleet.clone().ok_or(Failure::NotFound)?;
        tokio::task::spawn_blocking(move || operation(&fleet))
            .await
            .map_err(|_| Failure::Service(ErrorCode::Internal))?
    }

    async fn on_device<T: Send + 'static>(
        &self,
        id: String,
        operation: impl FnOnce(&MockServer) -> T + Send + 'static,
    ) -> Result<T, Failure> {
        self.control(move |fleet| fleet.on_device(&id, operation))
            .await
    }
}

fn done(call: Call, result: Result<(), Failure>) -> Response {
    match result {
        Ok(()) => call.outcome(None, StatusCode::NO_CONTENT.into_response()),
        Err(failure) => call.fail(failure),
    }
}

fn body<T>(body: Result<Json<T>, JsonRejection>) -> Result<T, Failure> {
    // The reason of a rejection can quote the body.
    body.map(|Json(body)| body).map_err(|_| {
        Failure::InvalidArgument(
            "The body is not the JSON object that this endpoint takes.".to_owned(),
        )
    })
}

async fn reset(State(service): State<Arc<Service>>, Extension(call): Extension<Call>) -> Response {
    let result = service.control(MockFleet::reset).await;
    service.devices.forget_all();
    done(call, result)
}

async fn state(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        service
            .on_device(id, |device| device.device().read().clone())
            .await
    }
    .await;
    call.reply(result)
}

async fn set_state(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        let state = body
            .ok()
            .and_then(|body| read_state(&headers, &body))
            .ok_or_else(|| {
                Failure::InvalidArgument(
                    "The body is not a device state of at most 4 MiB, as application/json or application/toml."
                        .to_owned(),
                )
            })?;
        service
            .control(move |fleet| fleet.set_state(&id, state))
            .await
    }
    .await;
    done(call, result)
}

fn read_state(headers: &HeaderMap, body: &[u8]) -> Option<DeviceState> {
    let content_type = headers.get(header::CONTENT_TYPE)?.to_str().ok()?;
    match content_type.split(';').next()?.trim() {
        "application/json" => serde_json::from_slice(body).ok(),
        "application/toml" => parse_state(std::str::from_utf8(body).ok()?).ok(),
        _ => None,
    }
}

async fn inject_fault(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
    fault: Result<Json<InjectedFault>, JsonRejection>,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        let fault = body(fault)?;
        if fault.action.is_empty() {
            return Err(Failure::InvalidArgument("`action` is empty.".to_owned()));
        }
        service
            .on_device(id, move |device| {
                device.inject_fault(fault.action, fault.code, fault.reason);
            })
            .await
    }
    .await;
    done(call, result)
}

async fn clear_faults(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        service.on_device(id, MockServer::clear_faults).await
    }
    .await;
    done(call, result)
}

async fn set_digital_input(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    path: Result<Path<(String, String)>, PathRejection>,
    input: Result<Json<DigitalInput>, JsonRejection>,
) -> Response {
    let result = async {
        let (id, token) = match path {
            Ok(Path((id, token))) => (Ok(Path(id)), token),
            Err(rejection) => (Err(rejection), String::new()),
        };
        let id = call.device(id)?;
        let input = body(input)?;
        let found = service
            .on_device(id, move |device| match input.state {
                DigitalInputState::Active => device.set_digital_input(&token, true),
                DigitalInputState::Inactive => device.set_digital_input(&token, false),
                DigitalInputState::Pulse => device.pulse_digital_input(&token),
            })
            .await?;
        if found {
            Ok(())
        } else {
            Err(Failure::DigitalInputNotFound)
        }
    }
    .await;
    done(call, result)
}

async fn requests(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        let recorded = service.on_device(id, MockServer::requests).await?;
        Ok(RecordedRequests {
            requests: recorded
                .requests
                .into_iter()
                .map(|request| RecordedRequest {
                    action: request.action,
                    path: request.path,
                    body: request.body,
                })
                .collect(),
            dropped: recorded.dropped,
        })
    }
    .await;
    call.reply(result)
}

async fn clear_requests(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        service.on_device(id, MockServer::clear_requests).await
    }
    .await;
    done(call, result)
}
