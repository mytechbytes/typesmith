//! Renders that are sent at set times. A time that is due is written down
//! before anything is sent, so that stopping the server loses none, and a time
//! missed while it was off is made up.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use std::time::Duration;

use axum::Router;
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path as Parts, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use rusqlite::{OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use serde_json::value::RawValue;
use serde_json::{Value, json};

use crate::batch;
use crate::cron::Cron;
use crate::http::{
    Server, accept_job, answered, checked_job, found, internal, parsed, permitted, rejected, store,
    told,
};
use crate::jobs::now;
use crate::keys::Permissions;
use crate::protect::Protect;
use crate::render::{Failure, Job, Kind};
use crate::source;
use crate::store::{Store, database};

/// The runs kept of each schedule.
const KEPT: u32 = 200;
/// The most times counted when working out what was missed.
const MOST_COUNTED: usize = 1_000_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wanted {
    name: String,
    cron: String,
    timezone: String,
    /// The request of `POST /api/v1/jobs`.
    job: Option<Box<RawValue>>,
    /// The request of `POST /api/v1/batches`.
    batch: Option<Box<RawValue>>,
}

/// A schedule that has been checked, ready to be kept.
struct Plan {
    name: String,
    cron: String,
    zone: String,
    kind: &'static str,
    request: String,
    next_run: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Schedule {
    pub id: String,
    pub name: String,
    pub cron: String,
    pub timezone: String,
    pub kind: String,
    pub enabled: bool,
    /// Why the server paused it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paused: Option<String>,
    pub created_at: String,
    /// When it is next due, as universal time and as the zone's clocks show it.
    pub next_run: Option<String>,
    pub next_local: Option<String>,
    /// What became of its latest run: queued, skipped or failed.
    pub last: Option<String>,
    /// How the job or batch of that run stands, partial being a batch with
    /// records that failed.
    pub outcome: Option<String>,
    /// Something of that run could not be delivered.
    pub undelivered: bool,
    #[serde(skip)]
    pub request: String,
    #[serde(skip)]
    pub next: Option<i64>,
    #[serde(skip)]
    pub key: String,
}

#[derive(Debug, Serialize)]
pub struct Run {
    pub due: String,
    pub status: String,
    /// How that job or batch stands.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
    pub undelivered: bool,
    /// The id of the job or batch it made.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub made: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// A time that is due and not yet sent.
struct Pending {
    run: i64,
    due: i64,
    attempts: u32,
    schedule: Schedule,
}

fn written(seconds: i64) -> Option<String> {
    Some(Timestamp::from_second(seconds).ok()?.to_string())
}

fn zone_of(name: &str) -> Result<TimeZone, String> {
    TimeZone::get(name).map_err(|_| format!("There is no time zone {name}."))
}

/// How the job or batch that run `r` made stands, or stood when last seen.
const OUTCOME: &str = "coalesce(
    (select case when b.status = 'done' and exists
         (select 1 from jobs where batch = b.id and status = 'failed')
         then 'partial' else b.status end
     from batches b where b.id = r.made),
    (select status from jobs where id = r.made),
    r.outcome)";

/// Whether something of run `r` could not be delivered, or was not when last seen.
const UNDELIVERED: &str = "case
    when exists (select 1 from jobs where id = r.made)
        or exists (select 1 from batches where id = r.made)
    then exists (select 1 from deliveries d where d.status = 'failed'
        and (d.source = r.made or (d.source > r.made || '-' and d.source < r.made || '.')))
    else r.undelivered end";

/// What is noted on run `r`, or else why its job or batch failed.
const NOTE: &str = "coalesce(r.message,
    (select json_extract(failure, '$.message') from jobs where id = r.made),
    (select failure from batches where id = r.made))";

/// Whether the key or user that owns schedule `s` may still act.
const IN_FORCE: &str = "(s.key_id in (select id from keys where revoked_at is null)
    or s.key_id in (select 'user:' || name from users where not disabled))";

const ORPHANED: &str = "Its key was revoked, or its user disabled. Resume it to take it over.";

/// The columns a [`Schedule`] is read from, `s` being its table.
fn columns() -> String {
    let last = |what: &str| {
        format!(
            "(select {what} from schedule_runs r where r.schedule = s.id
                  and r.status <> 'pending' order by r.id desc limit 1)"
        )
    };
    format!(
        "s.id, s.name, s.cron, s.zone, s.kind, s.enabled, s.created_at, s.next_run,
         s.request, s.key_id, {}, {}, {}, s.paused",
        last("r.status"),
        last(OUTCOME),
        last(UNDELIVERED)
    )
}

