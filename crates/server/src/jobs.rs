//! Renders that are asked for now and done later. A job is written to the
//! database before it is accepted, so that stopping the server loses none.
//!
//! A job that is stopped part way is done again, so one may be rendered twice.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{OptionalExtension, Row, params};
use serde::Serialize;
use serde_json::Value;
use tokio::sync::Notify;

use crate::batch;
use crate::delivery;
use crate::http::renderable;
use crate::http::{Server, store};
use crate::outputs::Outputs;
use crate::protect::MISSING;
use crate::render::{Failure, Job, Kind, Rendered};
use crate::sign::finished;
use crate::source::{self, Params};
use crate::store::{Store, database};

pub const STATUSES: [&str; 5] = ["queued", "running", "done", "failed", "cancelled"];

const LONGEST_WAIT: u64 = 3600;

pub struct Settings {
    /// The most jobs rendered at once.
    pub workers: usize,
    pub attempts: u32,
    /// The wait before the second attempt. Each later one is four times it.
    pub retry_seconds: u64,
    /// How long a finished job is kept.
    pub keep_hours: u64,
    pub max_queued: u64,
    pub max_batch_records: u64,
    /// The most missed times a schedule makes up.
    pub catch_up: u64,
}

pub struct Jobs {
    /// Where finished PDFs are kept.
    pub outputs: Outputs,
    pub settings: Settings,
    running: AtomicUsize,
    stopping: AtomicBool,
    /// A batch's ZIP or merged PDF is being made. One at a time.
    assembling: AtomicBool,
    wake: Notify,
}

/// A job as it is told to whoever asks.
#[derive(Debug, Serialize)]
pub struct State {
    pub id: String,
    pub template: String,
    pub version: String,
    pub status: String,
    pub attempts: u32,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub finished_at: Option<String>,
    /// Why it failed, or why the last attempt did.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<Value>,
    /// failed, waiting or sent: how what was to be sent for it went.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub delivery: Option<String>,
    /// The key that asked for it.
    #[serde(skip)]
    pub key: String,
}

/// What a job was asked to do.
pub struct Wanted {
    pub template: String,
    pub version: String,
    pub data: Option<String>,
    pub params: Option<String>,
    /// A sealed [`Protect`](crate::protect::Protect).
    pub protect: Option<String>,
    pub sign: bool,
}

pub struct Claimed {
    id: String,
    attempts: u32,
    wanted: Wanted,
}

const COLUMNS: &str = "id, template, version, status, attempts, created_at, \
    strftime('%Y-%m-%dT%H:%M:%SZ', finished, 'unixepoch'), failure, key_id";

fn state(row: &Row) -> rusqlite::Result<State> {
    Ok(State {
        id: row.get(0)?,
        template: row.get(1)?,
        version: row.get(2)?,
        status: row.get(3)?,
        attempts: row.get(4)?,
        created_at: row.get(5)?,
        finished_at: row.get(6)?,
        failure: row
            .get::<_, Option<String>>(7)?
            .and_then(|text| serde_json::from_str(&text).ok()),
        key: row.get(8)?,
        delivery: row.get(9)?,
    })
}

pub(crate) fn now() -> i64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |d| d.as_secs() as i64)
}

impl Store {
    pub fn add_job(&mut self, key: &str, wanted: &Wanted) -> Result<String, String> {
        let mut random = [0; 16];
        getrandom::fill(&mut random).map_err(|e| format!("No random numbers: {e}"))?;
        let id: String = random.iter().map(|b| format!("{b:02x}")).collect();
        self.db
            .execute(
                "insert into jobs (id, key_id, template, version, data, params, protect, sign)
                 values (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    key,
                    wanted.template,
                    wanted.version,
                    wanted.data,
                    wanted.params,
                    wanted.protect,
                    wanted.sign
                ],
            )
            .map_err(database)?;
        Ok(id)
    }

