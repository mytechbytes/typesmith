//! Signing in with a password, and managing users over HTTP. Admin users are
//! made and changed only on the server's machine, as admin keys are, so that an
//! admin's sign-in that leaks cannot leave others behind.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path as Parts, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, patch, post};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::Semaphore;

use crate::http::{Server, answered, bearer, key_of, parsed, permitted, rejected, store};
use crate::keys::Permissions;
use crate::render::{Failure, Kind};
use crate::users::{Role, TOKEN, hash_password, is_username, password_matches};

const TRIES: u32 = 5;
const WAIT: Duration = Duration::from_secs(60);

/// Wrong passwords of late, and a limit on how many are checked at once.
pub struct Accounts {
    wrong: Mutex<HashMap<String, (u32, Instant)>>,
    hashing: Semaphore,
}

impl Default for Accounts {
    fn default() -> Self {
        Self {
            wrong: Mutex::default(),
            // Each check takes some 20 MB.
            hashing: Semaphore::new(4),
        }
    }
}

impl Accounts {
    /// Counts a try before it is checked, so that many at once count as many.
    fn try_for(&self, name: &str) -> Result<(), Failure> {
        let mut wrong = self.wrong.lock().map_err(|_| unusable())?;
        if wrong.len() > 10_000 {
            wrong.retain(|_, (_, last)| last.elapsed() < WAIT);
        }
        let (tries, last) = wrong.entry(name.to_owned()).or_insert((0, Instant::now()));
        if *tries >= TRIES {
            if last.elapsed() < WAIT {
                return Err(Failure::new(
                    Kind::TooManyTries,
                    "Too many wrong passwords. Wait a minute.",
                ));
            }
            *tries = 0;
        }
        *tries += 1;
        *last = Instant::now();
        Ok(())
    }

    fn was_right(&self, name: &str) {
        if let Ok(mut wrong) = self.wrong.lock() {
            wrong.remove(name);
        }
    }
}

fn unusable() -> Failure {
    Failure::new(Kind::Internal, "Sign-in is not usable.")
}

fn internal(error: String) -> Failure {
    Failure::new(Kind::Internal, error)
}

fn refused(error: String) -> Failure {
    Failure::new(Kind::BadRequest, error)
}

/// Does slow work on a password away from the threads that answer requests.
async fn slow<T: Send + 'static>(
    server: &Server,
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Failure> {
    let _one = server
        .accounts
        .hashing
        .acquire()
        .await
        .map_err(|_| unusable())?;
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|_| unusable())
}

/// The hash of `name`'s password, if `password` is it.
async fn check(server: &Server, name: &str, password: String) -> Result<Option<String>, Failure> {
    // Checked against something even for a name that is not a user's, so that
    // the time taken does not tell which names are.
    static NOBODY: LazyLock<String> =
        LazyLock::new(|| hash_password("nobody's password").unwrap_or_default());
    if !is_username(name) {
        return Ok(None);
    }
    server.accounts.try_for(name)?;
    let kept = store(server)?.password_of(name).map_err(internal)?;
    let right = slow(server, move || {
        let against = kept.as_deref().unwrap_or(&NOBODY);
        password_matches(&password, against).then_some(kept)
    })
    .await?
    .flatten();
    if right.is_some() {
        server.accounts.was_right(name);
    }
    Ok(right)
}

pub fn routes() -> Router<Arc<Server>> {
    let session = "/api/v1/session";
    Router::new()
        .route(session, get(who).post(sign_in).delete(sign_out))
        .route(&format!("{session}/password"), post(own_password))
        .route("/api/v1/admin/users", get(users).post(create))
        .route("/api/v1/admin/users/{name}", patch(change))
        .layer(DefaultBodyLimit::max(10_000))
}

