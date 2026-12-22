//! Endpoints of the gateway.

use std::{sync::Arc, time::Instant};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{
        Extension, Path, Query, State,
        rejection::{PathRejection, QueryRejection},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::get,
};
use oxvif::media_workflow::StreamRequest;
use serde::{Deserialize, Serialize};

use super::{
    Service, batch,
    contract::{
        Answer, Device, DeviceCapabilities, DeviceHealth, DeviceInformation, DeviceList,
        ErrorResponse, Failure, Liveness, MediaProfileList, Meta, StreamUri, Success, Warning,
        service_name, without_userinfo,
    },
    control,
};
use crate::{device_read, validate_device_id};

/// The OpenAPI document of `/v1`.
pub const OPENAPI: &str = include_str!("../../schema/oxvif-service-v1.openapi.json");

/// One request, from its arrival to its log line.
#[derive(Clone, Debug)]
pub(super) struct Call {
    pub(super) request_id: String,
    pub(super) started: Instant,
    device_id: Option<String>,
}

/// What a response tells the log besides its status.
#[derive(Clone, Debug, Default)]
pub(super) struct Outcome {
    pub(super) device_id: Option<String>,
    pub(super) reason: Option<&'static str>,
}

/// An ID from the path; an error if it is not even text.
pub(super) type ResourceId = Result<Path<String>, PathRejection>;
type ProfileToken = Result<Query<ProfileQuery>, QueryRejection>;

#[derive(Deserialize)]
pub(super) struct ProfileQuery {
    profile: String,
}

impl Call {
    pub(super) fn new(request_id: String) -> Self {
        Self {
            request_id,
            started: Instant::now(),
            device_id: None,
        }
    }

    /// Take the device ID from the path.
    pub(super) fn device(&mut self, id: ResourceId) -> Result<String, Failure> {
        let Ok(Path(id)) = id else {
            return Err(Failure::DeviceNotFound);
        };
        validate_device_id(&id).map_err(|_| Failure::DeviceNotFound)?;
        self.device_id = Some(id.clone());
        Ok(id)
    }

    fn meta(&self) -> Meta {
        Meta {
            request_id: self.request_id.clone(),
            device_id: self.device_id.clone(),
            elapsed_ms: self.elapsed_ms(),
        }
    }

    pub(super) fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    pub(super) fn outcome(self, reason: Option<&'static str>, mut response: Response) -> Response {
        response.extensions_mut().insert(Outcome {
            device_id: self.device_id,
            reason,
        });
        response
    }

    pub(super) fn reply<T: Serialize>(self, result: Result<T, Failure>) -> Response {
        self.answer(result.map(|data| Answer {
            data,
            warnings: Vec::new(),
        }))
    }

    fn answer<T: Serialize>(self, result: Result<Answer<T>, Failure>) -> Response {
        match result {
            Ok(Answer { data, warnings }) => {
                let body = Success {
                    ok: true,
                    data,
                    warnings,
                    meta: self.meta(),
                };
                self.outcome(None, Json(body).into_response())
            }
            Err(failure) => self.fail(failure),
        }
    }

    /// The answer for one of several devices, as one line.
    pub(super) fn line<T: Serialize>(
        mut self,
        id: String,
        result: Result<T, Failure>,
    ) -> Result<Bytes, serde_json::Error> {
        self.device_id = Some(id);
        let meta = self.meta();
        let mut line = match result {
            Ok(data) => serde_json::to_vec(&Success {
                ok: true,
                data,
                warnings: Vec::new(),
                meta,
            }),
            Err(failure) => serde_json::to_vec(&ErrorResponse {
                ok: false,
                error: failure.detail(),
                meta,
            }),
        }?;
        line.push(b'\n');
        Ok(line.into())
    }

    pub(super) fn fail(mut self, failure: Failure) -> Response {
        // Only a registered ID is repeated in the answer and in the log. An
        // unknown one can be anything, including a misplaced secret.
        if !matches!(
            failure,
            Failure::Device(_) | Failure::ProfileNotFound | Failure::DigitalInputNotFound
        ) {
            self.device_id = None;
        }
        let status = failure.status();
        let reason = failure.reason();
        let body = ErrorResponse {
            ok: false,
            error: failure.detail(),
            meta: self.meta(),
        };
        let mut response = (status, Json(body)).into_response();
        if status == StatusCode::UNAUTHORIZED {
            response
                .headers_mut()
                .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
        }
        if reason == Some("busy") {
            response
                .headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("1"));
        }
        self.outcome(reason, response)
    }
}

pub(super) const LIVENESS_PATH: &str = "/healthz";

pub(super) fn router(is_mock: bool) -> Router<Arc<Service>> {
    let router = Router::new()
        .route(LIVENESS_PATH, get(liveness))
        .route("/openapi.json", get(openapi))
        .route("/v1/devices", get(devices))
        .route("/v1/devices/{id}", get(device))
        .route("/v1/devices/{id}/info", get(information))
        .route("/v1/devices/{id}/capabilities", get(capabilities))
        .route("/v1/devices/{id}/profiles", get(profiles))
        .route("/v1/devices/{id}/stream-uri", get(stream_uri))
        .route("/v1/devices/{id}/snapshot", get(snapshot))
        .route("/v1/devices/{id}/health", get(health))
        .route("/v1/devices/{id}/events", get(events))
        .route("/v1/groups/{id}/health", get(batch::group_health))
        .route("/v1/views/{id}/health", get(batch::view_health))
        .route("/metrics", get(metrics));
    let router = if is_mock {
        router.merge(control::router())
    } else {
        router
    };
    router
        .fallback(not_found)
        .method_not_allowed_fallback(method_not_allowed)
}

