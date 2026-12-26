//! Finished files sent by email, and webhooks told how a job or batch ended.
//!
//! What is to be sent is written down with the job or batch, and sent once it
//! has ended, so that stopping the server loses none. One that is stopped part
//! way is sent again.
//!
//! Documents leave the server only for the mail domains and webhook hosts that
//! `config.toml` lists.

use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use std::time::Duration;

use aws_lc_rs::hmac;
use axum::Router;
use axum::extract::{Path as Parts, State};
use axum::http::{HeaderMap, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use lettre::message::header::ContentType;
use lettre::message::{Attachment, Mailbox, MultiPart, SinglePart};
use lettre::transport::smtp::authentication::Credentials;
use lettre::{Address, AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use reqwest::Url;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::batch;
use crate::http::{Server, answered, internal, permitted, store, told};
use crate::jobs::now;
use crate::keys::Permissions;
use crate::render::{Failure, Kind};
use crate::store::{Store, database};

/// The most addresses and webhooks one request, or one record, may name.
const MOST_TARGETS: usize = 50;

/// `[email]`: the server that mail is sent through.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Email {
    host: String,
    port: Option<u16>,
    #[serde(default)]
    security: Security,
    username: Option<String>,
    /// The environment variable that holds the password.
    password_env: Option<String>,
    /// Or the file that does.
    password_file: Option<PathBuf>,
    /// Or the password itself, when an admin gave it in the page.
    #[serde(skip)]
    pub password: Option<String>,
    from: String,
    /// The domains mail may be sent to; `"*"` for any.
    #[serde(default)]
    domains: Vec<String>,
    /// A larger file is sent as a link.
    #[serde(default = "attach_bytes")]
    attach_bytes: usize,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Security {
    #[default]
    Starttls,
    Tls,
    /// Nothing is hidden on the way. For a mail server on the same machine.
    None,
}

fn attach_bytes() -> usize {
    10_000_000
}

/// `[webhooks]`: who may be told, and what proves it was this server.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Webhooks {
    /// The hosts that may be told; `"*"` for any over `https`.
    #[serde(default)]
    hosts: Vec<String>,
    secret_env: Option<String>,
    secret_file: Option<PathBuf>,
    #[serde(skip)]
    pub secret: Option<String>,
}

/// What a request says about delivery.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Deliver {
    #[serde(default)]
    email: Vec<String>,
    subject: Option<String>,
    #[serde(default)]
    webhooks: Vec<String>,
    /// Each record's own PDF goes to the address in the column `[batch]` names.
    #[serde(default)]
    pub each: bool,
}

/// Something to be sent once its job or batch has ended.
#[derive(Debug, Clone)]
pub struct Target {
    kind: &'static str,
    to: String,
    subject: Option<String>,
    /// Why it will not be sent.
    refused: Option<String>,
}

struct Mail {
    /// The server it goes through, to be shown.
    through: String,
    transport: AsyncSmtpTransport<Tokio1Executor>,
    from: Mailbox,
    domains: Vec<String>,
    attach_bytes: usize,
}

struct Hooks {
    client: reqwest::Client,
    hosts: Vec<String>,
    secret: hmac::Key,
}

/// What can be delivered, as the settings have it.
pub struct Delivery {
    /// Where this server is reached from outside, for download links.
    public_url: Option<String>,
    mail: Option<Mail>,
    hooks: Option<Hooks>,
}

fn secret(
    section: &str,
    name: &str,
    env: Option<&str>,
    file: Option<&PathBuf>,
) -> Result<Option<String>, String> {
    let value = match (env, file) {
        (Some(_), Some(_)) => {
            return Err(format!(
                "[{section}]: give {name}_env or {name}_file, not both."
            ));
        }
        (Some(variable), None) => {
            std::env::var(variable).map_err(|_| format!("[{section}]: {variable} is not set."))?
        }
        (None, Some(file)) => std::fs::read_to_string(file)
            .map_err(|e| format!("[{section}]: cannot read {}: {e}", file.display()))?,
        (None, None) => return Ok(None),
    };
    Ok(Some(value.trim_end_matches(['\r', '\n']).to_owned()))
}