    /// How many jobs there are of each status.
    pub fn job_counts(&self) -> Result<Vec<(&'static str, u64)>, String> {
        STATUSES
            .iter()
            .map(|status| {
                self.db
                    .query_row(
                        "select count(*) from jobs where status = ?1",
                        [status],
                        |row| row.get::<_, u32>(0),
                    )
                    .map(|count| (*status, u64::from(count)))
                    .map_err(database)
            })
            .collect()
    }

    /// Jobs of their own, not a batch's records, that have not finished.
    pub fn waiting_jobs(&self) -> Result<u64, String> {
        self.db
            .query_row(
                "select count(*) from jobs
                 where status in ('queued', 'running') and batch is null",
                [],
                |row| row.get::<_, u32>(0),
            )
            .map(u64::from)
            .map_err(database)
    }

    pub fn job(&self, id: &str) -> Result<Option<State>, String> {
        self.db
            .query_row(
                &format!(
                    "select {COLUMNS}, {} from jobs where id = ?1",
                    delivery::summary("jobs.id")
                ),
                [id],
                state,
            )
            .optional()
            .map_err(database)
    }

    /// The newest first, of one key or of all.
    pub fn jobs(&self, key: Option<&str>, status: Option<&str>) -> Result<Vec<State>, String> {
        let mut query = self
            .db
            .prepare(&format!(
                "select {COLUMNS}, {} from jobs
                 where batch is null
                   and (?1 is null or key_id = ?1) and (?2 is null or status = ?2)
                 order by rowid desc limit 200",
                delivery::summary("jobs.id")
            ))
            .map_err(database)?;
        let rows = query
            .query_map(params![key, status], state)
            .map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    /// Stops a job that has not finished. One being rendered is left to end,
    /// and what it makes is thrown away.
    pub fn cancel_job(&mut self, id: &str) -> Result<bool, String> {
        self.db
            .execute(
                "update jobs set status = 'cancelled', finished = ?2
                 where id = ?1 and status in ('queued', 'running')",
                params![id, now()],
            )
            .map(|changed| changed == 1)
            .map_err(database)
    }

    /// Puts a job that failed or was cancelled back in the queue.
    pub fn retry_job(&mut self, id: &str) -> Result<bool, String> {
        let again = self
            .db
            .execute(
                "update jobs set status = 'queued', attempts = 0, run_after = 0,
                     finished = null, failure = null
                 where id = ?1 and status in ('failed', 'cancelled')
                     and (batch is null or batch in
                         (select id from batches where status = 'running'))",
                [id],
            )
            .map_err(database)?
            == 1;
        if again {
            // A webhook told of the failure is told how it ends this time.
            self.db
                .execute(
                    "update deliveries set status = 'waiting', attempts = 0, run_after = 0,
                         message = null
                     where source = ?1 and (status <> 'sent' or kind = 'webhook')",
                    [id],
                )
                .map_err(database)?;
        }
        Ok(again)
    }

    /// Queues again what was running when the server stopped. That attempt
    /// does not count.
    pub fn recover_jobs(&mut self) -> Result<usize, String> {
        self.db
            .execute(
                "update jobs set status = 'queued', attempts = max(attempts - 1, 0)
                 where status = 'running'",
                [],
            )
            .map_err(database)
    }

    /// The next job: one of its own before any batch's record.
    fn claim_job(&mut self) -> Result<Option<Claimed>, String> {
        match self.claim("and batch is null")? {
            Some(claimed) => Ok(Some(claimed)),
            None => self.claim(""),
        }
    }

    fn claim(&mut self, which: &str) -> Result<Option<Claimed>, String> {
        self.db
            .query_row(
                &format!(
                    "update jobs set status = 'running', attempts = attempts + 1
                 where rowid = (select rowid from jobs
                     where status = 'queued' and run_after <= ?1 {which} order by rowid limit 1)
                 returning id, attempts, template, version, data, params, protect, sign"
                ),
                [now()],
                |row| {
                    Ok(Claimed {
                        id: row.get(0)?,
                        attempts: row.get(1)?,
                        wanted: Wanted {
                            template: row.get(2)?,
                            version: row.get(3)?,
                            data: row.get(4)?,
                            params: row.get(5)?,
                            protect: row.get(6)?,
                            sign: row.get(7)?,
                        },
                    })
                },
            )
            .optional()
            .map_err(database)
    }

    /// Records how a running job ended. False if it is no longer running.
    fn end_job(&mut self, id: &str, failure: Option<&str>) -> Result<bool, String> {
        let status = if failure.is_some() { "failed" } else { "done" };
        self.db
            .execute(
                // Once rendered, its password is not needed again.
                "update jobs set status = ?2, failure = ?3, finished = ?4,
                     protect = case when ?2 = 'done' then null else protect end
                 where id = ?1 and status = 'running'",
                params![id, status, failure, now()],
            )
            .map(|changed| changed == 1)
            .map_err(database)
    }

    fn requeue_job(
        &mut self,
        id: &str,
        attempts: u32,
        wait: u64,
        failure: &str,
    ) -> Result<(), String> {
        self.db
            .execute(
                "update jobs set status = 'queued', attempts = ?2, run_after = ?3, failure = ?4
                 where id = ?1 and status = 'running'",
                params![id, attempts, now() + wait as i64, failure],
            )
            .map(drop)
            .map_err(database)
    }

    /// Jobs that finished before `time`, which are to be removed.
    fn old_jobs(&self, time: i64) -> Result<Vec<String>, String> {
        let mut query = self
            .db
            .prepare("select id from jobs where finished <= ?1 and batch is null")
            .map_err(database)?;
        let rows = query
            .query_map([time], |row| row.get(0))
            .map_err(database)?;
        rows.collect::<Result<_, _>>().map_err(database)
    }

    /// Removes a job if it is still an old finished one.
    fn remove_job(&mut self, id: &str, before: i64) -> Result<(), String> {
        self.db
            .execute(
                "delete from jobs where id = ?1 and finished <= ?2",
                params![id, before],
            )
            .map(drop)
            .map_err(database)
    }
}

impl Jobs {
    pub fn new(outputs: Outputs, settings: Settings) -> Self {
        Self {
            outputs,
            settings,
            running: AtomicUsize::new(0),
            stopping: AtomicBool::new(false),
            assembling: AtomicBool::new(false),
            wake: Notify::new(),
        }
    }

