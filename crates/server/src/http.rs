//! The HTTP interface.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path as Parts, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;
use serde_json::json;
use serde_json::value::RawValue;
use tokio::sync::Notify;

use crate::accounts::{self, Accounts};
use crate::admin;
use crate::batch;
use crate::database::Database;
use crate::delivery::{self, Deliver, Delivery, Target};
use crate::example::{asked, example};
use crate::jobs::{Jobs, STATUSES, State as JobState, Wanted};
use crate::keys::Permissions;
use crate::metrics::Metrics;
use crate::page;
use crate::pool::Pool;
use crate::protect::{Protect, Vault};
use crate::publish::{strip, unpack};
use crate::render::{Failure, Job, Kind, Rendered};
use crate::schedule;
use crate::setup;
use crate::sign::{Signer, finished};
use crate::source::{self, Params};
use crate::store::{State as Version, Store, is_label, is_name};
use crate::users::TOKEN;
use typesmith_connect::Report;

pub struct Server {
    pub store: Mutex<Store>,
    pub pool: Pool,
    pub database: Database,
    /// Where uploads are unpacked, inside the data folder.
    pub uploads: PathBuf,
    pub max_template_bytes: usize,
    pub jobs: Jobs,
    pub delivery: Delivery,
    /// What PDFs are signed with, if the settings give a certificate.
    pub signer: Option<Arc<Signer>>,
    pub vault: Vault,
    /// What an admin had set up in the page when the server started.
    pub setup: setup::Stored,
    /// Why some of that is not in use.
    pub setup_problems: BTreeMap<&'static str, String>,
    pub metrics: Metrics,
    pub started: Instant,
    /// The options the server was started with.
    pub options: Vec<(String, String)>,
    /// The limits it started with.
    pub limits: BTreeMap<&'static str, u64>,
    /// Held while the settings are being changed.
    pub changing: Mutex<()>,
    pub restarting: AtomicBool,
    pub restart: Notify,
    pub accounts: Accounts,
}

impl Server {
    /// The value an option was given; the last one counts.
    pub fn option(&self, name: &str) -> Option<&str> {
        let found = self.options.iter().rev().find(|(n, _)| n == name);
        found.map(|(_, value)| value.as_str())
    }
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
    /// For a job: who is sent the PDF, and which webhooks are told.
    deliver: Option<Deliver>,
    protect: Option<Protect>,
    #[serde(default)]
    sign: bool,
}

impl Server {
    /// The signer, when a signature is asked for.
    pub(crate) fn signer_if(&self, sign: bool) -> Result<Option<Arc<Signer>>, Failure> {
        match (sign, &self.signer) {
            (false, _) => Ok(None),
            (true, Some(signer)) => Ok(Some(signer.clone())),
            (true, None) => Err(Failure::new(
                Kind::BadRequest,
                "Signing is not set up on this server.",
            )),
        }
    }
}

pub fn router(server: Arc<Server>, max_request_bytes: usize, admin_page: bool) -> Router {
    let small = DefaultBodyLimit::max(max_request_bytes);
    let large = DefaultBodyLimit::max(server.max_template_bytes);
    let version = "/api/v1/templates/{name}/versions/{version}";
    Router::new()
        .route("/api/v1/render", post(render).layer(small))
        .route("/metrics", get(metrics))
        .route("/api/v1/jobs", post(submit).layer(small).get(list_jobs))
        .route("/api/v1/jobs/{id}", get(show_job))
        .route("/api/v1/jobs/{id}/pdf", get(job_pdf))
        .route("/api/v1/jobs/{id}/cancel", post(cancel_job))
        .route("/api/v1/jobs/{id}/retry", post(retry_job))
        .merge(batch::routes(large))
        .merge(schedule::routes())
        .merge(delivery::routes())
        .route(version, post(publish).layer(large))
        .route(
            "/api/v1/admin/templates/{name}/preview",
            post(preview).layer(small),
        )
        .route("/api/v1/templates/{name}/inputs", get(inputs))
        .route(&format!("{version}/example"), get(show_example))
        .route(&format!("{version}/data"), post(report_data).layer(small))
        .merge(admin::routes())
        .merge(accounts::routes())
        .merge(if admin_page {
            page::routes()
        } else {
            Router::new()
        })
        .with_state(server)
}