async fn not_found(Extension(call): Extension<Call>) -> Response {
    call.fail(Failure::NotFound)
}

async fn method_not_allowed(Extension(call): Extension<Call>) -> Response {
    call.fail(Failure::MethodNotAllowed)
}

async fn liveness() -> Json<Liveness> {
    Json(Liveness { status: "ok" })
}

async fn openapi() -> Response {
    ([(header::CONTENT_TYPE, "application/json")], OPENAPI).into_response()
}

async fn metrics(State(service): State<Arc<Service>>) -> Response {
    let content_type = "text/plain; version=0.0.4; charset=utf-8";
    ([(header::CONTENT_TYPE, content_type)], service.metrics()).into_response()
}

async fn devices(
    State(service): State<Arc<Service>>,
    Extension(call): Extension<Call>,
) -> Response {
    let list = service
        .devices
        .application(|application| {
            let (devices, _) = application.registry().list()?;
            Ok(devices
                .into_iter()
                .map(|view| {
                    let has_credentials = application.has_credentials(&view);
                    Device::new(view, has_credentials)
                })
                .collect())
        })
        .await;
    call.reply(list.map(|devices| DeviceList { devices }))
}

async fn device(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        service
            .devices
            .application(move |application| {
                let view = application.registry().get(&id)?;
                let has_credentials = application.has_credentials(&view);
                Ok(Device::new(view, has_credentials))
            })
            .await
    }
    .await;
    call.reply(result)
}

async fn information(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let result = async {
        let turn = service.devices.turn(&call.device(id)?).await?;
        turn.read(
            |session| async move { Ok(DeviceInformation::from(session.get_device_info().await?)) },
        )
        .await
    }
    .await;
    call.reply(result)
}

async fn capabilities(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let result = async {
        let turn = service.devices.turn(&call.device(id)?).await?;
        turn.read(|session| async move { Ok(DeviceCapabilities::from(session.capabilities())) })
            .await
    }
    .await;
    call.reply(result)
}

async fn profiles(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let result = async {
        let turn = service.devices.turn(&call.device(id)?).await?;
        let options = turn.options();
        turn.read(|session| async move {
            let catalogue = device_read::catalogue(&session, options).await?;
            let encoders = device_read::encoders(&session, options, catalogue.service).await;
            let warnings = encoders
                .as_ref()
                .err()
                .map(|_| Warning {
                    code: "VIDEO_SETTINGS_UNAVAILABLE",
                    message: "The device did not return its video encoder settings.".to_owned(),
                })
                .into_iter()
                .collect();
            Ok(Answer {
                data: MediaProfileList::new(&catalogue, encoders.as_ref().ok()),
                warnings,
            })
        })
        .await
    }
    .await;
    call.answer(result)
}

/// A device that is asked without a profile answers for its default lens, and
/// nothing in the answer shows it. The token is therefore required.
fn required_profile(query: ProfileToken) -> Result<String, Failure> {
    match query {
        Ok(Query(ProfileQuery { profile })) if !profile.is_empty() => Ok(profile),
        _ => Err(Failure::InvalidArgument(
            "Set the query parameter `profile` to exactly one profile token.".to_owned(),
        )),
    }
}

async fn stream_uri(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
    profile: ProfileToken,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        let token = &required_profile(profile)?;
        let turn = service.devices.turn(&id).await?;
        let options = turn.options();
        turn.read(|session| async move {
            let catalogue = device_read::catalogue(&session, options).await?;
            let profile = catalogue
                .select(Some(token))
                .map_err(|_| Failure::ProfileNotFound)?;
            let uri = session
                .media_stream_uri(&profile, StreamRequest::Rtsp)
                .await?;
            Ok(StreamUri {
                uri: without_userinfo(uri.uri()),
                profile: token.clone(),
                media_service: service_name(uri.service()),
            })
        })
        .await
    }
    .await;
    call.reply(result)
}

async fn snapshot(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
    profile: ProfileToken,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        let token = &required_profile(profile)?;
        let turn = service.devices.turn(&id).await?;
        let options = turn.options();
        let uri = turn
            .read(|session| async move {
                let catalogue = device_read::catalogue(&session, options).await?;
                let profile = catalogue
                    .select(Some(token))
                    .map_err(|_| Failure::ProfileNotFound)?;
                Ok(session.media_snapshot_uri(&profile).await?)
            })
            .await?;
        turn.image(uri.uri()).await
    }
    .await;
    match result {
        Ok((image, signature)) => {
            let content_type = match signature {
                "png" => "image/png",
                "bmp" => "image/bmp",
                _ => "image/jpeg",
            };
            let response = ([(header::CONTENT_TYPE, content_type)], image).into_response();
            call.outcome(None, response)
        }
        Err(failure) => call.fail(failure),
    }
}

async fn health(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let result = async {
        let turn = service.devices.turn(&call.device(id)?).await?;
        turn.health().await.map(DeviceHealth::from)
    }
    .await;
    call.reply(result)
}

async fn events(
    State(service): State<Arc<Service>>,
    Extension(mut call): Extension<Call>,
    id: ResourceId,
    headers: HeaderMap,
) -> Response {
    let result = async {
        let id = call.device(id)?;
        // An unreadable ID is unknown, and an unknown one is answered with a gap.
        let last_event_id = headers
            .get("last-event-id")
            .map(|value| value.to_str().unwrap_or_default());
        service.events.open(&id, last_event_id).await
    }
    .await;
    match result {
        Ok(client) => {
            let content_type = [(header::CONTENT_TYPE, "text/event-stream")];
            let response = (content_type, Body::from_stream(client)).into_response();
            call.outcome(None, response)
        }
        Err(failure) => call.fail(failure),
    }
}