fn body_of<T: serde::de::DeserializeOwned>(
    body: Result<Bytes, BytesRejection>,
) -> Result<T, Failure> {
    parsed(&body.map_err(rejected)?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignIn {
    user: String,
    password: String,
}

async fn sign_in(
    State(server): State<Arc<Server>>,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let signed_in = async {
        let SignIn { user, password } = body_of(body)?;
        let wrong = || Failure::new(Kind::Unauthorized, "The username or password is wrong.");
        let checked = check(&server, &user, password).await?.ok_or_else(wrong)?;
        let mut store = store(&server)?;
        let (token, ends) = store
            .start_session(&user, &checked)
            .map_err(internal)?
            .ok_or_else(wrong)?;
        let role = store.user(&user).map_err(internal)?.ok_or_else(wrong)?.role;
        println!("sign-in user={user}");
        Ok(json!({
            "token": token,
            "expires_at": ends,
            "user": user,
            "role": role,
            "permissions": role.permissions().names(),
        }))
    };
    answered(signed_in.await)
}

/// Who the request is from, and what they may do. For a key as for a user.
async fn who(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(key_of(&server, &headers).map(|(id, held)| {
        json!({
            "id": id,
            "user": id.strip_prefix("user:"),
            "permissions": held.names(),
            // So that the page offers only what would be accepted.
            "features": {
                "email": server.delivery.has_email(),
                "webhooks": server.delivery.has_webhooks(),
                "signing": server.signer.as_ref().is_some_and(|s| s.unusable().is_none()),
            },
        })
    }))
}

/// The token of the session a request carries, and whose it is.
fn session(server: &Server, headers: &HeaderMap) -> Result<(String, String), Failure> {
    let (id, _) = key_of(server, headers)?;
    let token = bearer(headers).filter(|token| token.starts_with(TOKEN));
    match (token, id.strip_prefix("user:")) {
        (Some(token), Some(name)) => Ok((token.to_owned(), name.to_owned())),
        _ => Err(refused("Only a signed-in user can do this.".into())),
    }
}

async fn sign_out(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(session(&server, &headers).and_then(|(token, _)| {
        store(&server)?.end_session(&token).map_err(internal)?;
        Ok(json!({}))
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct OwnPassword {
    old: String,
    new: String,
}

/// Changes the password of whoever is signed in. Their other sessions end.
async fn own_password(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let changed = async {
        let (token, name) = session(&server, &headers)?;
        let OwnPassword { old, new } = body_of(body)?;
        check(&server, &name, old)
            .await?
            .ok_or_else(|| refused("The old password is wrong.".into()))?;
        let hashed = slow(&server, move || hash_password(&new))
            .await?
            .map_err(refused)?;
        store(&server)?
            .set_password(&name, &hashed, Some(&token))
            .map_err(internal)?;
        println!("password user={name} by=user:{name}");
        Ok(json!({}))
    };
    answered(changed.await)
}

fn admin(server: &Server, headers: &HeaderMap) -> Result<String, Failure> {
    permitted(server, headers, Permissions::ADMIN, "is an admin's").map(|(id, _)| id)
}

fn listed(server: &Server) -> Result<Value, Failure> {
    let users = store(server)?.users().map_err(internal)?;
    Ok(json!({ "users": users }))
}

async fn users(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    answered(admin(&server, &headers).and_then(|_| listed(&server)))
}

fn not_an_admin(role: Role) -> Result<(), Failure> {
    match role {
        Role::Admin => Err(Failure::new(
            Kind::Forbidden,
            "Admin users are made and changed on the server's machine.",
        )),
        _ => Ok(()),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NewUser {
    name: String,
    password: String,
    role: Role,
}

async fn create(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let made = async {
        let by = admin(&server, &headers)?;
        let NewUser {
            name,
            password,
            role,
        } = body_of(body)?;
        not_an_admin(role)?;
        let hashed = slow(&server, move || hash_password(&password))
            .await?
            .map_err(refused)?;
        store(&server)?
            .create_user(&name, &hashed, role)
            .map_err(refused)?;
        println!("admin key={by} created user={name} role={}", role.name());
        listed(&server)
    };
    match made.await {
        Ok(listed) => (StatusCode::CREATED, answered(Ok(listed))).into_response(),
        Err(failure) => answered(Err(failure)),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    role: Option<Role>,
    password: Option<String>,
    disabled: Option<bool>,
}

async fn change(
    State(server): State<Arc<Server>>,
    Parts(name): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let changed = async {
        let by = admin(&server, &headers)?;
        let Change {
            role,
            password,
            disabled,
        } = body_of(body)?;
        let unknown = || refused(format!("There is no user {name}."));
        let now = store(&server)?
            .user(&name)
            .map_err(internal)?
            .ok_or_else(unknown)?;
        not_an_admin(now.role)?;
        if let Some(role) = role {
            not_an_admin(role)?;
        }
        let hashed = match password {
            Some(password) => Some(
                slow(&server, move || hash_password(&password))
                    .await?
                    .map_err(refused)?,
            ),
            None => None,
        };
        let mut store = store(&server)?;
        // Looked at again: the server's machine may have made them an admin.
        not_an_admin(
            store
                .user(&name)
                .map_err(internal)?
                .ok_or_else(unknown)?
                .role,
        )?;
        if let Some(role) = role {
            store.set_role(&name, role).map_err(internal)?;
            println!("admin key={by} user={name} role={}", role.name());
        }
        if let Some(hashed) = hashed {
            store.set_password(&name, &hashed, None).map_err(internal)?;
            println!("password user={name} by={by}");
        }
        if let Some(disabled) = disabled {
            store.set_disabled(&name, disabled).map_err(internal)?;
            println!("admin key={by} user={name} disabled={disabled}");
        }
        drop(store);
        listed(&server)
    };
    answered(changed.await)
}