fn mail(settings: &Email) -> Result<Mail, String> {
    let wrong = |e: String| format!("[email]: {e}");
    type Smtp = AsyncSmtpTransport<Tokio1Executor>;
    let mut builder = match settings.security {
        Security::Starttls => Smtp::starttls_relay(&settings.host),
        Security::Tls => Smtp::relay(&settings.host),
        Security::None => Ok(Smtp::builder_dangerous(&settings.host)),
    }
    .map_err(|e| wrong(e.to_string()))?
    .timeout(Some(Duration::from_secs(60)));
    if let Some(port) = settings.port {
        builder = builder.port(port);
    }
    let password = match &settings.password {
        Some(password) => Some(password.clone()),
        None => secret(
            "email",
            "password",
            settings.password_env.as_deref(),
            settings.password_file.as_ref(),
        )?,
    };
    match (&settings.username, password) {
        (Some(username), Some(password)) => {
            let local = ["localhost", "127.0.0.1", "::1"].contains(&settings.host.as_str());
            if settings.security == Security::None && !local {
                return Err(wrong(
                    "a password would be sent in the open; use starttls or tls.".into(),
                ));
            }
            builder = builder.credentials(Credentials::new(username.clone(), password));
        }
        (None, None) => {}
        _ => return Err(wrong("give a username and a password, or neither.".into())),
    }
    let from = settings
        .from
        .parse()
        .map_err(|e| wrong(format!("from: {e}")))?;
    let port = settings
        .port
        .map(|port| format!(":{port}"))
        .unwrap_or_default();
    let security = match settings.security {
        Security::Starttls => "STARTTLS",
        Security::Tls => "TLS",
        Security::None => "not encrypted",
    };
    Ok(Mail {
        through: format!("{}{port}, {security}", settings.host),
        transport: builder.build(),
        from,
        domains: settings.domains.clone(),
        attach_bytes: settings.attach_bytes,
    })
}

fn hooks(settings: &Webhooks) -> Result<Hooks, String> {
    let secret = match &settings.secret {
        Some(secret) => Some(secret.clone()),
        None => secret(
            "webhooks",
            "secret",
            settings.secret_env.as_deref(),
            settings.secret_file.as_ref(),
        )?,
    };
    let Some(secret) = secret.filter(|s| s.len() >= 16) else {
        return Err("[webhooks]: give a secret of 16 characters or more.".into());
    };
    // A redirect could lead to a host that is not listed.
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("[webhooks]: {e}"))?;
    Ok(Hooks {
        client,
        hosts: settings.hosts.clone(),
        secret: hmac::Key::new(hmac::HMAC_SHA256, secret.as_bytes()),
    })
}

impl Delivery {
    pub fn has_email(&self) -> bool {
        self.mail.is_some()
    }

    pub fn has_webhooks(&self) -> bool {
        self.hooks.is_some()
    }

    /// What is set up, for an admin to look at. No secrets.
    pub fn about(&self) -> Value {
        json!({
            "public_url": self.public_url,
            "email": self.mail.as_ref().map(|mail| json!({
                "through": mail.through,
                "from": mail.from.to_string(),
                "domains": mail.domains,
            })),
            "webhooks": self.hooks.as_ref().map(|hooks| json!({ "hosts": hooks.hosts })),
        })
    }

    /// Sends a message that says it is a test, to see that mail gets out.
    pub async fn test_mail(&self, to: &str) -> Result<(), String> {
        let to = self.address(to)?;
        let Some(mail) = &self.mail else {
            return Err("Email is not set up.".into());
        };
        let message = Message::builder()
            .from(mail.from.clone())
            .to(to.parse().map_err(|_| "The address is not understood.")?)
            .subject("A test from TypeSmith")
            .singlepart(SinglePart::plain(
                "Email from this server works.\n".to_owned(),
            ))
            .map_err(|e| e.to_string())?;
        mail.transport
            .send(message)
            .await
            .map(drop)
            .map_err(|e| format!("The mail server: {e}"))
    }

