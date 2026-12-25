//! The HTTP interface.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use serde::Deserialize;
use serde_json::value::RawValue;

use crate::database::Database;
use crate::pool::Pool;
use crate::render::{Failure, Job, Kind, Rendered};
use crate::source::{self, Params};
use crate::store::{Store, is_label, is_name};

pub struct Server {
    pub store: Mutex<Store>,
    pub pool: Pool,
    pub database: Database,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    template: String,
    /// The active one if not given.
    version: Option<String>,
    data: Option<Box<RawValue>>,
    /// For a report with queries.
    params: Option<Params>,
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
        Kind::Unauthorized => StatusCode::UNAUTHORIZED,
        Kind::UnknownTemplate | Kind::NoData => StatusCode::NOT_FOUND,
        Kind::Database => StatusCode::BAD_GATEWAY,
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
    let mut response = (status(failure.kind), kind, body).into_response();
    if failure.kind == Kind::Unauthorized {
        let bearer = header::HeaderValue::from_static("Bearer");
        response
            .headers_mut()
            .insert(header::WWW_AUTHENTICATE, bearer);
    }
    response
}

/// The id of the key a request carries.
fn key_of(server: &Server, headers: &HeaderMap) -> Result<String, Failure> {
    let key = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "));
    let found = match key {
        Some(key) => server
            .store
            .lock()
            .map_err(|_| Failure::new(Kind::Internal, "The key store is not usable."))?
            .check_key(key.trim())
            .map_err(|e| Failure::new(Kind::Internal, e))?,
        None => None,
    };
    // Either scope may render.
    found.map(|(id, _)| id).ok_or_else(|| {
        Failure::new(
            Kind::Unauthorized,
            "Send a key in force as \"Authorization: Bearer <key>\".",
        )
    })
}

/// What to render, and the names to say it by.
struct Found {
    template: String,
    version: String,
    folder: PathBuf,
    data: Option<String>,
    params: Option<Params>,
}

fn job(server: &Server, body: Result<Bytes, BytesRejection>) -> Result<Found, Failure> {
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
    let version = request.version.as_deref();
    let found = if is_name(&request.template) && version.is_none_or(is_label) {
        let store = server
            .store
            .lock()
            .map_err(|_| Failure::new(Kind::Internal, "The template store is not usable."))?;
        store
            .find(&request.template, version)
            .map_err(|e| Failure::new(Kind::Internal, e))?
    } else {
        None
    };
    let Some(found) = found else {
        let message = match version {
            Some(_) => "There is no such version of a template of that name.",
            None => "There is no template of that name with an active version.",
        };
        return Err(Failure::new(Kind::UnknownTemplate, message));
    };
    Ok(Found {
        template: request.template,
        version: found.version,
        folder: found.folder,
        data: request.data.map(|data| data.get().to_owned()),
        params: request.params,
    })
}

async fn render(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let started = Instant::now();
    // Nothing is said about templates to someone without a key.
    let key = match key_of(&server, &headers) {
        Ok(key) => key,
        Err(failure) => {
            println!("render status={}", status(failure.kind).as_u16());
            return refused(failure);
        }
    };
    let Found {
        template,
        version,
        folder,
        data,
        params,
    } = match job(&server, body) {
        Ok(found) => found,
        Err(failure) => return refused(failure),
    };
    let result = match source::data(&server.database, &folder, data, params).await {
        Ok(data) => server.pool.render(&Job { folder, data }).await,
        Err(failure) => Err(failure),
    };
    let took = started.elapsed().as_millis();
    match result {
        Ok(Rendered { pdf, warnings }) => {
            println!("render template={template} version={version} key={key} status=200 ms={took}");
            for warning in warnings {
                println!("warning template={template} version={version} {warning}");
            }
            let headers = [
                (header::CONTENT_TYPE.as_str(), "application/pdf".to_owned()),
                ("x-template-version", version),
            ];
            (headers, pdf).into_response()
        }
        Err(failure) => {
            let code = status(failure.kind).as_u16();
            println!(
                "render template={template} version={version} key={key} status={code} ms={took}"
            );
            if let Some(detail) = &failure.detail {
                println!("error template={template} version={version} {detail}");
            }
            refused(failure)
        }
    }
}