    /// Takes no more jobs; `run` returns when those in hand are done.
    pub fn stop(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.wake.notify_one();
    }

    pub fn stopping(&self) -> bool {
        self.stopping.load(Ordering::SeqCst)
    }

    pub fn wake(&self) {
        self.wake.notify_one();
    }

    /// How long to wait after a failed attempt.
    pub(crate) fn wait(&self, attempts: u32) -> u64 {
        let times = 4u64.saturating_pow(attempts.saturating_sub(1));
        self.settings
            .retry_seconds
            .saturating_mul(times)
            .min(LONGEST_WAIT)
    }
}

async fn render(server: &Server, wanted: Wanted) -> Result<Rendered, Failure> {
    let internal = |e: String| {
        let mut failure = Failure::new(Kind::Internal, e);
        failure.passing = true;
        failure
    };
    let found = store(server)?
        .find(&wanted.template, Some(&wanted.version))
        .map_err(internal)?;
    let Some(found) = found else {
        let message = "There is no such version any more.";
        return Err(Failure::new(Kind::UnknownTemplate, message));
    };
    // A draft that a job was made for may since have been published.
    renderable(&found.version, found.state)?;
    let params = wanted
        .params
        .map(|text| serde_json::from_str::<Params>(&text))
        .transpose()
        .map_err(|e| Failure::new(Kind::Internal, e.to_string()))?;
    let protect = match wanted.protect.as_deref() {
        None => None,
        Some(MISSING) => {
            let message = "This record has no password that can be used.";
            return Err(Failure::new(Kind::BadData, message));
        }
        Some(sealed) => Some(
            server
                .vault
                .kept(sealed)
                .map_err(|e| Failure::new(Kind::Internal, e))?,
        ),
    };
    // Never given out unsigned because the settings changed since it was asked.
    let signer = server.signer_if(wanted.sign)?;
    let folder = found.folder;
    let data = source::data(&server.database, &folder, wanted.data, params).await?;
    let mut rendered = server.pool.render(&Job { folder, data }).await?;
    rendered.pdf = finished(rendered.pdf, protect, signer).await?;
    Ok(rendered)
}

/// Records what came of an attempt.
async fn finish(
    server: &Server,
    id: &str,
    attempts: u32,
    result: Result<Rendered, Failure>,
) -> Result<&'static str, String> {
    let jobs = &server.jobs;
    let result = match result {
        Ok(rendered) => match jobs.outputs.put(id, rendered.pdf).await {
            Ok(()) => Ok(rendered.warnings),
            Err(error) => {
                let mut failure = Failure::new(Kind::Internal, "The PDF could not be kept.");
                failure.detail = Some(error);
                failure.passing = true;
                Err(failure)
            }
        },
        Err(failure) => Err(failure),
    };
    match result {
        Ok(warnings) => {
            // The store is let go before the PDF is removed.
            let done = store_of(server)?.end_job(id, None)?;
            if !done {
                jobs.outputs.delete(id).await?;
                return Ok("cancelled");
            }
            for warning in warnings {
                println!("warning job={id} {warning}");
            }
            Ok("done")
        }
        Err(failure) => {
            if let Some(detail) = &failure.detail {
                println!("error job={id} {detail}");
            }
            let told = serde_json::to_string(&failure).map_err(|e| e.to_string())?;
            let mut store = store_of(server)?;
            // Busy says nothing about the job, so it is not an attempt.
            if failure.kind == Kind::Busy {
                store.requeue_job(id, attempts - 1, 1, &told)?;
                Ok("queued")
            } else if failure.passing && attempts < jobs.settings.attempts {
                store.requeue_job(id, attempts, jobs.wait(attempts), &told)?;
                Ok("queued")
            } else {
                store.end_job(id, Some(&told))?;
                Ok("failed")
            }
        }
    }
}

