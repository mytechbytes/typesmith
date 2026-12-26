//! What an admin key may do over HTTP, under `/api/v1/admin`: templates, keys,
//! the limits in the settings, and a restart.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path as Parts, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use typesmith_connect::Source;

use crate::config::{self, Config, EDITABLE};
use crate::http::{Server, answered, parsed, permitted, rejected, store};
use crate::keys::Permissions;
use crate::render::{Failure, Kind};
use crate::setup;
use crate::store::is_name;

/// Enough for any request here, whatever the other limits are set to.
const MAX_BODY: usize = 64 * 1024;

pub fn routes() -> Router<Arc<Server>> {
    let template = "/api/v1/admin/templates/{name}";
    Router::new()
        .route("/api/v1/admin/status", get(status))
        .route("/api/v1/admin/templates", get(templates))
        .route(template, get(history))
        .route("/api/v1/admin/pending", get(pending))
        .route(&format!("{template}/approve"), post(approve))
        .route(&format!("{template}/reject"), post(reject))
        .route(&format!("{template}/activate"), post(activate))
        .route(
            "/api/v1/admin/auto-approve",
            get(auto_approve).put(set_auto_approve),
        )
        .route(&format!("{template}/rollback"), post(rollback))
        .route(&format!("{template}/tags"), post(tag))
        .route("/api/v1/admin/keys", get(keys).post(create_key))
        .route("/api/v1/admin/keys/{id}", delete(revoke_key))
        .route(
            "/api/v1/admin/settings",
            get(settings).patch(change_settings),
        )
        .route("/api/v1/admin/restart", post(restart))
        .route("/api/v1/admin/delivery", get(delivery))
        .route("/api/v1/admin/delivery/test", post(test_delivery))
        .route(
            "/api/v1/admin/delivery/{section}",
            put(save_delivery).delete(remove_delivery),
        )
        .route("/api/v1/admin/connections", get(connections))
        .route(
            "/api/v1/admin/connections/{name}",
            put(save_connection).delete(delete_connection),
        )
        .route(
            "/api/v1/admin/connections/{name}/test",
            post(test_connection),
        )
        .layer(DefaultBodyLimit::max(MAX_BODY))
}

fn internal(error: String) -> Failure {
    Failure::new(Kind::Internal, error)
}

fn refused(error: String) -> Failure {
    Failure::new(Kind::BadRequest, error)
}

/// The id of the admin key a request carries.
fn admin(server: &Server, headers: &HeaderMap) -> Result<String, Failure> {
    permitted(server, headers, Permissions::ADMIN, "is an admin's").map(|(id, _)| id)
}

/// The id of a key that may decide what is in use.
fn approver(server: &Server, headers: &HeaderMap) -> Result<String, Failure> {
    permitted(server, headers, Permissions::APPROVE, "can approve").map(|(id, _)| id)
}

/// A key that may see the reports.
fn viewer(server: &Server, headers: &HeaderMap) -> Result<(), Failure> {
    let wanted = Permissions::READ.and(Permissions::APPROVE);
    permitted(server, headers, wanted, "can read").map(|_| ())
}

fn body_of<T: serde::de::DeserializeOwned>(
    body: Result<Bytes, BytesRejection>,
) -> Result<T, Failure> {
    let body = body.map_err(rejected)?;
    // Nothing sent is the same as nothing asked for.
    parsed(if body.is_empty() { b"{}" } else { &body })
}

fn told<T: serde::Serialize>(value: &T) -> Result<Value, Failure> {
    serde_json::to_value(value).map_err(|e| internal(e.to_string()))
}

/// The settings as they would be after a restart.
fn next(server: &Server) -> Result<Config, Failure> {
    Config::load(|name| server.option(name)).map_err(internal)
}

fn listed(server: &Server) -> Result<Value, Failure> {
    let list = server.database.list().map_err(internal)?;
    Ok(json!({ "connections": told(&list)? }))
}

async fn connections(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(admin(&server, &headers).and_then(|_| listed(&server)))
}

#[derive(Deserialize)]
struct SavedConnection {
    source: Source,
    /// The one kept is used if not given.
    secret: Option<String>,
}

/// Takes effect at once.
async fn save_connection(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    answered(admin(&server, &headers).and_then(|key| {
        let SavedConnection { source, secret } = body_of(body)?;
        server
            .database
            .save(&name, source, secret)
            .map_err(refused)?;
        println!("admin key={key} save connection={name}");
        listed(&server)
    }))
}

