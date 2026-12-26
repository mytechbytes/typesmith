//! Many renders asked for at once: one job for each record, then a ZIP of the
//! PDFs or one PDF of them all.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{DefaultBodyLimit, Path as Parts, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};
use typesmith_connect::Report;

use crate::delivery::{self, Deliver, Target};
use crate::http::{
    Server, answered, found, internal, parsed, reader, rejected, sees_all, store, told,
};
use crate::jobs::now;
use crate::merge::merge;
use crate::protect::{MISSING, Protect, usable};
use crate::render::{Failure, Kind};
use crate::sign::finished;
use crate::source::Params;
use crate::store::{Store, database};

/// The most failures told with a batch.
const MOST_ERRORS: u32 = 1000;

#[derive(Debug, Clone, Copy, PartialEq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Output {
    /// Each record's PDF in a ZIP.
    #[default]
    Zip,
    /// One PDF, the records in order.
    Merged,
}

impl Output {
    fn name(self) -> &'static str {
        match self {
            Self::Zip => "zip",
            Self::Merged => "merged",
        }
    }
}

/// Where a batch's output is kept.
pub(crate) fn kept(id: &str, output: &str) -> String {
    match output {
        "zip" => format!("batch-{id}.zip"),
        _ => format!("batch-{id}.pdf"),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    template: String,
    version: Option<String>,
    #[serde(default)]
    output: Output,
    /// Given to every record, and to the query that lists them.
    params: Option<Params>,
    /// The records; without them the report's `[batch]` query lists them.
    records: Option<Vec<Sent>>,
    /// Who is sent the output, or each record's PDF.
    deliver: Option<Deliver>,
    protect: Option<Protect>,
    #[serde(default)]
    sign: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sent {
    name: Option<String>,
    data: Option<Box<RawValue>>,
    params: Option<Params>,
    /// Who is sent this record's own PDF.
    #[serde(default)]
    email: Vec<String>,
    /// Opens this record's own PDF.
    password: Option<String>,
}

/// A record ready to be queued.
pub struct Record {
    pub name: Option<String>,
    pub data: Option<String>,
    pub params: Option<String>,
    pub email: Vec<String>,
    /// As sent or as the query gave it.
    pub password: Option<String>,
    /// How its PDF is to be protected, sealed.
    pub protect: Option<String>,
    pub sign: bool,
}

/// What goes with a batch and its records.
#[derive(Default)]
pub struct Extras {
    /// Of the output.
    pub whole: Vec<Target>,
    /// Of each record's own PDF, in the records' order.
    pub records: Vec<Vec<Target>>,
    /// How a merged PDF is to be protected, sealed.
    pub protect: Option<String>,
    /// Whether a merged PDF is to be signed.
    pub sign: bool,
}

/// A batch as it is told to whoever asks.
#[derive(Debug, Serialize)]
pub struct Batch {
    pub id: String,
    pub template: String,
    pub version: String,
    pub output: String,
    pub status: String,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// Why it has no output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    pub total: u32,
    pub done: u32,
    pub failed: u32,
    pub cancelled: u32,
    pub waiting: u32,
    /// failed, waiting or sent: how what was to be sent for it went.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
    #[serde(skip)]
    pub key: String,
}

#[derive(Debug, Serialize)]
pub struct Problem {
    pub record: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    pub job: String,
    pub failure: Value,
}

struct Ended {
    job: String,
    record: u32,
    name: Option<String>,
    done: bool,
}

const COLUMNS: &str = "b.id, b.template, b.version, b.output, b.status, b.created_at, \
    strftime('%Y-%m-%dT%H:%M:%SZ', b.finished, 'unixepoch'), b.failure, b.key_id, \
    count(j.id), \
    count(case when j.status = 'done' then 1 end), \
    count(case when j.status = 'failed' then 1 end), \
    count(case when j.status = 'cancelled' then 1 end), \
    count(case when j.status in ('queued', 'running') then 1 end)";

fn batch(row: &Row) -> rusqlite::Result<Batch> {
    Ok(Batch {
        id: row.get(0)?,
        template: row.get(1)?,
        version: row.get(2)?,
        output: row.get(3)?,
        status: row.get(4)?,
        created_at: row.get(5)?,
        finished_at: row.get(6)?,
        failure: row.get(7)?,
        key: row.get(8)?,
        total: row.get(9)?,
        done: row.get(10)?,
        failed: row.get(11)?,
        cancelled: row.get(12)?,
        waiting: row.get(13)?,
        delivery: row.get(14)?,
    })
}

impl Store {
    pub fn add_batch(
        &mut self,
        key: &str,
        template: &str,
        version: &str,
        output: Output,
        records: &[Record],
        extras: &Extras,
    ) -> Result<String, String> {
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|e| format!("No random numbers: {e}"))?;
        let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
        // All of it, or none.
        let change = self.db.transaction().map_err(database)?;
        change
            .execute(
                "insert into batches (id, key_id, template, version, output, protect, sign)
                 values (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id,
                    key,
                    template,
                    version,
                    output.name(),
                    extras.protect,
                    extras.sign
                ],
            )
            .map_err(database)?;
        {
            let mut add = change
                .prepare(
                    "insert into jobs
                         (id, key_id, template, version, data, params, batch, record, name,
                          protect, sign)
                     values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                )
                .map_err(database)?;
            for (at, record) in records.iter().enumerate() {
                let number = at + 1;
                add.execute(params![
                    format!("{id}-{number}"),
                    key,
                    template,
                    version,
                    record.data,
                    record.params,
                    id,
                    number as i64,
                    record.name,
                    record.protect,
                    record.sign
                ])
                .map_err(database)?;
                if let Some(mails) = extras.records.get(at) {
                    delivery::add(&change, &format!("{id}-{number}"), mails)?;
                }
            }
        }
        delivery::add(&change, &id, &extras.whole)?;
        change.commit().map_err(database)?;
        Ok(id)
    }

    pub fn batch(&self, id: &str) -> Result<Option<Batch>, String> {
        self.db
            .query_row(
                &format!(
                    "select {COLUMNS}, {} from batches b left join jobs j on j.batch = b.id
                     where b.id = ?1 group by b.id",
                    delivery::summary("b.id")
                ),
                [id],
                batch,
            )
            .optional()
            .map_err(database)
    }

    /// The newest first, of one key or of all, and whether there are older.
    pub fn batches(&self, key: Option<&str>, which: &Which) -> Result<(Vec<Batch>, bool), String> {
        let limit = which.limit.unwrap_or(100).clamp(1, 100);
        let mut query = self
            .db
            .prepare(&format!(
                "select {COLUMNS}, {} from batches b left join jobs j on j.batch = b.id
                 where (?1 is null or b.key_id = ?1) and (?2 is null or b.status = ?2)
                     and (?3 = '' or instr(lower(b.template), lower(?3)) > 0
                          or instr(b.id, lower(?3)) = 1)
                 group by b.id order by b.rowid desc limit ?4 offset ?5",
                delivery::summary("b.id")
            ))
            .map_err(database)?;
        // One more than asked for says whether there is another page.
        let asked = params![
            key,
            which.status.as_deref(),
            which.search.as_deref().unwrap_or_default().trim(),
            limit + 1,
            which.offset.unwrap_or(0),
        ];
        let rows = query.query_map(asked, batch).map_err(database)?;
        let mut found: Vec<Batch> = rows.collect::<Result<_, _>>().map_err(database)?;
        let more = found.len() > limit as usize;
        found.truncate(limit as usize);
        Ok((found, more))
    }

    fn problems(&self, id: &str) -> Result<Vec<Problem>, String> {
        let mut query = self
            .db
            .prepare(
                "select record, name, id, failure from jobs
                 where batch = ?1 and status = 'failed' order by record limit ?2",
            )
            .map_err(database)?;
        let rows = query
            .query_map(params![id, MOST_ERRORS], |row| {
                Ok(Problem {
                    record: row.get(0)?,
                    name: row.get(1)?,
                    job: row.get(2)?,
                    failure: row
                        .get::<_, Option<String>>(3)?
                        .and_then(|text| serde_json::from_str(&text).ok())
                        .unwrap_or_default(),
                })
            })
            .map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    fn records(&self, id: &str) -> Result<Vec<Ended>, String> {
        let mut query = self
            .db
            .prepare(
                "select id, record, name, status = 'done' from jobs
                 where batch = ?1 order by record",
            )
            .map_err(database)?;
        let rows = query
            .query_map([id], |row| {
                Ok(Ended {
                    job: row.get(0)?,
                    record: row.get(1)?,
                    name: row.get(2)?,
                    done: row.get(3)?,
                })
            })
            .map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    /// Records of batches that have not finished.
    pub fn waiting_records(&self) -> Result<u64, String> {
        self.db
            .query_row(
                "select count(*) from jobs
                 where status in ('queued', 'running') and batch is not null",
                [],
                |row| row.get::<_, u32>(0),
            )
            .map(u64::from)
            .map_err(database)
    }

    /// A running batch with nothing left to render.
    pub fn ready_batch(&self) -> Result<Option<String>, String> {
        self.db
            .query_row(
                "select id from batches b where status = 'running' and not exists
                     (select 1 from jobs where batch = b.id and status in ('queued', 'running'))
                 order by rowid limit 1",
                [],
                |row| row.get(0),
            )
            .optional()
            .map_err(database)
    }

    fn end_batch(&mut self, id: &str, failure: Option<&str>) -> Result<bool, String> {
        let status = if failure.is_some() { "failed" } else { "done" };
        self.db
            .execute(
                // Kept only while something may have to be rendered again.
                "update batches set status = ?2, failure = ?3, finished = ?4,
                     protect = case when ?2 = 'done' and not exists
                         (select 1 from jobs where batch = ?1 and status <> 'done')
                         then null else protect end
                 where id = ?1 and status = 'running'",
                params![id, status, failure, now()],
            )
            .map(|changed| changed == 1)
            .map_err(database)
    }

    /// What is still to be done to a merged PDF: protecting and signing it.
    fn batch_finish(&self, id: &str) -> Result<(Option<String>, bool), String> {
        self.db
            .query_row(
                "select protect, sign from batches where id = ?1",
                [id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(database)
    }

    /// Stops a batch that has not finished.
    pub fn cancel_batch(&mut self, id: &str) -> Result<bool, String> {
        let change = self.db.transaction().map_err(database)?;
        let stopped = change
            .execute(
                "update batches set status = 'cancelled', finished = ?2
                 where id = ?1 and status = 'running'",
                params![id, now()],
            )
            .map_err(database)?;
        if stopped == 1 {
            change
                .execute(
                    "update jobs set status = 'cancelled', finished = ?2
                     where batch = ?1 and status in ('queued', 'running')",
                    params![id, now()],
                )
                .map_err(database)?;
        }
        change.commit().map_err(database)?;
        Ok(stopped == 1)
    }

    /// Renders again what failed or was cancelled, then makes the output anew.
    /// One whose output could not be made is only assembled again.
    pub fn retry_batch(&mut self, id: &str) -> Result<bool, String> {
        let change = self.db.transaction().map_err(database)?;
        let again = change
            .execute(
                "update batches set status = 'running', failure = null, finished = null
                 where id = ?1 and status <> 'running' and (status <> 'done' or exists
                     (select 1 from jobs where batch = ?1 and status <> 'done'))",
                [id],
            )
            .map_err(database)?;
        if again == 1 {
            change
                .execute(
                    "update jobs set status = 'queued', attempts = 0, run_after = 0,
                         finished = null, failure = null
                     where batch = ?1 and status in ('failed', 'cancelled')",
                    [id],
                )
                .map_err(database)?;
            // The output is made anew, so it is sent anew. A record's own mail
            // that has gone is not sent twice.
            change
                .execute(
                    "update deliveries set status = 'waiting', attempts = 0, run_after = 0,
                         message = null
                     where source = ?1 or (status <> 'sent' and source in
                         (select id from jobs where batch = ?1))",
                    [id],
                )
                .map_err(database)?;
        }
        change.commit().map_err(database)?;
        Ok(again == 1)
    }

    fn old_batches(&self, time: i64) -> Result<Vec<(String, String)>, String> {
        let mut query = self
            .db
            .prepare("select id, output from batches where finished <= ?1")
            .map_err(database)?;
        let rows = query
            .query_map([time], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    fn remove_batch(&mut self, id: &str, before: i64) -> Result<(), String> {
        let change = self.db.transaction().map_err(database)?;
        let removed = change
            .execute(
                "delete from batches where id = ?1 and finished <= ?2",
                params![id, before],
            )
            .map_err(database)?;
        if removed == 1 {
            change
                .execute("delete from jobs where batch = ?1", [id])
                .map_err(database)?;
        }
        change.commit().map_err(database)
    }
}

/// Removes finished batches that have been kept long enough.
pub async fn purge(server: &Server, before: i64) -> Result<(), String> {
    let locked = || {
        server
            .store
            .lock()
            .map_err(|_| "the store is not usable".to_owned())
    };
    let old = locked()?.old_batches(before)?;
    for (id, output) in old {
        let records = locked()?.records(&id)?;
        // The rows go first: a retry must not find its PDFs taken from it.
        locked()?.remove_batch(&id, before)?;
        for record in records {
            server.jobs.outputs.delete(&record.job).await?;
        }
        server.jobs.outputs.delete(&kept(&id, &output)).await?;
    }
    Ok(())
}

/// A file name from a record's name, unlike any taken before.
fn file_name(name: Option<&str>, record: u32, taken: &mut HashSet<String>) -> String {
    let safe: String = name
        .unwrap_or_default()
        .chars()
        .map(|c| match c.is_alphanumeric() || "-_. ".contains(c) {
            true => c,
            false => '-',
        })
        .take(80)
        .collect();
    let safe = safe.trim_matches([' ', '.']);
    let base = match safe.is_empty() {
        true => format!("record-{record:05}"),
        false => safe.to_owned(),
    };
    let mut name = format!("{base}.pdf");
    let mut count = 1;
    // Some file systems take capitals and small letters for the same.
    while !taken.insert(name.to_lowercase()) {
        count += 1;
        name = format!("{base}-{count}.pdf");
    }
    name
}

async fn output_of(server: &Server, id: &str, output: &str) -> Result<Vec<u8>, String> {
    let locked = || {
        server
            .store
            .lock()
            .map_err(|_| "the store is not usable".to_owned())
    };
    let records = locked()?.records(id)?;
    let problems = locked()?.problems(id)?;
    if !records.iter().any(|r| r.done) {
        return Err("No record was rendered.".into());
    }
    let mut taken = HashSet::from(["errors.json".to_owned()]);
    let mut files = Vec::new();
    for record in records.iter().filter(|r| r.done) {
        let pdf = server.jobs.outputs.get(&record.job).await?;
        let name = file_name(record.name.as_deref(), record.record, &mut taken);
        files.push((name, pdf));
    }
    let zipped = output == "zip";
    if zipped && files.len() < records.len() {
        let errors = serde_json::to_vec_pretty(&problems).map_err(|e| e.to_string())?;
        files.push(("errors.json".into(), errors));
    }
    let work = tokio::task::spawn_blocking(move || match zipped {
        true => typesmith_engine::zip(&files),
        false => merge(files.into_iter().map(|(_, pdf)| Ok(pdf))),
    });
    work.await.map_err(|e| e.to_string())?
}

/// Makes a ready batch's output and records how it ended.
pub async fn assemble(server: &Server, id: &str) -> Result<(), String> {
    let locked = || {
        server
            .store
            .lock()
            .map_err(|_| "the store is not usable".to_owned())
    };
    let Some(batch) = locked()?.batch(id)? else {
        return Ok(());
    };
    let file = kept(id, &batch.output);
    let (sealed, sign) = locked()?.batch_finish(id)?;
    let protected = async {
        let bytes = output_of(server, id, &batch.output).await?;
        let protect = sealed.map(|s| server.vault.kept(&s)).transpose()?;
        let told = |failure: Failure| failure.message;
        let signer = server.signer_if(sign).map_err(told)?;
        finished(bytes, protect, signer).await.map_err(told)
    };
    let made = match protected.await {
        Ok(bytes) => server.jobs.outputs.put(&file, bytes).await,
        Err(error) => Err(error),
    };
    let failure = made.err();
    let recorded = locked()?.end_batch(id, failure.as_deref())?;
    if !recorded {
        // Cancelled while it was being made.
        return server.jobs.outputs.delete(&file).await;
    }
    let status = if failure.is_some() { "failed" } else { "done" };
    println!(
        "batch id={id} status={status} done={} failed={}",
        batch.done, batch.failed
    );
    Ok(())
}

/// A row's columns that are parameters, over what was given to every record.
fn record_params(
    shared: &Params,
    row: &BTreeMap<String, Box<RawValue>>,
    kinds: &BTreeMap<String, &str>,
) -> Result<String, String> {
    let mut params = shared.clone();
    for (column, value) in row {
        let Some(kind) = kinds.get(column) else {
            continue;
        };
        // A code kept as a number is still text to the report.
        let number = value
            .get()
            .starts_with(|c: char| c == '-' || c.is_ascii_digit());
        let value = match *kind == "text" && number {
            true => serde_json::value::to_raw_value(value.get()).map_err(|e| e.to_string())?,
            false => value.clone(),
        };
        params.insert(column.clone(), value);
    }
    serde_json::to_string(&params).map_err(|e| e.to_string())
}

/// A row's value as a record's name.
fn named(raw: &RawValue) -> Option<String> {
    match serde_json::from_str::<Value>(raw.get()).ok()? {
        Value::String(text) => Some(text),
        Value::Null => None,
        other => Some(other.to_string()),
    }
}

/// The addresses in a row's value, parted by commas or semicolons.
fn addresses(raw: &RawValue) -> Vec<String> {
    named(raw)
        .unwrap_or_default()
        .split([',', ';'])
        .map(str::trim)
        .filter(|a| !a.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Whether each record is to have a password of its own.
fn own_passwords(report: Option<&Report>, sent: Option<&[Sent]>) -> bool {
    match sent {
        Some(records) => records.iter().any(|r| r.password.is_some()),
        None => report.and_then(Report::batch_password).is_some(),
    }
}

/// What cannot be done with the protection asked for.
fn allowed(
    output: Output,
    each: bool,
    protect: Option<&Protect>,
    own: bool,
    sign: bool,
) -> Result<(), Failure> {
    let refused = |message: String| Err(Failure::new(Kind::BadRequest, message));
    if let Some(Err(message)) = protect.map(|p| p.check(own)) {
        return refused(message);
    }
    if output == Output::Merged {
        if own && protect.is_none_or(|p| p.password.is_none()) {
            let message = "A merged PDF has one password: give protect.password, or ask for a ZIP.";
            return refused(message.into());
        }
        if each && (protect.is_some() || sign) {
            let message = "To mail each record its own protected or signed PDF, ask for a ZIP.";
            return refused(message.into());
        }
    }
    Ok(())
}

/// Sets how each record's PDF is protected. A merged PDF is protected whole,
/// once made. A record that should have a password and has none is never
/// rendered without one.
fn protected(
    server: &Server,
    output: Output,
    protect: Option<&Protect>,
    own: bool,
    records: &mut [Record],
) -> Result<Option<String>, Failure> {
    let keep = |p: &Protect| server.vault.keep(p).map_err(internal);
    let whole = protect.map(keep).transpose()?;
    if output == Output::Merged {
        return Ok(whole);
    }
    for record in records {
        record.protect = if own {
            let mut each = protect.cloned().unwrap_or_default();
            each.password = record.password.take().or(each.password);
            match each.password.as_deref().is_some_and(usable) {
                true => Some(keep(&each)?),
                false => Some(MISSING.to_owned()),
            }
        } else {
            whole.clone()
        };
    }
    Ok(None)
}

/// The records the report's own query lists.
async fn listed(
    server: &Server,
    report: Option<&Report>,
    shared: &Params,
    each: bool,
) -> Result<Vec<Record>, Failure> {
    let Some((report, (batch, name))) = report.and_then(|r| Some((r, r.batch()?))) else {
        let message = "Send records: this template has no [batch] query to list them.";
        return Err(Failure::new(Kind::BadRequest, message));
    };
    let email = report.batch_email();
    let password = report.batch_password();
    if each && email.is_none() {
        let message = "[batch] names no email column to send each record to.";
        return Err(Failure::new(Kind::BadRequest, message));
    }
    let values = batch.values(shared).map_err(|problems| {
        Failure::new(Kind::BadData, "The parameters do not fit.").with(problems)
    })?;
    let data = server.database.gather(&batch, &values).await?;
    let mut data: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(&data).map_err(|e| internal(e.to_string()))?;
    let rows = data.remove(typesmith_connect::report::BATCH);
    let rows: Vec<BTreeMap<String, Box<RawValue>>> = rows
        .map(|rows| serde_json::from_str(rows.get()))
        .transpose()
        .map_err(|_| Failure::new(Kind::TemplateError, "[batch] must give a list of rows."))?
        .unwrap_or_default();
    let parameters = report.parameters();
    let kinds = parameters
        .iter()
        .map(|p| (p.name.clone(), p.kind))
        .collect();
    rows.iter()
        .map(|row| {
            Ok(Record {
                name: row.get(name).and_then(|raw| named(raw)),
                data: None,
                params: Some(record_params(shared, row, &kinds).map_err(internal)?),
                email: match email.filter(|_| each) {
                    Some(column) => row
                        .get(column)
                        .map(|raw| addresses(raw))
                        .unwrap_or_default(),
                    None => Vec::new(),
                },
                password: password
                    .and_then(|column| row.get(column))
                    .and_then(|raw| named(raw)),
                protect: None,
                sign: false,
            })
        })
        .collect()
}

/// The records as sent, each with the parameters they all have.
fn given(
    report: Option<&Report>,
    shared: &Params,
    sent: Vec<Sent>,
) -> Result<Vec<Record>, Failure> {
    let refused = |message: &str| Err(Failure::new(Kind::BadRequest, message));
    let mut records = Vec::with_capacity(sent.len());
    for record in sent {
        if record.data.is_some() && record.params.is_some() {
            return refused("A record has data or params, not both.");
        }
        let params = match record.data {
            Some(_) => None,
            None => {
                let mut params = shared.clone();
                params.extend(record.params.unwrap_or_default());
                if report.is_none() && !params.is_empty() {
                    return refused("This template takes data, not params.");
                }
                Some(serde_json::to_string(&params).map_err(|e| internal(e.to_string()))?)
            }
        };
        records.push(Record {
            name: record.name,
            data: record.data.map(|d| d.get().to_owned()),
            params: params.filter(|p| p != "{}"),
            email: record.email,
            password: record.password,
            protect: None,
            sign: false,
        });
    }
    Ok(records)
}

pub(crate) async fn accept(
    server: &Server,
    key: &str,
    body: Result<Bytes, BytesRejection>,
) -> Result<Value, Failure> {
    let request: Request = parsed(&body.map_err(rejected)?)?;
    let (version, folder) = found(server, &request.template, request.version.as_deref())?;
    let report = Report::load(&folder).map_err(|e| Failure::new(Kind::TemplateError, e))?;
    let most = server.jobs.settings.max_batch_records;
    let full = || Failure::new(Kind::Busy, "Too many records are waiting. Try again later.");
    if store(server)?.waiting_records().map_err(internal)? >= most {
        return Err(full());
    }
    let targets = server.delivery.targets(request.deliver.as_ref(), true)?;
    let each = request.deliver.as_ref().is_some_and(|d| d.each);
    let shared = request.params.unwrap_or_default();
    let own = own_passwords(report.as_ref(), request.records.as_deref());
    allowed(
        request.output,
        each,
        request.protect.as_ref(),
        own,
        request.sign,
    )?;
    server.signer_if(request.sign)?;
    let mut records = match request.records {
        Some(sent) => given(report.as_ref(), &shared, sent)?,
        None => listed(server, report.as_ref(), &shared, each).await?,
    };
    if records.is_empty() {
        return Err(Failure::new(
            Kind::NoData,
            "There are no records to render.",
        ));
    }
    if records.len() as u64 > most {
        let message = format!("A batch can have {most} records.");
        return Err(Failure::new(Kind::TooLarge, message));
    }
    let template = request.template;
    let sealed = protected(
        server,
        request.output,
        request.protect.as_ref(),
        own,
        &mut records,
    )?;
    // A merged PDF is signed whole, once made; in a ZIP each record is.
    let merged = request.output == Output::Merged;
    for record in &mut records {
        record.sign = request.sign && !merged;
    }
    let mails: Vec<Vec<Target>> = records
        .iter()
        .map(|record| {
            server
                .delivery
                .record_targets(&record.email, request.deliver.as_ref())
        })
        .collect();
    let id = store(server)?
        .add_batch(
            key,
            &template,
            &version,
            request.output,
            &records,
            &Extras {
                whole: targets,
                records: mails,
                protect: sealed,
                sign: request.sign && merged,
            },
        )
        .map_err(internal)?;
    let total = records.len();
    println!("batch id={id} template={template} version={version} key={key} records={total}");
    Ok(json!({ "id": id, "status": "running", "total": total,
        "template": template, "version": version }))
}

/// The first record a batch would have, to be looked at before it is sent.
pub(crate) struct First {
    pub folder: PathBuf,
    pub record: Record,
    pub total: usize,
}

pub(crate) async fn first(server: &Server, body: &[u8]) -> Result<First, Failure> {
    let request: Request = parsed(body)?;
    let (_, folder) = found(server, &request.template, request.version.as_deref())?;
    let report = Report::load(&folder).map_err(|e| Failure::new(Kind::TemplateError, e))?;
    let shared = request.params.unwrap_or_default();
    let mut records = match request.records {
        Some(sent) => given(report.as_ref(), &shared, sent)?,
        None => listed(server, report.as_ref(), &shared, false).await?,
    };
    let total = records.len();
    if records.is_empty() {
        let message = "There are no records to render.";
        return Err(Failure::new(Kind::NoData, message));
    }
    Ok(First {
        folder,
        record: records.swap_remove(0),
        total,
    })
}

/// What can be seen to be wrong with a batch that is to be sent later.
pub(crate) fn check(server: &Server, body: &[u8]) -> Result<(), Failure> {
    let request: Request = parsed(body)?;
    let (_, folder) = found(server, &request.template, request.version.as_deref())?;
    let report = Report::load(&folder).map_err(|e| Failure::new(Kind::TemplateError, e))?;
    server.delivery.targets(request.deliver.as_ref(), true)?;
    let each = request.deliver.as_ref().is_some_and(|d| d.each);
    let own = own_passwords(report.as_ref(), request.records.as_deref());
    allowed(
        request.output,
        each,
        request.protect.as_ref(),
        own,
        request.sign,
    )?;
    server.signer_if(request.sign)?;
    if request.deliver.as_ref().is_some_and(|d| d.each)
        && request.records.is_none()
        && report.as_ref().and_then(Report::batch_email).is_none()
    {
        let message = "[batch] names no email column to send each record to.";
        return Err(Failure::new(Kind::BadRequest, message));
    }
    if request.records.is_none() && !report.is_some_and(|r| r.has_batch()) {
        let message = "Send records: this template has no [batch] query to list them.";
        return Err(Failure::new(Kind::BadRequest, message));
    }
    Ok(())
}

async fn submit(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let key = match reader(&server, &headers) {
        Ok((key, _)) => key,
        Err(failure) => return answered(Err(failure)),
    };
    match accept(&server, &key, body).await {
        Ok(value) => {
            server.jobs.wake();
            let kind = [(header::CONTENT_TYPE, "application/json")];
            (StatusCode::ACCEPTED, kind, value.to_string()).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

/// A batch the key may see: its own, or any for a key that can publish.
fn visible(server: &Server, headers: &HeaderMap, id: &str) -> Result<Batch, Failure> {
    let (key, held) = reader(server, headers)?;
    let found = store(server)?.batch(id).map_err(internal)?;
    found
        .filter(|batch| batch.key == key || sees_all(held))
        .ok_or_else(|| Failure::new(Kind::UnknownJob, "There is no such batch."))
}

/// A batch with what went wrong in it.
fn whole(server: &Server, batch: &Batch) -> Result<Value, Failure> {
    let mut value = told(batch)?;
    let problems = store(server)?.problems(&batch.id).map_err(internal)?;
    value["errors"] = told(&problems)?;
    let store = store(server)?;
    let sent = store.deliveries(Some(&batch.id)).map_err(internal)?;
    if !sent.is_empty() {
        value["deliveries"] = told(&sent)?;
    }
    let mail = store.record_mail(&batch.id).map_err(internal)?;
    if !mail.is_empty() {
        value["record_mail"] = told(&mail.into_iter().collect::<BTreeMap<_, _>>())?;
    }
    Ok(value)
}

/// Which batches are asked for.
#[derive(Default, Deserialize)]
pub struct Which {
    status: Option<String>,
    /// Part of a template's name, or the start of an id.
    search: Option<String>,
    /// 100 if not given, which is also the most.
    limit: Option<u32>,
    offset: Option<u32>,
}

async fn list(
    State(server): State<Arc<Server>>,
    Query(which): Query<Which>,
    headers: HeaderMap,
) -> Response {
    let result = reader(&server, &headers).and_then(|(key, held)| {
        let own = (!sees_all(held)).then_some(key.as_str());
        let (batches, more) = store(&server)?.batches(own, &which).map_err(internal)?;
        Ok(json!({ "batches": told(&batches)?, "more": more }))
    });
    answered(result)
}

async fn show(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    answered(visible(&server, &headers, &id).and_then(|batch| whole(&server, &batch)))
}

async fn output(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    let read = async {
        let batch = visible(&server, &headers, &id)?;
        if batch.status != "done" {
            let message = format!("The batch is {}, so it has no output.", batch.status);
            return Err(Failure::new(Kind::Conflict, message));
        }
        let file = kept(&batch.id, &batch.output);
        let bytes = server.jobs.outputs.get(&file).await.map_err(|e| {
            let mut failure = internal("The output cannot be read.".into());
            failure.detail = Some(e);
            failure
        })?;
        Ok((batch.output, bytes))
    };
    match read.await {
        Ok((output, bytes)) => {
            let kind = match output.as_str() {
                "zip" => "application/zip",
                _ => "application/pdf",
            };
            ([(header::CONTENT_TYPE, kind)], bytes).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

/// Cancels or retries a batch, and tells how it now stands.
fn change(
    server: &Server,
    headers: &HeaderMap,
    id: &str,
    how: fn(&mut Store, &str) -> Result<bool, String>,
    done: &str,
) -> Result<Value, Failure> {
    let batch = visible(server, headers, id)?;
    if !how(&mut *store(server)?, id).map_err(internal)? {
        let message = format!("The batch is {}, so it cannot be {done}.", batch.status);
        return Err(Failure::new(Kind::Conflict, message));
    }
    println!("batch id={id} {done}");
    server.jobs.wake();
    let now = visible(server, headers, id)?;
    whole(server, &now)
}

async fn cancel(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    answered(change(
        &server,
        &headers,
        &id,
        Store::cancel_batch,
        "cancelled",
    ))
}

async fn retry(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    answered(change(
        &server,
        &headers,
        &id,
        Store::retry_batch,
        "retried",
    ))
}

/// `large` is the most a request with records in it may be.
pub fn routes(large: DefaultBodyLimit) -> Router<Arc<Server>> {
    Router::new()
        .route("/api/v1/batches", post(submit).layer(large).get(list))
        .route("/api/v1/batches/{id}", get(show))
        .route("/api/v1/batches/{id}/output", get(output))
        .route("/api/v1/batches/{id}/cancel", post(cancel))
        .route("/api/v1/batches/{id}/retry", post(retry))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record() -> Record {
        Record {
            name: Some("a".into()),
            data: Some("{}".into()),
            params: None,
            email: Vec::new(),
            password: None,
            protect: None,
            sign: false,
        }
    }

    #[test]
    fn a_batch_waits_for_its_records_and_retries_what_failed() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(folder.path()).unwrap();
        let id = store
            .add_batch(
                "k",
                "t",
                "1",
                Output::Zip,
                &[record(), record()],
                &Extras::default(),
            )
            .unwrap();
        assert_eq!(store.waiting_records().unwrap(), 2);
        assert_eq!(store.waiting_jobs().unwrap(), 0);
        assert!(store.ready_batch().unwrap().is_none());
        assert!(!store.retry_batch(&id).unwrap());

        assert!(store.cancel_batch(&id).unwrap());
        let now = store.batch(&id).unwrap().unwrap();
        assert_eq!((now.status.as_str(), now.cancelled), ("cancelled", 2));
        // A record of a finished batch is not retried alone.
        assert!(!store.retry_job(&format!("{id}-1")).unwrap());
        assert!(store.retry_batch(&id).unwrap());
        assert_eq!(store.batch(&id).unwrap().unwrap().waiting, 2);
    }

    #[test]
    fn file_names_are_safe_and_differ() {
        let mut taken = HashSet::new();
        let mut name = |given| file_name(given, 7, &mut taken);
        assert_eq!(name(Some("A/1")), "A-1.pdf");
        assert_eq!(name(Some("a-1")), "a-1-2.pdf");
        assert_eq!(name(Some("..")), "record-00007.pdf");
        assert_eq!(name(None), "record-00007-2.pdf");
    }
}