fn store_of(server: &Server) -> Result<MutexGuard<'_, Store>, String> {
    server
        .store
        .lock()
        .map_err(|_| "the store is not usable".into())
}

async fn attempt(server: Arc<Server>, claimed: Claimed) {
    let Claimed {
        id,
        attempts,
        wanted,
    } = claimed;
    let started = Instant::now();
    let result = render(&server, wanted).await;
    match finish(&server, &id, attempts, result).await {
        Ok(status) => {
            server.metrics.attempt(status, started.elapsed());
            println!("job id={id} attempt={attempts} status={status}");
        }
        // It stays running, and is done again after a restart.
        Err(error) => println!("error job={id} {error}"),
    }
    server.jobs.running.fetch_sub(1, Ordering::SeqCst);
    server.jobs.wake();
}

fn claim(server: &Server) -> Option<Claimed> {
    let claimed = server.store.lock().ok()?.claim_job();
    claimed.unwrap_or_else(|error| {
        println!("error jobs {error}");
        None
    })
}

/// Removes finished jobs that have been kept long enough.
async fn purge(server: &Server) -> Result<(), String> {
    let keep = server.jobs.settings.keep_hours.saturating_mul(3600);
    let before = now().saturating_sub(i64::try_from(keep).unwrap_or(i64::MAX));
    store_of(server)?.keep_outcomes()?;
    let old = store_of(server)?.old_jobs(before)?;
    for id in old {
        // The row goes first: a retry must not find its PDF taken from it.
        store_of(server)?.remove_job(&id, before)?;
        server.jobs.outputs.delete(&id).await?;
    }
    batch::purge(server, before).await?;
    store_of(server)?
        .db
        .execute(delivery::FORGET, [])
        .map_err(database)?;
    Ok(())
}