async fn delete_connection(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
) -> Response {
    answered(admin(&server, &headers).and_then(|key| {
        server.database.delete(&name).map_err(refused)?;
        println!("admin key={key} delete connection={name}");
        listed(&server)
    }))
}

#[derive(Deserialize)]
struct Trial {
    /// The saved connection if not given.
    source: Option<Source>,
    secret: Option<String>,
}

async fn test_connection(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let tried = async {
        let key = admin(&server, &headers)?;
        let Trial { source, secret } = body_of(body)?;
        println!("admin key={key} test connection={name}");
        server
            .database
            .try_out(&name, source, secret)
            .await
            .map_err(refused)?;
        Ok(json!({ "works": true }))
    };
    answered(tried.await)
}

async fn status(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(admin(&server, &headers).and_then(|_| {
        let jobs: Map<String, Value> = store(&server)?
            .job_counts()
            .map_err(internal)?
            .into_iter()
            .map(|(status, count)| (status.to_owned(), count.into()))
            .collect();
        let (workers, busy) = server.pool.load();
        Ok(json!({
            "version": env!("CARGO_PKG_VERSION"),
            "uptime_seconds": server.started.elapsed().as_secs(),
            "workers": workers,
            "workers_busy": busy,
            "jobs": jobs,
            "restart_needed": restart_needed(&server, &next(&server)?)?,
        }))
    }))
}

/// Whether a restart would give other limits, or other ways of sending.
fn restart_needed(server: &Server, next: &Config) -> Result<bool, Failure> {
    let stored = setup::read(&next.data_dir).map_err(internal)?;
    Ok(next.limits() != server.limits || stored != server.setup)
}

/// What is set up for sending and signing, as the running server has it, and
/// what an admin has set up in the page.
fn delivery_shown(server: &Server) -> Result<Value, Failure> {
    let mut about = server.delivery.about();
    about["signing"] = server.signer.as_ref().map_or(Value::Null, |signer| {
        let (name, until, unusable) = signer.about();
        json!({ "name": name, "until": until, "unusable": unusable })
    });
    let next = next(server)?;
    about["setup"] = setup::shown(&next).map_err(internal)?;
    about["problems"] = told(&server.setup_problems)?;
    about["restart_needed"] = restart_needed(server, &next)?.into();
    Ok(about)
}

async fn delivery(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(admin(&server, &headers).and_then(|_| delivery_shown(&server)))
}

/// Keeps one way of sending, or the signing certificate, for the next start.
async fn save_delivery(
    State(server): State<Arc<Server>>,
    Parts(section): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    answered(admin(&server, &headers).and_then(|key| {
        let given: Map<String, Value> = body_of(body)?;
        let _one_at_a_time = server
            .changing
            .lock()
            .map_err(|_| internal("The settings are not usable.".into()))?;
        let data_dir = next(&server)?.data_dir;
        setup::save(&data_dir, &server.vault, &section, given).map_err(refused)?;
        println!("admin key={key} set up {section}");
        delivery_shown(&server)
    }))
}

