//! The HTTP interface.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::pool::Pool;
use crate::render::{ENTRY, Failure, Job, Kind, Rendered};

pub struct Server {
    pub templates: PathBuf,
    pub pool: Pool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    template: String,
    data: Option<Box<RawValue>>,
}

pub fn router(server: Server, max_request_bytes: usize) -> Router {
    Router::new()
        .route("/api/v1/render", post(render))
        .layer(DefaultBodyLimit::max(max_request_bytes))
        .with_state(Arc::new(server))
}

fn status(kind: Kind) -> StatusCode {
    match kind {
        Kind::BadRequest | Kind::BadData => StatusCode::BAD_REQUEST,
        Kind::UnknownTemplate => StatusCode::NOT_FOUND,
        Kind::TemplateError => StatusCode::UNPROCESSABLE_ENTITY,
        Kind::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        Kind::Busy => StatusCode::SERVICE_UNAVAILABLE,
        Kind::Timeout => StatusCode::GATEWAY_TIMEOUT,
        Kind::Internal => StatusCode::INTERNAL_SERVER_ERROR,
    }
}

fn refused(failure: Failure) -> Response {
    let body = serde_json::to_string(&failure).unwrap_or_default();
    let kind = [(header::CONTENT_TYPE, "application/json")];
    (status(failure.kind), kind, body).into_response()
}

/// Names that cannot point outside the templates folder.
fn is_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn job(server: &Server, body: Result<Bytes, BytesRejection>) -> Result<(String, Job), Failure> {
    let body = body.map_err(|rejection| {
        let kind = match rejection.status() {
            StatusCode::PAYLOAD_TOO_LARGE => Kind::TooLarge,
            _ => Kind::BadRequest,
        };
        Failure::new(kind, rejection.body_text())
    })?;
    let request: Request = serde_json::from_slice(&body).map_err(|error| {
        Failure::new(
            Kind::BadRequest,
            format!("The request is not understood: {error}"),
        )
    })?;
    let folder = server.templates.join(&request.template);
    if !is_name(&request.template) || !folder.join(ENTRY).is_file() {
        return Err(Failure::new(
            Kind::UnknownTemplate,
            "There is no template of that name.",
        ));
    }
    let data = match request.data {
        Some(data) => data.get().to_owned(),
        None => "{}".into(),
    };
    Ok((request.template, Job { folder, data }))
}

async fn render(
    State(server): State<Arc<Server>>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let started = Instant::now();
    let (name, job) = match job(&server, body) {
        Ok(found) => found,
        Err(failure) => return refused(failure),
    };
    let result = server.pool.render(&job).await;
    let took = started.elapsed().as_millis();
    match result {
        Ok(Rendered { pdf, warnings }) => {
            println!("render template={name} status=200 ms={took}");
            for warning in warnings {
                println!("warning template={name} {warning}");
            }
            ([(header::CONTENT_TYPE, "application/pdf")], pdf).into_response()
        }
        Err(failure) => {
            let code = status(failure.kind).as_u16();
            println!("render template={name} status={code} ms={took}");
            refused(failure)
        }
    }
}
