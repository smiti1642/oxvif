//! Health of all cameras in a Group or View.

use std::{
    pin::Pin,
    sync::Arc,
    task::{Context, Poll},
};

use axum::{
    BoxError,
    body::{Body, Bytes},
    extract::{Extension, Path, State},
    http::header,
    response::{IntoResponse, Response},
};
use futures_core::Stream;
use tokio::task::JoinSet;

use super::{
    Service,
    api::{Call, ResourceId},
    contract::{DeviceHealth, Failure},
};
use crate::{AppError, Application, ErrorCode};

/// One line for each camera, as soon as its checks are done. Dropping this, when
/// the client disconnects, stops the checks that are left.
struct Lines(JoinSet<Result<Bytes, serde_json::Error>>);

impl Stream for Lines {
    type Item = Result<Bytes, BoxError>;

    fn poll_next(mut self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        // An error breaks the connection, so that the client does not take the
        // lines it has for all of them.
        self.0
            .poll_join_next(context)
            .map(|line| line.map(|line| Ok(line??)))
    }
}

pub(super) async fn group_health(
    State(service): State<Arc<Service>>,
    Extension(call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let members = members(&service, id, Failure::GroupNotFound, |application, id| {
        let group = application.registry().get_group(id)?;
        Ok(group
            .members
            .into_iter()
            .map(|member| member.device_id)
            .collect())
    });
    respond(&service, call, members.await)
}

pub(super) async fn view_health(
    State(service): State<Arc<Service>>,
    Extension(call): Extension<Call>,
    id: ResourceId,
) -> Response {
    let members = members(&service, id, Failure::ViewNotFound, |application, id| {
        let devices = application.registry().evaluate_view(id)?;
        Ok(devices.into_iter().map(|device| device.id).collect())
    });
    respond(&service, call, members.await)
}

async fn members(
    service: &Service,
    id: ResourceId,
    not_found: Failure,
    list: impl FnOnce(&Application, &str) -> Result<Vec<String>, AppError> + Send + 'static,
) -> Result<Vec<String>, Failure> {
    let Ok(Path(id)) = id else {
        return Err(not_found);
    };
    service
        .devices
        .application(move |application| list(application, &id))
        .await
        .map_err(|failure| match failure {
            // The second one is an ID that cannot exist.
            Failure::Service(ErrorCode::ResourceNotFound | ErrorCode::InvalidArgument) => not_found,
            failure => failure,
        })
}

fn respond(service: &Arc<Service>, call: Call, members: Result<Vec<String>, Failure>) -> Response {
    let members = match members {
        Ok(members) => members,
        Err(failure) => return call.fail(failure),
    };
    let mut checks = JoinSet::new();
    for id in members {
        let (service, call) = (service.clone(), call.clone());
        checks.spawn(async move {
            let result = async {
                let turn = service.devices.patient_turn(&id).await?;
                turn.health().await.map(DeviceHealth::from)
            }
            .await;
            let reason = result.as_ref().err().and_then(Failure::reason);
            service.metrics.device(&id, reason);
            call.line(id, result)
        });
    }
    let content_type = [(header::CONTENT_TYPE, "application/x-ndjson")];
    let body = Body::from_stream(Lines(checks));
    call.outcome(None, (content_type, body).into_response())
}