async fn remove_delivery(
    State(server): State<Arc<Server>>,
    Parts(section): Parts<String>,
    headers: HeaderMap,
) -> Response {
    answered(admin(&server, &headers).and_then(|key| {
        let _one_at_a_time = server
            .changing
            .lock()
            .map_err(|_| internal("The settings are not usable.".into()))?;
        let data_dir = next(&server)?.data_dir;
        setup::remove(&data_dir, &section).map_err(refused)?;
        println!("admin key={key} remove {section}");
        delivery_shown(&server)
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Test {
    email: Option<String>,
    webhook: Option<String>,
}

/// Sends one thing now, to where the settings allow, and says how it went.
async fn test_delivery(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let tried = async {
        let key = admin(&server, &headers)?;
        let sent = match body_of(body)? {
            Test {
                email: Some(to),
                webhook: None,
            } => {
                println!("admin key={key} test email");
                server.delivery.test_mail(&to).await
            }
            Test {
                email: None,
                webhook: Some(to),
            } => {
                println!("admin key={key} test webhook");
                server.delivery.test_hook(&to).await
            }
            _ => Err("Give either email or webhook.".into()),
        };
        sent.map_err(refused)?;
        Ok(json!({ "sent": true }))
    };
    answered(tried.await)
}

async fn templates(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(viewer(&server, &headers).and_then(|()| {
        let listed = store(&server)?.list().map_err(internal)?;
        Ok(json!({ "templates": told(&listed)? }))
    }))
}

fn versions(server: &Server, name: &str) -> Result<Value, Failure> {
    let missing = || Failure::new(Kind::UnknownTemplate, "There is no template of that name.");
    if !is_name(name) {
        return Err(missing());
    }
    let history = store(server)?.history(name).map_err(|_| missing())?;
    Ok(json!({ "name": name, "versions": told(&history)? }))
}

async fn history(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
) -> Response {
    answered(viewer(&server, &headers).and_then(|()| versions(&server, &name)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Version {
    version: String,
}

async fn pending(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(approver(&server, &headers).and_then(|_| {
        let waiting = store(&server)?.waiting().map_err(internal)?;
        Ok(json!({ "pending": told(&waiting)? }))
    }))
}

async fn approve(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    answered(approver(&server, &headers).and_then(|key| {
        let Version { version } = body_of(body)?;
        store(&server)?
            .approve(&name, &version, &key)
            .map_err(refused)?;
        println!("admin key={key} approve template={name} version={version}");
        versions(&server, &name)
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Refusal {
    version: String,
    reason: String,
}

async fn reject(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    answered(approver(&server, &headers).and_then(|key| {
        let Refusal { version, reason } = body_of(body)?;
        store(&server)?
            .reject(&name, &version, &reason, &key)
            .map_err(refused)?;
        println!("admin key={key} reject template={name} version={version}");
        versions(&server, &name)
    }))
}

fn approvals(server: &Server) -> Result<Value, Failure> {
    let (all, reports) = store(server)?.auto_approve().map_err(internal)?;
    Ok(json!({ "server": all, "reports": reports }))
}

async fn auto_approve(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(admin(&server, &headers).and_then(|_| approvals(&server)))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AutoApprove {
    /// The whole server's setting if not given.
    template: Option<String>,
    /// Null to do as the server does.
    enabled: Option<bool>,
}

/// Takes effect at once.
async fn set_auto_approve(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    answered(admin(&server, &headers).and_then(|key| {
        let AutoApprove { template, enabled } = body_of(body)?;
        store(&server)?
            .set_auto_approve(template.as_deref(), enabled)
            .map_err(refused)?;
        println!(
            "admin key={key} auto-approve template={} enabled={enabled:?}",
            template.as_deref().unwrap_or("*")
        );
        approvals(&server)
    }))
}

async fn activate(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    answered(approver(&server, &headers).and_then(|key| {
        let Version { version } = body_of(body)?;
        store(&server)?
            .activate(&name, &version, &key)
            .map_err(refused)?;
        println!("admin key={key} activate template={name} version={version}");
        versions(&server, &name)
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Back {
    /// The one before if not given.
    version: Option<String>,
}

async fn rollback(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    answered(approver(&server, &headers).and_then(|key| {
        let Back { version } = body_of(body)?;
        let now = store(&server)?
            .rollback(&name, version.as_deref(), &key)
            .map_err(refused)?;
        println!("admin key={key} rollback template={name} version={now}");
        versions(&server, &name)
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Tag {
    version: String,
    tag: String,
}

async fn tag(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    answered(approver(&server, &headers).and_then(|key| {
        let Tag { version, tag } = body_of(body)?;
        store(&server)?
            .tag(&name, &version, &tag)
            .map_err(refused)?;
        println!("admin key={key} tag template={name} version={version} tag={tag}");
        versions(&server, &name)
    }))
}

async fn keys(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(admin(&server, &headers).and_then(|_| {
        let keys: Vec<Value> = store(&server)?
            .keys()
            .map_err(internal)?
            .into_iter()
            .map(|k| {
                json!({
                    "id": k.id,
                    "permissions": k.permissions.names(),
                    "name": k.name,
                    "created_at": k.created_at,
                    "revoked_at": k.revoked_at,
                })
            })
            .collect();
        Ok(json!({ "keys": keys }))
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewKey {
    permissions: Vec<String>,
    #[serde(default)]
    name: String,
}

/// Makes a key without admin. An admin key is made only on the server's machine,
/// so that one that leaks cannot leave others behind.
async fn create_key(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let made = admin(&server, &headers).and_then(|by| {
        let NewKey { permissions, name } = body_of(body)?;
        let allowed = Permissions::named(permissions.iter().map(String::as_str))
            .filter(|p| !p.is_empty() && !p.any(Permissions::ADMIN))
            .ok_or_else(|| refused("The permissions are read, write and approve.".into()))?;
        let key = store(&server)?
            .create_key(allowed, &name)
            .map_err(internal)?;
        let id = key.split('_').nth(1).unwrap_or_default();
        let held = allowed.names();
        println!(
            "admin key={by} created key={id} permissions={}",
            held.join(",")
        );
        Ok(json!({ "id": id, "key": key, "permissions": held }))
    });
    match made {
        // The only time the key is said. Nothing may keep a copy of the answer.
        Ok(value) => {
            let headers = [
                (header::CONTENT_TYPE, "application/json"),
                (header::CACHE_CONTROL, "no-store"),
            ];
            (StatusCode::CREATED, headers, value.to_string()).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

async fn revoke_key(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    answered(admin(&server, &headers).and_then(|by| {
        // Revoking the key in use could leave no way back in from here.
        if id == by {
            let message = "A key cannot revoke itself. Use another, or the server's machine.";
            return Err(Failure::new(Kind::Conflict, message));
        }
        store(&server)?.revoke_key(&id).map_err(refused)?;
        println!("admin key={by} revoked key={id}");
        Ok(json!({ "revoked": id }))
    }))
}

/// The limits in force, where each comes from, and what a restart would give.
fn shown(server: &Server) -> Result<Value, Failure> {
    let next = next(server)?;
    let after = next.limits();
    let limits: Map<String, Value> = EDITABLE
        .iter()
        .map(|(name, least, most)| {
            let entry = json!({
                "value": server.limits.get(name),
                "after_restart": after.get(name),
                "source": next.source(name, |o| server.option(o)),
                "least": least,
                "most": most,
            });
            ((*name).to_owned(), entry)
        })
        .collect();
    Ok(json!({
        "limits": limits,
        "restart_needed": restart_needed(server, &next)?,
        "listen": next.listen.to_string(),
        "data_dir": next.data_dir.display().to_string(),
        "connections": next.connections.keys().collect::<Vec<_>>(),
        "storage": if next.s3.is_some() { "s3" } else { "folder" },
    }))
}

async fn settings(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(admin(&server, &headers).and_then(|_| shown(&server)))
}

/// Takes `{"workers": 8, "job_hours": null}`; null goes back to the file's.
async fn change_settings(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    answered(admin(&server, &headers).and_then(|key| {
        let changes: Map<String, Value> = body_of(body)?;
        let _one_at_a_time = server
            .changing
            .lock()
            .map_err(|_| internal("The settings are not usable.".into()))?;
        let mut wanted = Vec::new();
        for (name, value) in &changes {
            let value =
                match value {
                    Value::Null => None,
                    value => Some(value.as_u64().ok_or_else(|| {
                        refused(format!("{name} must be a whole number or null."))
                    })?),
                };
            if !EDITABLE.iter().any(|(known, _, _)| known == name) {
                return Err(refused(format!("{name} cannot be changed here.")));
            }
            if server.option(&config::option_of(name)).is_some() {
                let message = format!("{name} is set by an option the server was started with.");
                return Err(Failure::new(Kind::Conflict, message));
            }
            wanted.push((name.clone(), value));
        }
        let data_dir = next(&server)?.data_dir;
        config::set_overrides(&data_dir, &wanted).map_err(refused)?;
        println!(
            "admin key={key} settings {}",
            Value::Object(changes.clone())
        );
        shown(&server)
    }))
}

async fn restart(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    let checked = admin(&server, &headers).and_then(|key| {
        // Settings the server could not start with are found while it runs.
        let config = next(&server)?;
        crate::database(&config)
            .map_err(|e| Failure::new(Kind::Conflict, format!("Not restarted: {e}")))?;
        Ok(key)
    });
    match checked {
        Ok(key) => {
            println!("admin key={key} restart");
            server.restarting.store(true, Ordering::SeqCst);
            server.restart.notify_one();
            let kind = [(header::CONTENT_TYPE, "application/json")];
            let body = json!({ "restarting": true }).to_string();
            (StatusCode::ACCEPTED, kind, body).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}