/// Makes the output of a batch whose records have all ended.
fn assemble(server: &Arc<Server>) {
    if server.jobs.assembling.load(Ordering::SeqCst) {
        return;
    }
    let ready = store_of(server).and_then(|store| store.ready_batch());
    match ready {
        Ok(None) => {}
        Ok(Some(id)) => {
            server.jobs.assembling.store(true, Ordering::SeqCst);
            let server = server.clone();
            tokio::spawn(async move {
                if let Err(error) = batch::assemble(&server, &id).await {
                    println!("error batch={id} {error}");
                }
                server.jobs.assembling.store(false, Ordering::SeqCst);
                server.jobs.wake();
            });
        }
        Err(error) => println!("error batches {error}"),
    }
}

/// Renders queued jobs until told to stop.
pub async fn run(server: Arc<Server>) {
    let mut purged = None::<tokio::time::Instant>;
    loop {
        if purged.is_none_or(|at| at.elapsed() >= Duration::from_secs(60)) {
            if let Err(error) = purge(&server).await {
                println!("error jobs {error}");
            }
            purged = Some(tokio::time::Instant::now());
        }
        let stopping = server.jobs.stopping.load(Ordering::SeqCst);
        if stopping
            && server.jobs.running.load(Ordering::SeqCst) == 0
            && !server.jobs.assembling.load(Ordering::SeqCst)
        {
            return;
        }
        while !stopping && server.jobs.running.load(Ordering::SeqCst) < server.jobs.settings.workers
        {
            let Some(claimed) = claim(&server) else { break };
            server.jobs.running.fetch_add(1, Ordering::SeqCst);
            tokio::spawn(attempt(server.clone(), claimed));
        }
        if !stopping {
            assemble(&server);
        }
        // A job may also become due, or be queued again from the command line.
        let _ = tokio::time::timeout(Duration::from_millis(500), server.jobs.wake.notified()).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted() -> Wanted {
        Wanted {
            template: "a".into(),
            version: "1".into(),
            data: None,
            params: None,
            protect: None,
            sign: false,
        }
    }

    #[test]
    fn a_job_moves_only_as_its_state_allows() {
        let folder = tempfile::tempdir().unwrap();
        let mut store = Store::open(folder.path()).unwrap();
        let first = store.add_job("k", &wanted()).unwrap();
        let second = store.add_job("k", &wanted()).unwrap();
        assert_eq!(store.waiting_jobs().unwrap(), 2);

        let claimed = store.claim_job().unwrap().unwrap();
        assert_eq!((claimed.id.as_str(), claimed.attempts), (first.as_str(), 1));
        assert!(!store.retry_job(&first).unwrap());

        // Stopped part way: queued again, and that attempt is not counted.
        assert_eq!(store.recover_jobs().unwrap(), 1);
        let job = store.job(&first).unwrap().unwrap();
        assert_eq!((job.status.as_str(), job.attempts), ("queued", 0));

        // Cancelled while rendering: what comes of it is not recorded.
        store.claim_job().unwrap().unwrap();
        assert!(store.cancel_job(&first).unwrap());
        assert!(!store.end_job(&first, None).unwrap());
        assert_eq!(store.job(&first).unwrap().unwrap().status, "cancelled");
        assert!(store.retry_job(&first).unwrap());

        // One that is waiting to be retried is passed over until it is due.
        store.claim_job().unwrap().unwrap();
        store.requeue_job(&first, 1, 600, "{}").unwrap();
        assert_eq!(store.claim_job().unwrap().unwrap().id, second);
        assert!(store.claim_job().unwrap().is_none());

        // Only finished jobs grow old.
        assert!(store.end_job(&second, None).unwrap());
        assert_eq!(
            store.old_jobs(now() + 1).unwrap(),
            std::slice::from_ref(&second)
        );
        assert!(store.old_jobs(now() - 60).unwrap().is_empty());
        store.remove_job(&second, now() + 1).unwrap();
        assert!(store.job(&second).unwrap().is_none());
    }
}