fn schedule(row: &Row) -> rusqlite::Result<Schedule> {
    let zone: String = row.get(3)?;
    let next: Option<i64> = row.get(7)?;
    let local = next.and_then(|at| {
        let zone = zone_of(&zone).ok()?;
        let time = Timestamp::from_second(at).ok()?.to_zoned_datetime(zone);
        Some(time.datetime().to_string())
    });
    Ok(Schedule {
        id: row.get(0)?,
        name: row.get(1)?,
        cron: row.get(2)?,
        timezone: zone,
        kind: row.get(4)?,
        enabled: row.get(5)?,
        created_at: row.get(6)?,
        next_run: next.and_then(written),
        next_local: local,
        next,
        request: row.get(8)?,
        key: row.get(9)?,
        last: row.get(10)?,
        outcome: row.get(11)?,
        undelivered: row.get::<_, Option<bool>>(12)?.unwrap_or_default(),
        paused: row.get(13)?,
    })
}

impl Store {
    fn add_schedule(&mut self, key: &str, plan: &Plan) -> Result<String, String> {
        let mut random = [0; 8];
        getrandom::fill(&mut random).map_err(|e| format!("No random numbers: {e}"))?;
        let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
        self.db
            .execute(
                "insert into schedules (id, key_id, name, cron, zone, kind, request, next_run)
                 values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    key,
                    plan.name,
                    plan.cron,
                    plan.zone,
                    plan.kind,
                    plan.request,
                    plan.next_run
                ],
            )
            .map_err(database)?;
        Ok(id)
    }

    /// Changes all but whether it is paused.
    fn change_schedule(&mut self, id: &str, plan: &Plan) -> Result<(), String> {
        self.db
            .execute(
                "update schedules set name = ?2, cron = ?3, zone = ?4, kind = ?5,
                     request = ?6, next_run = case when enabled then ?7 end
                 where id = ?1",
                params![
                    id,
                    plan.name,
                    plan.cron,
                    plan.zone,
                    plan.kind,
                    plan.request,
                    plan.next_run
                ],
            )
            .map(drop)
            .map_err(database)
    }

    pub fn schedules(&self) -> Result<Vec<Schedule>, String> {
        let mut query = self
            .db
            .prepare(&format!(
                "select {} from schedules s order by s.name, s.rowid",
                columns()
            ))
            .map_err(database)?;
        let rows = query.query_map([], schedule).map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    fn schedule(&self, id: &str) -> Result<Option<Schedule>, String> {
        self.db
            .query_row(
                &format!("select {} from schedules s where s.id = ?1", columns()),
                [id],
                schedule,
            )
            .optional()
            .map_err(database)
    }

    fn runs(&self, id: &str) -> Result<Vec<Run>, String> {
        let mut query = self
            .db
            .prepare(&format!(
                "select due, status, made, {NOTE}, {OUTCOME}, {UNDELIVERED}
                 from schedule_runs r where schedule = ?1 order by id desc limit 20"
            ))
            .map_err(database)?;
        let rows = query
            .query_map([id], |row| {
                Ok(Run {
                    due: written(row.get(0)?).unwrap_or_default(),
                    status: row.get(1)?,
                    made: row.get(2)?,
                    message: row.get(3)?,
                    outcome: row.get(4)?,
                    undelivered: row.get(5)?,
                })
            })
            .map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    /// Writes down how runs ended, before their jobs and batches are removed.
    pub fn keep_outcomes(&mut self) -> Result<(), String> {
        self.db
            .execute(
                &format!(
                    "update schedule_runs as r set outcome = {OUTCOME},
                         undelivered = {UNDELIVERED}, message = {NOTE}
                     where made is not null"
                ),
                [],
            )
            .map(drop)
            .map_err(database)
    }

    /// Pauses a schedule, or starts it again from `next`. What was waiting to
    /// be sent when it was paused is not sent.
    pub fn set_enabled(&mut self, id: &str, next: Option<i64>, on: bool) -> Result<bool, String> {
        let change = self.db.transaction().map_err(database)?;
        let changed = change
            .execute(
                "update schedules set enabled = ?2, next_run = ?3, paused = null where id = ?1",
                params![id, on, next.filter(|_| on)],
            )
            .map_err(database)?;
        if !on {
            change
                .execute(
                    "update schedule_runs set status = 'skipped', message = 'Paused.'
                     where schedule = ?1 and status = 'pending'",
                    [id],
                )
                .map_err(database)?;
        }
        change.commit().map_err(database)?;
        Ok(changed == 1)
    }

    /// Pauses every schedule whose owner may no longer act, and drops what it
    /// had waiting. Gives the ids of those paused now.
    pub fn pause_orphans(&mut self) -> Result<Vec<String>, String> {
        let orphans: Vec<(String, bool)> = self
            .db
            .prepare(&format!(
                "select s.id, s.enabled from schedules s where not {IN_FORCE}
                 and (s.enabled or exists (select 1 from schedule_runs r
                     where r.schedule = s.id and r.status = 'pending'))"
            ))
            .and_then(|mut query| {
                query
                    .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .map_err(database)?;
        let mut paused = Vec::new();
        for (id, enabled) in orphans {
            self.set_enabled(&id, None, false)?;
            if enabled {
                self.db
                    .execute(
                        "update schedules set paused = ?2 where id = ?1",
                        params![id, ORPHANED],
                    )
                    .map_err(database)?;
                paused.push(id);
            }
        }
        Ok(paused)
    }

    /// Whether the key or user a schedule belongs to may still act.
    pub fn schedule_owned(&self, id: &str) -> Result<bool, String> {
        self.db
            .query_row(
                &format!("select {IN_FORCE} from schedules s where s.id = ?1"),
                [id],
                |row| row.get(0),
            )
            .map_err(database)
    }

    fn take_over(&mut self, id: &str, key: &str) -> Result<(), String> {
        self.db
            .execute(
                "update schedules set key_id = ?2 where id = ?1",
                params![id, key],
            )
            .map(drop)
            .map_err(database)
    }

    pub fn delete_schedule(&mut self, id: &str) -> Result<bool, String> {
        self.db
            .execute("delete from schedule_runs where schedule = ?1", [id])
            .map_err(database)?;
        self.db
            .execute("delete from schedules where id = ?1", [id])
            .map(|changed| changed == 1)
            .map_err(database)
    }

    fn run_now(&mut self, id: &str, due: i64) -> Result<(), String> {
        self.db
            .execute(
                "insert into schedule_runs (schedule, due) values (?1, ?2)",
                params![id, due],
            )
            .map(drop)
            .map_err(database)
    }

    fn due_schedules(&self, at: i64) -> Result<Vec<Schedule>, String> {
        let mut query = self
            .db
            .prepare(&format!(
                "select {} from schedules s where s.enabled and s.next_run <= ?1",
                columns()
            ))
            .map_err(database)?;
        let rows = query.query_map([at], schedule).map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    /// Writes down the times that are due and when the next one is, together.
    fn fall_due(
        &mut self,
        id: &str,
        times: &[i64],
        skipped: Option<(i64, usize)>,
        next: Option<i64>,
    ) -> Result<(), String> {
        let change = self.db.transaction().map_err(database)?;
        if let Some((last, count)) = skipped {
            let message = format!("{count} earlier missed time(s) were not run.");
            change
                .execute(
                    "insert into schedule_runs (schedule, due, status, message)
                     values (?1, ?2, 'skipped', ?3)",
                    params![id, last, message],
                )
                .map_err(database)?;
        }
        for due in times {
            change
                .execute(
                    "insert into schedule_runs (schedule, due) values (?1, ?2)",
                    params![id, due],
                )
                .map_err(database)?;
        }
        change
            .execute(
                "update schedules set next_run = ?2 where id = ?1",
                params![id, next],
            )
            .map_err(database)?;
        change
            .execute(
                "delete from schedule_runs where schedule = ?1 and status <> 'pending'
                     and id <= (select max(id) from schedule_runs where schedule = ?1) - ?2",
                params![id, KEPT],
            )
            .map_err(database)?;
        change.commit().map_err(database)
    }

    fn pending_run(&self, at: i64) -> Result<Option<Pending>, String> {
        self.db
            .query_row(
                &format!(
                    "select {}, r.id, r.due, r.attempts
                     from schedule_runs r join schedules s on s.id = r.schedule
                     where r.status = 'pending' and r.run_after <= ?1 order by r.id limit 1",
                    columns()
                ),
                [at],
                |row| {
                    Ok(Pending {
                        schedule: schedule(row)?,
                        run: row.get(14)?,
                        due: row.get(15)?,
                        attempts: row.get(16)?,
                    })
                },
            )
            .optional()
            .map_err(database)
    }

    fn end_run(
        &mut self,
        run: i64,
        status: &str,
        made: Option<&str>,
        message: Option<&str>,
    ) -> Result<(), String> {
        self.db
            .execute(
                "update schedule_runs set status = ?2, made = ?3, message = ?4 where id = ?1",
                params![run, status, made, message],
            )
            .map(drop)
            .map_err(database)
    }

    fn run_later(&mut self, run: i64, attempts: u32, wait: i64) -> Result<(), String> {
        self.db
            .execute(
                "update schedule_runs set attempts = ?2, run_after = ?3 where id = ?1",
                params![run, attempts, now() + wait],
            )
            .map(drop)
            .map_err(database)
    }
}

/// The times from `first` up to `now` to be run, the newest `most` of them, how
/// many older ones are left out with the last of those, and the next time.
fn missed(
    cron: &Cron,
    zone: &TimeZone,
    first: i64,
    now: i64,
    most: usize,
) -> (Vec<i64>, Option<(i64, usize)>, Option<i64>) {
    let mut times = VecDeque::from([first]);
    let mut skipped = None;
    let mut next = cron.next(first, zone);
    for _ in 0..MOST_COUNTED {
        let Some(at) = next.filter(|at| *at <= now) else {
            break;
        };
        times.push_back(at);
        if times.len() > most
            && let Some(old) = times.pop_front()
        {
            skipped = Some((old, skipped.map_or(0, |(_, count)| count) + 1));
        }
        next = cron.next(at, zone);
    }
    // Too far behind to count: carry on from now.
    if next.is_some_and(|at| at <= now) {
        next = cron.next(now, zone);
    }
    (times.into(), skipped, next)
}

/// The request with `$date` and the like in its parameters filled in for the
/// time it was due, as the zone's clocks show it.
fn filled(request: &str, due: i64, zone: &TimeZone) -> Result<String, String> {
    let date = Timestamp::from_second(due)
        .map_err(|e| e.to_string())?
        .to_zoned_datetime(zone.clone())
        .datetime()
        .date();
    let month = |date: jiff::civil::Date| format!("{:04}-{:02}", date.year(), date.month());
    let yesterday = date.yesterday().map_err(|e| e.to_string())?;
    let last_month = date
        .first_of_month()
        .yesterday()
        .map_err(|e| e.to_string())?;
    let words = [
        ("\"$date\"", date.to_string()),
        ("\"$yesterday\"", yesterday.to_string()),
        ("\"$month\"", month(date)),
        ("\"$last_month\"", month(last_month)),
    ];
    // Raw values, so that numbers keep their digits.
    type Object = BTreeMap<String, Box<RawValue>>;
    let read = |text: &str| serde_json::from_str::<Object>(text).map_err(|e| e.to_string());
    let mut body = read(request)?;
    let Some(given) = body.get("params") else {
        return Ok(request.to_owned());
    };
    let mut params = read(given.get())?;
    for value in params.values_mut() {
        if let Some((_, with)) = words.iter().find(|(word, _)| *word == value.get()) {
            *value = serde_json::value::to_raw_value(with).map_err(|e| e.to_string())?;
        }
    }
    let params = serde_json::value::to_raw_value(&params).map_err(|e| e.to_string())?;
    body.insert("params".into(), params);
    serde_json::to_string(&body).map_err(|e| e.to_string())
}

fn locked(server: &Server) -> Result<MutexGuard<'_, Store>, String> {
    server
        .store
        .lock()
        .map_err(|_| "the store is not usable".into())
}

/// Writes down what is due.
fn fall_due(server: &Server, at: i64) -> Result<(), String> {
    for id in locked(server)?.pause_orphans()? {
        println!("schedule id={id} paused: its owner may no longer act");
    }
    let due = locked(server)?.due_schedules(at)?;
    for schedule in due {
        let (Some(first), Ok(cron), Ok(zone)) = (
            schedule.next,
            Cron::parse(&schedule.cron),
            zone_of(&schedule.timezone),
        ) else {
            println!("error schedule={} cannot be read", schedule.id);
            locked(server)?.set_enabled(&schedule.id, None, false)?;
            continue;
        };
        let most = usize::try_from(server.jobs.settings.catch_up).unwrap_or(usize::MAX);
        let (times, skipped, next) = missed(&cron, &zone, first, at, most);
        locked(server)?.fall_due(&schedule.id, &times, skipped, next)?;
    }
    Ok(())
}

/// Sends the oldest time waiting. False when there is none.
async fn send(server: &Server) -> Result<bool, String> {
    let Some(pending) = locked(server)?.pending_run(now())? else {
        return Ok(false);
    };
    let Pending {
        run,
        due,
        attempts,
        schedule,
    } = pending;
    let zone = zone_of(&schedule.timezone)?;
    let request = opened(server, &schedule.request);
    let sent = match request.and_then(|request| filled(&request, due, &zone)) {
        Ok(body) => {
            let body = Ok(Bytes::from(body));
            match schedule.kind.as_str() {
                "batch" => batch::accept(server, &schedule.key, body).await,
                _ => accept_job(server, &schedule.key, body),
            }
        }
        Err(error) => Err(internal(error)),
    };
    let id = &schedule.id;
    match sent {
        Ok(answer) => {
            let made = answer["id"].as_str();
            locked(server)?.end_run(run, "queued", made, None)?;
            println!(
                "schedule id={id} status=queued made={}",
                made.unwrap_or_default()
            );
            server.jobs.wake();
        }
        // A full queue says nothing about the schedule.
        Err(failure) if failure.kind == Kind::Busy => {
            locked(server)?.run_later(run, attempts, 30)?;
        }
        Err(failure) if failure.passing && attempts + 1 < server.jobs.settings.attempts => {
            let wait = server.jobs.settings.retry_seconds;
            locked(server)?.run_later(run, attempts + 1, wait as i64)?;
        }
        Err(failure) => {
            if let Some(detail) = &failure.detail {
                println!("error schedule={id} {detail}");
            }
            let mut message = vec![failure.message.clone()];
            message.extend(failure.problems.clone());
            locked(server)?.end_run(run, "failed", None, Some(&message.join(" ")))?;
            println!("schedule id={id} status=failed");
        }
    }
    Ok(true)
}

/// Sends what falls due until the server is told to stop.
pub async fn run(server: Arc<Server>) {
    while !server.jobs.stopping() {
        if let Err(error) = fall_due(&server, now()) {
            println!("error schedules {error}");
        }
        loop {
            match send(&server).await {
                Ok(true) if !server.jobs.stopping() => {}
                Ok(_) => break,
                Err(error) => {
                    println!("error schedules {error}");
                    break;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

/// Who may see and change schedules: admins, and those who may both publish and
/// render, so that no schedule does what its maker could not.
fn scheduler(server: &Server, headers: &HeaderMap) -> Result<String, Failure> {
    let wanted = Permissions::WRITE.and(Permissions::ADMIN);
    let (id, may) = permitted(server, headers, wanted, "can publish or administer")?;
    if !may.any(Permissions::ADMIN) && !may.any(Permissions::READ) {
        return Err(Failure::new(
            Kind::Forbidden,
            "This needs a key that can read.",
        ));
    }
    Ok(id)
}

/// Reads and checks a schedule. What would be refused at its time is refused
/// now, as far as can be seen.
fn planned(
    server: &Server,
    body: Result<Bytes, BytesRejection>,
    before: Option<&str>,
) -> Result<Plan, Failure> {
    let wanted: Wanted = parsed(&body.map_err(rejected)?)?;
    let bad = |message: String| Failure::new(Kind::BadRequest, message);
    let name = wanted.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(bad("Give a name of up to 100 characters.".into()));
    }
    let cron = Cron::parse(&wanted.cron).map_err(bad)?;
    let zone = zone_of(&wanted.timezone).map_err(bad)?;
    let next_run = cron.next(now(), &zone);
    let Some(due) = next_run else {
        return Err(bad("That time never comes.".into()));
    };
    let (kind, request) = match (wanted.job, wanted.batch) {
        (Some(job), None) => ("job", job),
        (None, Some(batch)) => ("batch", batch),
        _ => return Err(bad("Give either job or batch.".into())),
    };
    let request = restored(request.get(), before).map_err(bad)?;
    let sample = filled(&request, due, &zone).map_err(bad)?;
    match kind {
        "batch" => batch::check(server, sample.as_bytes())?,
        _ => drop(checked_job(server, Ok(Bytes::from(sample)))?),
    }
    // A password is not kept where it can be read.
    let request = match secret(&request).map_err(bad)? {
        true => server.vault.seal(&request).map_err(internal)?,
        false => request,
    };
    Ok(Plan {
        name,
        cron: wanted.cron.trim().to_owned(),
        zone: wanted.timezone,
        kind,
        request,
        next_run,
    })
}

/// What a schedule would render if it ran today: one PDF, and for a batch how
/// many there would be and which this one is. Nothing is sent anywhere, and the
/// PDF is neither protected nor signed.
struct Sample {
    folder: PathBuf,
    data: Option<String>,
    params: Option<String>,
    total: usize,
    name: Option<String>,
}

async fn sample(server: &Server, body: Result<Bytes, BytesRejection>) -> Result<Sample, Failure> {
    let wanted: Wanted = parsed(&body.map_err(rejected)?)?;
    let bad = |message: String| Failure::new(Kind::BadRequest, message);
    let zone = zone_of(&wanted.timezone).map_err(bad)?;
    let fill = |request: &RawValue| filled(request.get(), now(), &zone).map_err(bad);
    match (wanted.job, wanted.batch) {
        (Some(job), None) => {
            let (job, _) = checked_job(server, Ok(Bytes::from(fill(&job)?)))?;
            let (_, folder) = found(server, &job.template, Some(&job.version))?;
            Ok(Sample {
                folder,
                data: job.data,
                params: job.params,
                total: 1,
                name: None,
            })
        }
        (None, Some(batch)) => {
            let first = batch::first(server, fill(&batch)?.as_bytes()).await?;
            Ok(Sample {
                folder: first.folder,
                data: first.record.data,
                params: first.record.params,
                total: first.total,
                name: first.record.name,
            })
        }
        _ => Err(bad("Give either job or batch.".into())),
    }
}

/// How many records a batch schedule would have today.
async fn count(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let counted = async {
        scheduler(&server, &headers)?;
        let sample = sample(&server, body).await?;
        Ok(serde_json::json!({ "total": sample.total, "name": sample.name }))
    };
    answered(counted.await)
}

async fn preview(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let drawn = async {
        scheduler(&server, &headers)?;
        let Sample {
            folder,
            data,
            params,
            ..
        } = sample(&server, body).await?;
        let params = params
            .map(|p| serde_json::from_str(&p))
            .transpose()
            .map_err(|e| internal(e.to_string()))?;
        let data = source::data(&server.database, &folder, data, params).await?;
        server.pool.render(&Job { folder, data }).await
    };
    match drawn.await {
        Ok(rendered) => {
            let kind = [(header::CONTENT_TYPE, "application/pdf")];
            (kind, rendered.pdf).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

/// What a password is shown as.
const HIDDEN: &str = "********";

type Object = BTreeMap<String, Box<RawValue>>;

fn object(text: &str) -> Result<Object, String> {
    serde_json::from_str(text).map_err(|e| e.to_string())
}

fn protect_of(request: &Object) -> Result<Option<Protect>, String> {
    let given = request.get("protect");
    let read = given.map(|p| serde_json::from_str::<Option<Protect>>(p.get()));
    Ok(read
        .transpose()
        .map_err(|e| format!("protect: {e}"))?
        .flatten())
}

/// Whether the request holds a password, and may be kept at all.
fn secret(request: &str) -> Result<bool, String> {
    #[derive(Deserialize)]
    struct Records {
        records: Option<Vec<Value>>,
    }
    let records: Records = serde_json::from_str(request).map_err(|e| e.to_string())?;
    let mut records = records.records.into_iter().flatten();
    if records.any(|r| !r["password"].is_null()) {
        return Err(
            "A schedule cannot hold a password for each record: name a password column \
             in [batch]."
                .into(),
        );
    }
    let protect = protect_of(&object(request)?)?;
    Ok(protect.is_some_and(|p| p.password.is_some() || p.owner_password.is_some()))
}

fn with_protect(mut request: Object, protect: &Protect) -> Result<String, String> {
    let protect = serde_json::value::to_raw_value(protect).map_err(|e| e.to_string())?;
    request.insert("protect".into(), protect);
    serde_json::to_string(&request).map_err(|e| e.to_string())
}

/// The request as it may be shown.
fn hidden(request: &str) -> Result<String, String> {
    let read = object(request)?;
    let Some(mut protect) = protect_of(&read)? else {
        return Ok(request.to_owned());
    };
    for password in [&mut protect.password, &mut protect.owner_password]
        .into_iter()
        .flatten()
    {
        *password = HIDDEN.into();
    }
    with_protect(read, &protect)
}

/// A request sent back as it was shown, with its passwords put back.
fn restored(request: &str, before: Option<&str>) -> Result<String, String> {
    let read = object(request)?;
    let Some(mut protect) = protect_of(&read)? else {
        return Ok(request.to_owned());
    };
    let hidden = Some(HIDDEN);
    if protect.password.as_deref() != hidden && protect.owner_password.as_deref() != hidden {
        return Ok(request.to_owned());
    }
    let old = before.map(object).transpose()?;
    let old = old.map(|o| protect_of(&o)).transpose()?.flatten();
    let old = old.ok_or("Give the password itself: there is none to keep.")?;
    if protect.password.as_deref() == hidden {
        protect.password = old.password;
    }
    if protect.owner_password.as_deref() == hidden {
        protect.owner_password = old.owner_password;
    }
    with_protect(read, &protect)
}

/// A kept request as it was sent.
fn opened(server: &Server, kept: &str) -> Result<String, String> {
    match kept.starts_with("enc:") {
        true => server.vault.open_sealed(kept),
        false => Ok(kept.to_owned()),
    }
}

fn known(server: &Server, id: &str) -> Result<Schedule, Failure> {
    let found = store(server)?.schedule(id).map_err(internal)?;
    found.ok_or_else(|| Failure::new(Kind::UnknownJob, "There is no such schedule."))
}

/// A schedule with what it sends and its latest runs.
fn whole(server: &Server, id: &str) -> Result<Value, Failure> {
    let schedule = known(server, id)?;
    let mut value = told(&schedule)?;
    let request = opened(server, &schedule.request)
        .and_then(|request| hidden(&request))
        .map_err(internal)?;
    let request: Box<RawValue> =
        serde_json::from_str(&request).map_err(|e| internal(e.to_string()))?;
    value["request"] = told(&request)?;
    value["runs"] = told(&store(server)?.runs(id).map_err(internal)?)?;
    Ok(value)
}

async fn list(State(server): State<Arc<Server>>, headers: HeaderMap) -> Response {
    let result = scheduler(&server, &headers).and_then(|_| {
        let schedules = store(&server)?.schedules().map_err(internal)?;
        Ok(json!({ "schedules": told(&schedules)? }))
    });
    answered(result)
}

async fn show(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    answered(scheduler(&server, &headers).and_then(|_| whole(&server, &id)))
}

async fn create(
    State(server): State<Arc<Server>>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let result = scheduler(&server, &headers).and_then(|key| {
        let plan = planned(&server, body, None)?;
        let id = store(&server)?
            .add_schedule(&key, &plan)
            .map_err(internal)?;
        println!("schedule id={id} created key={key}");
        whole(&server, &id)
    });
    match result {
        Ok(value) => {
            let kind = [(header::CONTENT_TYPE, "application/json")];
            (StatusCode::CREATED, kind, value.to_string()).into_response()
        }
        Err(failure) => answered(Err(failure)),
    }
}

async fn replace(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> Response {
    let result = scheduler(&server, &headers).and_then(|key| {
        let old = known(&server, &id)?;
        let old = opened(&server, &old.request).map_err(internal)?;
        let plan = planned(&server, body, Some(&old))?;
        store(&server)?
            .change_schedule(&id, &plan)
            .map_err(internal)?;
        println!("schedule id={id} changed key={key}");
        whole(&server, &id)
    });
    answered(result)
}

async fn delete(
    State(server): State<Arc<Server>>,
    Parts(id): Parts<String>,
    headers: HeaderMap,
) -> Response {
    let result = scheduler(&server, &headers).and_then(|key| {
        if !store(&server)?.delete_schedule(&id).map_err(internal)? {
            return Err(Failure::new(Kind::UnknownJob, "There is no such schedule."));
        }
        println!("schedule id={id} deleted key={key}");
        Ok(json!({ "deleted": id }))
    });
    answered(result)
}

/// Pauses, starts again, or sends once now.
async fn act(
    State(server): State<Arc<Server>>,
    Parts((id, action)): Parts<(String, String)>,
    headers: HeaderMap,
) -> Response {
    let result = scheduler(&server, &headers).and_then(|key| {
        let schedule = known(&server, &id)?;
        let owned = store(&server)?.schedule_owned(&id).map_err(internal)?;
        match action.as_str() {
            "pause" => {
                store(&server)?
                    .set_enabled(&id, None, false)
                    .map_err(internal)?;
            }
            // From now on: the times it was paused for are not made up.
            "resume" if !schedule.enabled => {
                let cron = Cron::parse(&schedule.cron).map_err(internal)?;
                let zone = zone_of(&schedule.timezone).map_err(internal)?;
                // Whoever resumes what has no owner owns it from now on.
                if !owned {
                    store(&server)?.take_over(&id, &key).map_err(internal)?;
                }
                store(&server)?
                    .set_enabled(&id, cron.next(now(), &zone), true)
                    .map_err(internal)?;
            }
            "resume" => {}
            "run" if !owned => {
                return Err(Failure::new(Kind::Conflict, ORPHANED));
            }
            "run" => store(&server)?.run_now(&id, now()).map_err(internal)?,
            _ => {
                let message = "A schedule can be paused, resumed or run.";
                return Err(Failure::new(Kind::BadRequest, message));
            }
        }
        println!("schedule id={id} {action} key={key}");
        whole(&server, &id)
    });
    answered(result)
}

pub fn routes() -> Router<Arc<Server>> {
    Router::new()
        .route("/api/v1/schedules", get(list).post(create))
        .route("/api/v1/schedules/preview", post(preview))
        .route("/api/v1/schedules/preview/records", post(count))
        .route(
            "/api/v1/schedules/{id}",
            get(show).put(replace).delete(delete),
        )
        .route("/api/v1/schedules/{id}/{action}", post(act))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_a_run_ended_outlasts_its_job() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(folder.path()).unwrap();
        store
            .db
            .execute_batch(
                "insert into schedules (id, key_id, name, cron, zone, kind, request)
                     values ('s', 'k', 'n', '* * * * *', 'UTC', 'job', '{}');
                 insert into schedule_runs (schedule, due, status, made)
                     values ('s', 0, 'queued', 'j');
                 insert into jobs (id, key_id, template, version, status, failure)
                     values ('j', 'k', 't', '1', 'failed', '{\"message\":\"No data.\"}');
                 insert into deliveries (source, kind, target, token, status)
                     values ('j', 'email', 'a@b.test', 't', 'failed');",
            )
            .unwrap();
        store.keep_outcomes().unwrap();
        store
            .db
            .execute_batch("delete from jobs; delete from deliveries;")
            .unwrap();
        let run = store.runs("s").unwrap().remove(0);
        assert_eq!(run.outcome.as_deref(), Some("failed"));
        assert!(run.undelivered);
        assert_eq!(run.message.as_deref(), Some("No data."));
        assert_eq!(
            store.schedules().unwrap()[0].outcome.as_deref(),
            Some("failed")
        );
    }

    #[test]
    fn the_newest_missed_times_are_made_up() {
        let cron = Cron::parse("0 * * * *").unwrap();
        let zone = zone_of("UTC").unwrap();
        // Due at 1:00, and it is now 6:30.
        let (times, skipped, next) = missed(&cron, &zone, 3600, 6 * 3600 + 1800, 3);
        assert_eq!(times, [4 * 3600, 5 * 3600, 6 * 3600]);
        assert_eq!(skipped, Some((3 * 3600, 3)));
        assert_eq!(next, Some(7 * 3600));
        let (times, skipped, _) = missed(&cron, &zone, 3600, 3600, 100);
        assert_eq!((times, skipped), (vec![3600], None));
    }

    #[test]
    fn dates_are_those_of_the_time_it_was_due() {
        let zone = zone_of("Asia/Kolkata").unwrap();
        let due = "2026-12-31T20:00:00Z".parse::<Timestamp>().unwrap();
        let request = r#"{"template":"a","params":{"d":"$date","y":"$yesterday","m":"$month",
            "l":"$last_month","n":12345678901234567890.50,"t":"cost $date"}}"#;
        assert_eq!(
            filled(request, due.as_second(), &zone).unwrap(),
            r#"{"params":{"d":"2027-01-01","l":"2026-12","m":"2027-01","n":12345678901234567890.50,"t":"cost $date","y":"2026-12-31"},"template":"a"}"#
        );
    }
}