    /// Posts an event named `test`, signed as any other.
    pub async fn test_hook(&self, to: &str) -> Result<(), String> {
        let url = self.url(to)?;
        let Some(hooks) = &self.hooks else {
            return Err("Webhooks are not set up.".into());
        };
        posted(hooks, url, "test", &json!({ "event": "test" }).to_string()).await
    }

    pub fn new(
        public_url: Option<&str>,
        email: Option<&Email>,
        webhooks: Option<&Webhooks>,
    ) -> Result<Self, String> {
        let public_url = public_url.map(|url| url.trim_end_matches('/').to_owned());
        if let Some(url) = &public_url
            && !(url.starts_with("https://") || url.starts_with("http://"))
        {
            return Err("public_url must start with https:// or http://.".into());
        }
        Ok(Self {
            public_url,
            mail: email.map(mail).transpose()?,
            hooks: webhooks.map(hooks).transpose()?,
        })
    }

    fn address(&self, text: &str) -> Result<String, String> {
        let Some(mail) = &self.mail else {
            return Err("Email is not set up on this server.".into());
        };
        let address: Address = text
            .trim()
            .parse()
            .map_err(|_| format!("{text} is not an email address."))?;
        let domain = address.domain();
        let listed = |d: &String| d == "*" || d.eq_ignore_ascii_case(domain);
        if !mail.domains.iter().any(listed) {
            return Err(format!("Mail to {domain} is not an allowed domain."));
        }
        Ok(address.to_string())
    }

    fn url(&self, text: &str) -> Result<String, String> {
        let Some(hooks) = &self.hooks else {
            return Err("Webhooks are not set up on this server.".into());
        };
        let url = Url::parse(text).map_err(|_| format!("{text} is not a URL."))?;
        let host = url.host_str().unwrap_or_default();
        let named = hooks.hosts.iter().any(|h| h.eq_ignore_ascii_case(host));
        if !named && !hooks.hosts.iter().any(|h| h == "*") {
            return Err(format!("The host {host} is not an allowed host."));
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("A webhook URL cannot hold a username or password.".into());
        }
        match url.scheme() {
            "https" => {}
            "http" if named => {}
            _ => return Err("A webhook URL must use https.".into()),
        }
        Ok(url.into())
    }

    /// What a request asks to be sent, refused if it may not be.
    pub fn targets(&self, wanted: Option<&Deliver>, batch: bool) -> Result<Vec<Target>, Failure> {
        let Some(wanted) = wanted else {
            return Ok(Vec::new());
        };
        let refused = |message: String| Failure::new(Kind::BadRequest, message);
        if wanted.each && !batch {
            return Err(refused("each is for batches.".into()));
        }
        if wanted.each && self.mail.is_none() {
            return Err(refused("Email is not set up on this server.".into()));
        }
        if wanted.email.len() + wanted.webhooks.len() > MOST_TARGETS {
            return Err(refused(format!("Send to {MOST_TARGETS} places at most.")));
        }
        let subject = wanted.subject.as_deref().map(str::trim);
        if subject.is_some_and(|s| s.chars().count() > 200 || s.contains(['\r', '\n'])) {
            return Err(refused(
                "A subject is one line of up to 200 characters.".into(),
            ));
        }
        let subject = subject.filter(|s| !s.is_empty()).map(str::to_owned);
        let mut targets = Vec::new();
        for address in &wanted.email {
            targets.push(Target {
                kind: "email",
                to: self.address(address).map_err(refused)?,
                subject: subject.clone(),
                refused: None,
            });
        }
        for url in &wanted.webhooks {
            targets.push(Target {
                kind: "webhook",
                to: self.url(url).map_err(refused)?,
                subject: None,
                refused: None,
            });
        }
        Ok(targets)
    }