fn status(kind: Kind) -> StatusCode {
    match kind {
        Kind::BadRequest | Kind::BadData => StatusCode::BAD_REQUEST,
        Kind::Unauthorized => StatusCode::UNAUTHORIZED,
        Kind::Forbidden => StatusCode::FORBIDDEN,
        Kind::UnknownTemplate | Kind::UnknownJob | Kind::NoData => StatusCode::NOT_FOUND,
        Kind::Conflict => StatusCode::CONFLICT,
        Kind::Database => StatusCode::BAD_GATEWAY,
        Kind::TemplateError => StatusCode::UNPROCESSABLE_ENTITY,
        Kind::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
        Kind::TooManyTries => StatusCode::TOO_MANY_REQUESTS,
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

/// What a request carries after "Authorization: Bearer".
pub(crate) fn bearer(headers: &HeaderMap) -> Option<&str> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
}

/// Who a request is from, by its key or its session: the key's id, or
/// `user:<name>`, and what they may do.
pub(crate) fn key_of(
    server: &Server,
    headers: &HeaderMap,
) -> Result<(String, Permissions), Failure> {
    let found = match bearer(headers) {
        Some(token) => {
            let store = server
                .store
                .lock()
                .map_err(|_| Failure::new(Kind::Internal, "The key store is not usable."))?;
            let found = if token.starts_with(TOKEN) {
                store.check_session(token).map(|found| {
                    found.map(|(name, role)| (format!("user:{name}"), role.permissions()))
                })
            } else {
                store.check_key(token)
            };
            found.map_err(|e| Failure::new(Kind::Internal, e))?
        }
        None => None,
    };
    found.ok_or_else(|| {
        Failure::new(
            Kind::Unauthorized,
            "Send a key in force as \"Authorization: Bearer <key>\", or sign in.",
        )
    })
}

pub(crate) fn rejected(rejection: BytesRejection) -> Failure {
    let kind = match rejection.status() {
        StatusCode::PAYLOAD_TOO_LARGE => Kind::TooLarge,
        _ => Kind::BadRequest,
    };
    Failure::new(kind, rejection.body_text())
}

pub(crate) fn parsed<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Failure> {
    serde_json::from_slice(body).map_err(|error| {
        Failure::new(
            Kind::BadRequest,
            format!("The request is not understood: {error}"),
        )
    })
}

/// The id of a key that has one of `wanted`, and all it may do. `what` says what
/// is needed, to someone whose key has none of them.
pub(crate) fn permitted(
    server: &Server,
    headers: &HeaderMap,
    wanted: Permissions,
    what: &str,
) -> Result<(String, Permissions), Failure> {
    let (id, held) = key_of(server, headers)?;
    match held.any(wanted) {
        true => Ok((id, held)),
        false => Err(Failure::new(
            Kind::Forbidden,
            match id.starts_with("user:") {
                true => "Your role does not allow this.".to_owned(),
                false => format!("This needs a key that {what}."),
            },
        )),
    }
}

/// A key that may render and run jobs.
pub(crate) fn reader(
    server: &Server,
    headers: &HeaderMap,
) -> Result<(String, Permissions), Failure> {
    permitted(server, headers, Permissions::READ, "can read")
}

/// Only a draft or an approved version is rendered for those who render.
pub(crate) fn renderable(version: &str, state: Version) -> Result<(), Failure> {
    let why = match state {
        Version::Draft | Version::Approved => return Ok(()),
        Version::Pending => "is waiting to be approved",
        Version::Rejected => "was rejected",
    };
    Err(Failure::new(
        Kind::Conflict,
        format!("Version {version} {why}."),
    ))
}

/// What to render, and the names to say it by.
struct Found {
    template: String,
    version: String,
    folder: PathBuf,
    data: Option<String>,
    params: Option<Params>,
    deliver: Option<Deliver>,
    protect: Option<Protect>,
    sign: bool,
}

/// The version to render, and its folder.
pub(crate) fn found(
    server: &Server,
    template: &str,
    version: Option<&str>,
) -> Result<(String, PathBuf), Failure> {
    let found = if is_name(template) && version.is_none_or(is_label) {
        let store = server
            .store
            .lock()
            .map_err(|_| Failure::new(Kind::Internal, "The template store is not usable."))?;
        store
            .find(template, version)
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
    renderable(&found.version, found.state)?;
    Ok((found.version, found.folder))
}

fn job(server: &Server, body: Result<Bytes, BytesRejection>) -> Result<Found, Failure> {
    let request: Request = parsed(&body.map_err(rejected)?)?;
    let (version, folder) = found(server, &request.template, request.version.as_deref())?;
    Ok(Found {
        template: request.template,
        version,
        folder,
        data: request.data.map(|data| data.get().to_owned()),
        params: request.params,
        deliver: request.deliver,
        protect: request.protect,
        sign: request.sign,
    })
}

async fn render(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let started = Instant::now();
    let response = rendered(&server, headers, body).await;
    let status = response.status().as_u16();
    server.metrics.render(status, started.elapsed());
    response
}

async fn rendered(
    server: &Server,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let started = Instant::now();
    // Nothing is said about templates to someone without a key.
    let key = match reader(server, &headers) {
        Ok((key, _)) => key,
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
        deliver,
        protect,
        sign,
    } = match job(server, body) {
        Ok(found) => found,
        Err(failure) => return refused(failure),
    };
    if deliver.is_some() {
        let message = "deliver is for jobs and batches.";
        return refused(Failure::new(Kind::BadRequest, message));
    }
    if let Some(Err(message)) = protect.as_ref().map(|p| p.check(false)) {
        return refused(Failure::new(Kind::BadRequest, message));
    }
    let signer = match server.signer_if(sign) {
        Ok(signer) => signer,
        Err(failure) => return refused(failure),
    };
    let result = match source::data(&server.database, &folder, data, params).await {
        Ok(data) => match server.pool.render(&Job { folder, data }).await {
            Ok(Rendered { pdf, warnings }) => finished(pdf, protect, signer)
                .await
                .map(|pdf| Rendered { pdf, warnings }),
            Err(failure) => Err(failure),
        },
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

/// Publishing and seeing a report's data take a key that can write.
fn publisher(server: &Server, headers: &HeaderMap) -> Result<String, Failure> {
    permitted(server, headers, Permissions::WRITE, "can publish").map(|(id, _)| id)
}

pub(crate) fn store<'a>(server: &'a Server) -> Result<MutexGuard<'a, Store>, Failure> {
    server
        .store
        .lock()
        .map_err(|_| Failure::new(Kind::Internal, "The template store is not usable."))
}

fn version_of(server: &Server, name: &str, version: &str) -> Result<(PathBuf, Version), Failure> {
    let missing = || Failure::new(Kind::UnknownTemplate, "There is no such version.");
    if !(is_name(name) && is_label(version)) {
        return Err(missing());
    }
    let found = store(server)?
        .find(name, Some(version))
        .map_err(|e| Failure::new(Kind::Internal, e))?;
    found.map(|f| (f.folder, f.state)).ok_or_else(missing)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishOptions {
    #[serde(default)]
    draft: bool,
}

fn accept(
    server: &Server,
    name: &str,
    version: &str,
    draft: bool,
    packed: &[u8],
    key: &str,
) -> Result<serde_json::Value, Failure> {
    static UPLOADS: AtomicU64 = AtomicU64::new(0);
    let number = UPLOADS.fetch_add(1, Ordering::Relaxed);
    let unpacked = server
        .uploads
        .join(format!("{}-{number}", std::process::id()));
    let refused = |e: String| Failure::new(Kind::BadRequest, e);
    let published = unpack(packed, &unpacked, server.max_template_bytes)
        .map_err(refused)
        .and_then(|()| strip(&unpacked).map_err(refused))
        .and_then(|()| {
            // Refused here rather than at the first request for it.
            let report = Report::load(&unpacked).map_err(refused)?;
            match report.filter(|r| !server.database.has(&r.connection)) {
                Some(report) => Err(refused(format!(
                    "The server has no connection called {}. Add it, then publish again.",
                    report.connection
                ))),
                None => Ok(()),
            }
        })
        .and_then(|()| {
            store(server)?
                .submit(&unpacked, name, version, draft, key)
                .map_err(refused)
        });
    let _ = std::fs::remove_dir_all(&unpacked);
    let state = published?;

    let (folder, _) = version_of(server, name, version)?;
    let (request, params) = example(&folder, name).map_err(|e| Failure::new(Kind::Internal, e))?;
    let warnings: Vec<String> = Vec::new();
    Ok(json!({
        "template": name,
        "version": version,
        "draft": draft,
        "state": state,
        "example": request,
        "params": params,
        "warnings": warnings,
    }))
}

pub(crate) fn answered(result: Result<serde_json::Value, Failure>) -> Response {
    match result {
        Ok(value) => {
            let kind = [(header::CONTENT_TYPE, "application/json")];
            (kind, value.to_string()).into_response()
        }
        Err(failure) => {
            if let Some(detail) = &failure.detail {
                println!("error {detail}");
            }
            refused(failure)
        }
    }
}

async fn publish(
    State(server): State<Arc<Server>>,
    Parts((name, version)): Parts<(String, String)>,
    Query(options): Query<PublishOptions>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let result = publisher(&server, &headers).and_then(|key| {
        let body = body.map_err(rejected)?;
        let done = accept(&server, &name, &version, options.draft, &body, &key);
        if let Ok(done) = &done {
            let state = done["state"].as_str().unwrap_or_default();
            println!("publish template={name} version={version} state={state} key={key}");
        }
        done
    });
    answered(result)
}

async fn inputs(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
) -> Response {
    // Whoever may render it may ask what it takes.
    let result = reader(&server, &headers).and_then(|_| {
        let (_, folder) = found(&server, &name, None)?;
        asked(&folder).map_err(|e| Failure::new(Kind::TemplateError, e))
    });
    answered(result)
}

async fn show_example(
    State(server): State<Arc<Server>>,
    Parts((name, version)): Parts<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let wanted = Permissions::WRITE.and(Permissions::APPROVE);
    let result = permitted(&server, &headers, wanted, "can publish or approve").and_then(|_| {
        let (folder, _) = version_of(&server, &name, &version)?;
        let (request, _) = example(&folder, &name).map_err(|e| Failure::new(Kind::Internal, e))?;
        Ok(request)
    });
    answered(result)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DataRequest {
    #[serde(default)]
    params: Params,
}

/// What a published version's queries give, for designing against.
async fn report_data(
    State(server): State<Arc<Server>>,
    Parts((name, version)): Parts<(String, String)>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let gathered = async {
        let key = publisher(&server, &headers)?;
        // Offered for a version that waits, as for a draft: whoever may
        // publish it may design against it.
        let (folder, state) = version_of(&server, &name, &version)?;
        if state == Version::Rejected {
            renderable(&version, state)?;
        }
        let request: DataRequest = parsed(&body.map_err(rejected)?)?;
        println!("data template={name} version={version} key={key}");
        source::data(&server.database, &folder, None, Some(request.params)).await
    };
    match gathered.await {
        Ok(data) => {
            let kind = [(header::CONTENT_TYPE, "application/json")];
            (kind, data).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PreviewRequest {
    version: String,
    data: Option<Box<RawValue>>,
    params: Option<Params>,
}

/// Renders a version that may not have been approved, for whoever decides.
async fn preview(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let drawn = async {
        let (key, _) = permitted(&server, &headers, Permissions::APPROVE, "can approve")?;
        let PreviewRequest {
            version,
            data,
            params,
        } = parsed(&body.map_err(rejected)?)?;
        let (folder, _) = version_of(&server, &name, &version)?;
        println!("preview template={name} version={version} key={key}");
        let data = data.map(|data| data.get().to_owned());
        let data = source::data(&server.database, &folder, data, params).await?;
        let drawn = server.pool.render(&Job { folder, data }).await?;
        Ok((version, drawn.pdf))
    };
    match drawn.await {
        Ok((version, pdf)) => {
            let headers = [
                (header::CONTENT_TYPE.as_str(), "application/pdf".to_owned()),
                ("x-template-version", version),
            ];
            (headers, pdf).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

pub(crate) fn internal(error: String) -> Failure {
    Failure::new(Kind::Internal, error)
}

/// A job's request, with what can be seen to be wrong refused.
pub(crate) fn checked_job(
    server: &Server,
    body: Result<Bytes, BytesRejection>,
) -> Result<(Wanted, Vec<Target>), Failure> {
    let found = job(server, body)?;
    let targets = server.delivery.targets(found.deliver.as_ref(), false)?;
    if found.data.is_some() && found.params.is_some() {
        let message = "Send data or params, not both.";
        return Err(Failure::new(Kind::BadRequest, message));
    }
    if found.data.is_none() {
        let report =
            Report::load(&found.folder).map_err(|e| Failure::new(Kind::TemplateError, e))?;
        match (report, &found.params) {
            (Some(report), params) => {
                let none = Params::new();
                report
                    .values(params.as_ref().unwrap_or(&none))
                    .map_err(|problems| {
                        Failure::new(Kind::BadData, "The parameters do not fit.").with(problems)
                    })?;
            }
            (None, Some(_)) => {
                let message = "This template takes data, not params.";
                return Err(Failure::new(Kind::BadRequest, message));
            }
            (None, None) => {}
        }
    }
    let params = found
        .params
        .as_ref()
        .map(serde_json::to_string)
        .transpose()
        .map_err(|e| internal(e.to_string()))?;
    let protect = match &found.protect {
        Some(protect) => {
            protect
                .check(false)
                .map_err(|e| Failure::new(Kind::BadRequest, e))?;
            Some(server.vault.keep(protect).map_err(internal)?)
        }
        None => None,
    };
    let wanted = Wanted {
        template: found.template,
        version: found.version,
        data: found.data,
        params,
        protect,
        sign: server.signer_if(found.sign)?.is_some(),
    };
    Ok((wanted, targets))
}

/// Accepts a job. What can be seen to be wrong is refused now rather than later.
pub(crate) fn accept_job(
    server: &Server,
    key: &str,
    body: Result<Bytes, BytesRejection>,
) -> Result<serde_json::Value, Failure> {
    let (wanted, targets) = checked_job(server, body)?;
    let mut store = store(server)?;
    if store.waiting_jobs().map_err(internal)? >= server.jobs.settings.max_queued {
        let message = "The queue is full. Try again later.";
        return Err(Failure::new(Kind::Busy, message));
    }
    let id = store.add_job(key, &wanted).map_err(internal)?;
    delivery::add(&store.db, &id, &targets).map_err(internal)?;
    let (template, version) = (&wanted.template, &wanted.version);
    println!("job id={id} template={template} version={version} key={key} status=queued");
    Ok(json!({ "id": id, "status": "queued", "template": template, "version": version }))
}

async fn submit(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    match reader(&server, &headers).and_then(|(key, _)| accept_job(&server, &key, body)) {
        Ok(value) => {
            server.jobs.wake();
            let kind = [(header::CONTENT_TYPE, "application/json")];
            (StatusCode::ACCEPTED, kind, value.to_string()).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

/// Whether the key sees the jobs of others.
pub(crate) fn sees_all(held: Permissions) -> bool {
    held.any(Permissions::WRITE.and(Permissions::ADMIN))
}

/// A job the key may see: its own, or any for a key that can publish.
fn visible(server: &Server, headers: &HeaderMap, id: &str) -> Result<JobState, Failure> {
    let (key, held) = reader(server, headers)?;
    let found = store(server)?.job(id).map_err(internal)?;
    found
        .filter(|job| job.key == key || sees_all(held))
        .ok_or_else(|| Failure::new(Kind::UnknownJob, "There is no such job."))
}

pub(crate) fn told<T: serde::Serialize>(value: &T) -> Result<serde_json::Value, Failure> {
    serde_json::to_value(value).map_err(|e| internal(e.to_string()))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Which {
    status: Option<String>,
}

async fn list_jobs(
    State(server): State<Arc<Server>>,
    Query(which): Query<Which>,
    headers: HeaderMap,
) -> Response {
    let result = reader(&server, &headers).and_then(|(key, held)| {
        let status = which.status.as_deref();
        if status.is_some_and(|s| !STATUSES.contains(&s)) {
            let message = format!("The statuses are {}.", STATUSES.join(", "));
            return Err(Failure::new(Kind::BadRequest, message));
        }
        let own = (!sees_all(held)).then_some(key.as_str());
        let jobs = store(&server)?.jobs(own, status).map_err(internal)?;
        Ok(json!({ "jobs": told(&jobs)? }))
    });
    answered(result)
}

async fn show_job(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    answered(visible(&server, &headers, &id).and_then(|job| {
        let mut value = told(&job)?;
        let sent = store(&server)?
            .deliveries(Some(&job.id))
            .map_err(internal)?;
        if !sent.is_empty() {
            value["deliveries"] = told(&sent)?;
        }
        Ok(value)
    }))
}

async fn job_pdf(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    let read = async {
        let job = visible(&server, &headers, &id)?;
        if job.status != "done" {
            let message = format!("The job is {}, so it has no PDF.", job.status);
            return Err(Failure::new(Kind::Conflict, message));
        }
        let pdf = server.jobs.outputs.get(&job.id).await.map_err(|e| {
            let mut failure = internal("The PDF cannot be read.".into());
            failure.detail = Some(e);
            failure
        })?;
        Ok((job.version, pdf))
    };
    match read.await {
        Ok((version, pdf)) => {
            let headers = [
                (header::CONTENT_TYPE.as_str(), "application/pdf".to_owned()),
                ("x-template-version", version),
            ];
            (headers, pdf).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

async fn metrics(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    let text = publisher(&server, &headers).and_then(|_| {
        let jobs = store(&server)?.job_counts().map_err(internal)?;
        let (workers, busy) = server.pool.load();
        Ok(server.metrics.text(&jobs, workers, busy))
    });
    match text {
        Ok(text) => {
            let kind = [(header::CONTENT_TYPE, "text/plain; version=0.0.4")];
            (kind, text).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

/// Cancels or retries a job, and tells how it now stands.
fn change(
    server: &Server,
    headers: &HeaderMap,
    id: &str,
    how: fn(&mut Store, &str) -> Result<bool, String>,
    done: &str,
) -> Result<serde_json::Value, Failure> {
    let job = visible(server, headers, id)?;
    let mut store = store(server)?;
    if !how(&mut store, id).map_err(internal)? {
        let message = format!("The job is {}, so it cannot be {done}.", job.status);
        return Err(Failure::new(Kind::Conflict, message));
    }
    println!("job id={id} {done}");
    let now = store.job(id).map_err(internal)?;
    told(&now)
}

async fn cancel_job(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    let done = change(&server, &headers, &id, Store::cancel_job, "cancelled");
    answered(done)
}

async fn retry_job(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    let done = change(&server, &headers, &id, Store::retry_job, "retried");
    server.jobs.wake();
    answered(done)
}