    /// The mails of one record. An address that may not be used is kept, to
    /// show why nothing was sent to it, rather than refusing the whole batch.
    pub fn record_targets(&self, addresses: &[String], wanted: Option<&Deliver>) -> Vec<Target> {
        let subject = wanted.and_then(|w| w.subject.clone());
        addresses
            .iter()
            .take(MOST_TARGETS)
            .map(|address| {
                let (to, refused) = match self.address(address) {
                    Ok(to) => (to, None),
                    Err(why) => (address.clone(), Some(why)),
                };
                Target {
                    kind: "email",
                    to,
                    subject: subject.clone(),
                    refused,
                }
            })
            .collect()
    }
}

/// How what was to be sent for the job or batch `id` went, as SQL: failed,
/// waiting, sent, or null where there is nothing to say.
pub fn summary(id: &str) -> String {
    // A batch's records are its id, a dash and a number.
    let mine = format!("(d.source = {id} or (d.source > {id} || '-' and d.source < {id} || '.'))");
    format!(
        "case
         when exists (select 1 from deliveries d where {mine} and d.status = 'failed')
             then 'failed'
         when exists (select 1 from deliveries d where {mine} and d.status = 'waiting'
             and not (d.kind = 'email' and coalesce(
                 (select status from jobs where id = d.source),
                 (select status from batches where id = d.source)
             ) in ('failed', 'cancelled')))
             then 'waiting'
         when exists (select 1 from deliveries d where {mine} and d.status = 'sent')
             then 'sent'
         end"
    )
}

/// Writes down what is to be sent for a job or batch.
pub fn add(db: &Connection, source: &str, targets: &[Target]) -> Result<(), String> {
    for target in targets {
        let mut random = [0; 32];
        getrandom::fill(&mut random).map_err(|e| format!("No random numbers: {e}"))?;
        let token: String = random.iter().map(|b| format!("{b:02x}")).collect();
        let status = match target.refused {
            Some(_) => "failed",
            None => "waiting",
        };
        db.execute(
            "insert into deliveries (source, kind, target, subject, token, status, message)
             values (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                source,
                target.kind,
                target.to,
                target.subject,
                token,
                status,
                target.refused
            ],
        )
        .map_err(database)?;
    }
    Ok(())
}

/// Removes what was to be sent for jobs and batches that are gone.
pub const FORGET: &str = "delete from deliveries
    where source not in (select id from jobs) and source not in (select id from batches)";

/// A delivery as it is told to whoever asks.
#[derive(Debug, Serialize)]
pub struct Sending {
    pub id: i64,
    pub source: String,
    pub kind: String,
    pub to: String,
    /// waiting, sent, failed, or held: an email with no file to send.
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

const TOLD: &str = "select d.id, d.source, d.kind, d.target,
    case when d.status = 'waiting' and d.kind = 'email'
        and coalesce(j.status, b.status) in ('failed', 'cancelled')
        then 'held' else d.status end,
    d.message
    from deliveries d
    left join jobs j on j.id = d.source left join batches b on b.id = d.source";

/// Something whose job or batch has ended and that is to be sent now.
struct Due {
    id: i64,
    source: String,
    kind: String,
    to: String,
    subject: Option<String>,
    token: String,
    attempts: u32,
    status: String,
    template: String,
    version: String,
    /// A batch's output; none for a job.
    output: Option<String>,
    /// The record's name, for one of a batch's records.
    name: Option<String>,
    failure: Option<String>,
}

impl Store {
    pub fn deliveries(&self, source: Option<&str>) -> Result<Vec<Sending>, String> {
        let mut query = self
            .db
            .prepare(&format!(
                "{TOLD} where ?1 is null or d.source = ?1 order by d.id desc limit 100"
            ))
            .map_err(database)?;
        let rows = query
            .query_map([source], |row| {
                Ok(Sending {
                    id: row.get(0)?,
                    source: row.get(1)?,
                    kind: row.get(2)?,
                    to: row.get(3)?,
                    status: row.get(4)?,
                    message: row.get(5)?,
                })
            })
            .map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    /// How the mails of a batch's records stand.
    pub fn record_mail(&self, batch: &str) -> Result<Vec<(String, u32)>, String> {
        let mut query = self
            .db
            .prepare(
                "select case when d.status = 'waiting' and j.status in ('failed', 'cancelled')
                     then 'held' else d.status end as state, count(*)
                 from deliveries d join jobs j on j.id = d.source
                 where j.batch = ?1 group by state",
            )
            .map_err(database)?;
        let rows = query
            .query_map([batch], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    pub fn retry_delivery(&mut self, id: i64) -> Result<bool, String> {
        self.db
            .execute(
                "update deliveries set status = 'waiting', attempts = 0, run_after = 0,
                     message = null
                 where id = ?1 and status = 'failed'",
                [id],
            )
            .map(|changed| changed == 1)
            .map_err(database)
    }

    fn due(&self, at: i64) -> Result<Option<Due>, String> {
        self.db
            .query_row(
                "select d.id, d.source, d.kind, d.target, d.subject, d.token, d.attempts,
                     coalesce(j.status, b.status), coalesce(j.template, b.template),
                     coalesce(j.version, b.version), b.output, j.name,
                     coalesce(j.failure, b.failure)
                 from deliveries d
                 left join jobs j on j.id = d.source left join batches b on b.id = d.source
                 where d.status = 'waiting' and d.run_after <= ?1
                     and (coalesce(j.status, b.status) = 'done' or (d.kind = 'webhook'
                         and coalesce(j.status, b.status) in ('failed', 'cancelled')))
                 order by d.run_after, d.id limit 1",
                [at],
                |row| {
                    Ok(Due {
                        id: row.get(0)?,
                        source: row.get(1)?,
                        kind: row.get(2)?,
                        to: row.get(3)?,
                        subject: row.get(4)?,
                        token: row.get(5)?,
                        attempts: row.get(6)?,
                        status: row.get(7)?,
                        template: row.get(8)?,
                        version: row.get(9)?,
                        output: row.get(10)?,
                        name: row.get(11)?,
                        failure: row.get(12)?,
                    })
                },
            )
            .optional()
            .map_err(database)
    }

    fn delivered(
        &mut self,
        id: i64,
        status: &str,
        attempts: u32,
        wait: u64,
        message: Option<&str>,
    ) -> Result<(), String> {
        self.db
            .execute(
                "update deliveries set status = ?2, attempts = ?3, run_after = ?4, message = ?5
                 where id = ?1 and status = 'waiting'",
                params![id, status, attempts, now() + wait as i64, message],
            )
            .map(drop)
            .map_err(database)
    }
}

/// Why something was not sent, and whether trying again could help.
struct Unsent {
    message: String,
    passing: bool,
}

fn unsent(message: impl Into<String>, passing: bool) -> Unsent {
    Unsent {
        message: message.into(),
        passing,
    }
}

/// The finished file of a job or batch, with the name and type it goes by.
async fn file(server: &Server, due: &Due) -> Result<(Vec<u8>, String, &'static str), String> {
    let (kept, extension) = match due.output.as_deref() {
        Some("zip") => (batch::kept(&due.source, "zip"), "zip"),
        Some(output) => (batch::kept(&due.source, output), "pdf"),
        None => (due.source.clone(), "pdf"),
    };
    let bytes = server.jobs.outputs.get(&kept).await?;
    let base = due.name.as_deref().unwrap_or(&due.template);
    let safe: String = base
        .chars()
        .map(|c| match c.is_alphanumeric() || "-_. ".contains(c) {
            true => c,
            false => '-',
        })
        .take(80)
        .collect();
    let kind = match extension {
        "zip" => "application/zip",
        _ => "application/pdf",
    };
    Ok((bytes, format!("{safe}.{extension}"), kind))
}

fn link(delivery: &Delivery, due: &Due) -> Option<String> {
    let base = delivery.public_url.as_ref()?;
    Some(format!("{base}/api/v1/download/{}", due.token))
}

async fn send_mail(server: &Server, due: &Due) -> Result<(), Unsent> {
    let delivery = &server.delivery;
    // Asked again: the settings may have changed since it was accepted.
    let to = delivery.address(&due.to).map_err(|e| unsent(e, false))?;
    let Some(mail) = &delivery.mail else {
        return Err(unsent("Email is not set up.", false));
    };
    let (bytes, name, kind) = file(server, due)
        .await
        .map_err(|e| unsent(format!("The file cannot be read: {e}"), true))?;
    let subject = match &due.subject {
        Some(subject) => subject.clone(),
        None => format!("{} is ready", due.name.as_deref().unwrap_or(&due.template)),
    };
    let message = Message::builder()
        .from(mail.from.clone())
        .to(to
            .parse()
            .map_err(|_| unsent("The address is not understood.", false))?)
        .subject(subject);
    let message = if bytes.len() <= mail.attach_bytes {
        let kind = ContentType::parse(kind).map_err(|e| unsent(e.to_string(), false))?;
        message.multipart(
            MultiPart::mixed()
                .singlepart(SinglePart::plain(format!("{name} is attached.\n")))
                .singlepart(Attachment::new(name).body(bytes, kind)),
        )
    } else {
        let Some(link) = link(delivery, due) else {
            let why = "The file is too large to attach, and public_url is not set for a link.";
            return Err(unsent(why, false));
        };
        let hours = server.jobs.settings.keep_hours;
        message.singlepart(SinglePart::plain(format!(
            "{name} is too large to attach. Download it here:\n\n{link}\n\n\
             The link works for about {hours} hours.\n"
        )))
    };
    let message = message.map_err(|e| unsent(e.to_string(), false))?;
    mail.transport
        .send(message)
        .await
        .map(drop)
        .map_err(|e| unsent(format!("The mail server: {e}"), !e.is_permanent()))
}

fn signature(key: &hmac::Key, time: &str, body: &str) -> String {
    let tag = hmac::sign(key, format!("{time}.{body}").as_bytes());
    let hex: String = tag.as_ref().iter().map(|b| format!("{b:02x}")).collect();
    format!("sha256={hex}")
}

async fn send_hook(server: &Server, due: &Due) -> Result<(), Unsent> {
    let delivery = &server.delivery;
    let url = delivery.url(&due.to).map_err(|e| unsent(e, false))?;
    let Some(hooks) = &delivery.hooks else {
        return Err(unsent("Webhooks are not set up.", false));
    };
    let what = if due.output.is_some() { "batch" } else { "job" };
    let mut body = json!({
        "event": format!("{what}.{}", due.status),
        "id": due.source,
        "template": due.template,
        "version": due.version,
        "status": due.status,
    });
    if due.output.is_some() {
        let found = server
            .store
            .lock()
            .map_err(|_| unsent("the store is not usable", true))?
            .batch(&due.source)
            .map_err(|e| unsent(e, true))?;
        if let Some(batch) = found {
            body["total"] = batch.total.into();
            body["done"] = batch.done.into();
            body["failed"] = batch.failed.into();
        }
    }
    if let Some(failure) = &due.failure {
        // A job's is kept as JSON, a batch's as text.
        body["failure"] = serde_json::from_str::<Value>(failure)
            .unwrap_or_else(|_| json!({ "message": failure }));
    }
    if due.status == "done"
        && let Some(link) = link(delivery, due)
    {
        body["download"] = link.into();
    }
    let body = body.to_string();
    posted(hooks, url, &due.id.to_string(), &body)
        .await
        .map_err(|message| unsent(message, true))
}

/// Posts `body` to a webhook, signed.
async fn posted(hooks: &Hooks, url: String, delivery: &str, body: &str) -> Result<(), String> {
    let time = now().to_string();
    let answer = hooks
        .client
        .post(url)
        .header(header::CONTENT_TYPE.as_str(), "application/json")
        .header("X-TypeSmith-Delivery", delivery)
        .header("X-TypeSmith-Timestamp", &time)
        .header(
            "X-TypeSmith-Signature",
            signature(&hooks.secret, &time, body),
        )
        .body(body.to_owned())
        .send()
        .await
        // The URL may hold a token of the receiver's.
        .map_err(|e| format!("Not reached: {}", e.without_url()))?;
    match answer.status() {
        status if status.is_success() => Ok(()),
        status => Err(format!("It answered {}.", status.as_u16())),
    }
}

fn locked(server: &Server) -> Result<MutexGuard<'_, Store>, String> {
    server
        .store
        .lock()
        .map_err(|_| "the store is not usable".into())
}

/// Sends the next thing that is due. False when there is none.
async fn send(server: &Server) -> Result<bool, String> {
    let Some(due) = locked(server)?.due(now())? else {
        return Ok(false);
    };
    let sent = match due.kind.as_str() {
        "email" => send_mail(server, &due).await,
        _ => send_hook(server, &due).await,
    };
    let (id, kind, source) = (due.id, &due.kind, &due.source);
    let attempts = due.attempts + 1;
    match sent {
        Ok(()) => {
            locked(server)?.delivered(id, "sent", attempts, 0, None)?;
            println!("delivery id={id} kind={kind} source={source} status=sent");
        }
        Err(Unsent { message, passing }) => {
            let again = passing && attempts < server.jobs.settings.attempts;
            let status = if again { "waiting" } else { "failed" };
            let wait = if again { server.jobs.wait(attempts) } else { 0 };
            locked(server)?.delivered(id, status, attempts, wait, Some(&message))?;
            println!("delivery id={id} kind={kind} source={source} status={status} {message}");
        }
    }
    Ok(true)
}

/// Sends what is due until the server is told to stop.
pub async fn run(server: Arc<Server>) {
    while !server.jobs.stopping() {
        loop {
            match send(&server).await {
                Ok(true) if !server.jobs.stopping() => {}
                Ok(_) => break,
                Err(error) => {
                    println!("error delivery {error}");
                    break;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// The file a link leads to. The link's token is what lets it be read.
async fn download(State(server): State<Arc<Server>>, Parts(token): Parts<String>) -> Response {
    let missing = || Failure::new(Kind::UnknownJob, "This link is no longer good.");
    let read = async {
        let source: Option<String> = store(&server)?
            .db
            .query_row(
                "select source from deliveries where token = ?1",
                [&token],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| internal(e.to_string()))?;
        let source = source.ok_or_else(missing)?;
        let due = {
            let store = store(&server)?;
            let job = store.job(&source).map_err(internal)?;
            let batch = store.batch(&source).map_err(internal)?;
            let name: Option<String> = store
                .db
                .query_row("select name from jobs where id = ?1", [&source], |row| {
                    row.get(0)
                })
                .optional()
                .map_err(|e| internal(e.to_string()))?
                .flatten();
            let (status, template, output) = match (job, batch) {
                (Some(job), _) => (job.status, job.template, None),
                (None, Some(batch)) => (batch.status, batch.template, Some(batch.output)),
                (None, None) => return Err(missing()),
            };
            if status != "done" {
                return Err(missing());
            }
            Due {
                id: 0,
                source,
                kind: String::new(),
                to: String::new(),
                subject: None,
                token: String::new(),
                attempts: 0,
                status,
                template,
                version: String::new(),
                output,
                name,
                failure: None,
            }
        };
        file(&server, &due).await.map_err(|_| missing())
    };
    match read.await {
        Ok((bytes, name, kind)) => {
            // A name outside ASCII cannot be written plainly in a header.
            let plain: String = name
                .chars()
                .map(|c| if c.is_ascii() { c } else { '-' })
                .collect();
            let headers = [
                (header::CONTENT_TYPE, kind.to_owned()),
                (
                    header::CONTENT_DISPOSITION,
                    format!("attachment; filename=\"{plain}\""),
                ),
                (header::CACHE_CONTROL, "no-store".to_owned()),
            ];
            (headers, bytes).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

/// Who may see where things were sent: those who may manage schedules.
fn overseer(server: &Server, headers: &HeaderMap) -> Result<(), Failure> {
    let wanted = Permissions::WRITE.and(Permissions::ADMIN);
    permitted(server, headers, wanted, "can publish or administer").map(drop)
}

async fn list(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    let result = overseer(&server, &headers).and_then(|()| {
        let sent = store(&server)?.deliveries(None).map_err(internal)?;
        Ok(json!({ "deliveries": told(&sent)? }))
    });
    answered(result)
}

async fn retry(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<i64>,
    headers: HeaderMap,
) -> Response {
    let result = overseer(&server, &headers).and_then(|()| {
        if !store(&server)?.retry_delivery(id).map_err(internal)? {
            let message = "Only a delivery that failed can be sent again.";
            return Err(Failure::new(Kind::Conflict, message));
        }
        Ok(json!({ "id": id, "status": "waiting" }))
    });
    answered(result)
}

pub fn routes() -> Router<Arc<Server>> {
    Router::new()
        .route("/api/v1/download/{token}", get(download))
        .route("/api/v1/deliveries", get(list))
        .route("/api/v1/deliveries/{id}/retry", post(retry))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn delivery(domains: &[&str], hosts: &[&str]) -> Delivery {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("secret");
        std::fs::write(&file, "a secret long enough\n").unwrap();
        let email: Email = toml::from_str(&format!(
            "host = \"localhost\"\nfrom = \"a@b.test\"\ndomains = {domains:?}"
        ))
        .unwrap();
        let webhooks = Webhooks {
            hosts: hosts.iter().map(|h| (*h).to_owned()).collect(),
            secret_env: None,
            secret_file: Some(file),
            secret: None,
        };
        Delivery::new(Some("https://x.test/"), Some(&email), Some(&webhooks)).unwrap()
    }

    #[tokio::test]
    async fn only_what_is_listed_is_sent_to() {
        let some = delivery(&["ex.com"], &["hooks.test"]);
        assert!(some.address("a@EX.com").is_ok());
        assert!(some.address("a@other.com").is_err());
        assert!(some.address("a@ex.com.evil.com").is_err());
        assert!(some.address("not an address").is_err());
        assert!(some.url("https://hooks.test/x").is_ok());
        assert!(some.url("http://hooks.test/x").is_ok());
        assert!(some.url("https://hooks.test.evil.com/x").is_err());
        assert!(some.url("https://user:pass@hooks.test/x").is_err());
        assert!(some.url("file:///etc/passwd").is_err());
        let any = delivery(&["*"], &["*"]);
        assert!(any.address("a@other.com").is_ok());
        assert!(any.url("https://elsewhere.test/").is_ok());
        assert!(any.url("http://elsewhere.test/").is_err());
        let none = delivery(&[], &[]);
        assert!(none.address("a@ex.com").is_err());
        assert!(none.url("https://hooks.test/x").is_err());
    }

    #[test]
    fn a_webhook_is_signed_over_its_time_and_body() {
        let key = hmac::Key::new(hmac::HMAC_SHA256, b"key");
        // As `printf '1.{}' | openssl dgst -sha256 -hmac key` gives it.
        assert_eq!(
            signature(&key, "1", "{}"),
            "sha256=1ba6b8171186efc613e8bcc0cbdab2748f24984d7c5a84faa2637afa0e40d224"
        );
    }
}
