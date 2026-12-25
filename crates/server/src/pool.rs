//! Worker processes. A template is code, so each render happens in a process
//! that can be stopped without taking the server with it.
//!
//! A job goes to a worker as one line of JSON. The answer is one line of JSON,
//! followed by the PDF when there is one.

use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::render::{Failure, Job, Kind, Rendered, Templates};

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Reply {
    Done {
        length: usize,
        warnings: Vec<String>,
    },
    Failed(Failure),
}

/// The worker's side: answers jobs until the server closes the pipe.
pub fn work() -> std::io::Result<()> {
    let mut templates = Templates::new();
    let mut output = std::io::stdout().lock();
    for line in std::io::stdin().lock().lines() {
        let job: Job = serde_json::from_str(&line?)?;
        let (reply, pdf) = match templates.render(&job) {
            Ok(Rendered { pdf, warnings }) => (
                Reply::Done {
                    length: pdf.len(),
                    warnings,
                },
                pdf,
            ),
            Err(failure) => (Reply::Failed(failure), Vec::new()),
        };
        serde_json::to_writer(&mut output, &reply)?;
        output.write_all(b"\n")?;
        output.write_all(&pdf)?;
        output.flush()?;
    }
    Ok(())
}

pub struct Limits {
    pub workers: usize,
    /// For waiting for a free worker, and again for the render itself.
    pub timeout: Duration,
    pub max_pdf_bytes: usize,
}

struct Worker {
    /// Held so that dropping the worker stops the process.
    _child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

pub struct Pool {
    program: PathBuf,
    limits: Limits,
    free: Semaphore,
    idle: Mutex<Vec<Worker>>,
}

/// Why a worker gave no answer. It is not used again.
enum Broken {
    Pipe(std::io::Error),
    TooLarge,
}

impl From<std::io::Error> for Broken {
    fn from(error: std::io::Error) -> Self {
        Self::Pipe(error)
    }
}

impl Pool {
    /// `program` is this server's own executable.
    pub fn new(program: PathBuf, limits: Limits) -> Self {
        Self {
            free: Semaphore::new(limits.workers),
            idle: Mutex::new(Vec::new()),
            program,
            limits,
        }
    }

    /// How many workers there are, and how many are rendering.
    pub fn load(&self) -> (usize, usize) {
        let workers = self.limits.workers;
        (
            workers,
            workers.saturating_sub(self.free.available_permits()),
        )
    }

    fn start(&self) -> std::io::Result<Worker> {
        let mut child = Command::new(&self.program)
            .arg("worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .kill_on_drop(true)
            .spawn()?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(std::io::Error::other("the worker has no pipes"));
        };
        Ok(Worker {
            _child: child,
            input,
            output: BufReader::new(output),
        })
    }

    async fn exchange(
        &self,
        worker: &mut Worker,
        job: &[u8],
    ) -> Result<Result<Rendered, Failure>, Broken> {
        worker.input.write_all(job).await?;
        worker.input.flush().await?;
        let mut line = String::new();
        if worker.output.read_line(&mut line).await? == 0 {
            return Err(std::io::Error::from(std::io::ErrorKind::UnexpectedEof).into());
        }
        match serde_json::from_str(&line).map_err(std::io::Error::from)? {
            Reply::Failed(failure) => Ok(Err(failure)),
            Reply::Done { length, .. } if length > self.limits.max_pdf_bytes => {
                Err(Broken::TooLarge)
            }
            Reply::Done { length, warnings } => {
                let mut pdf = vec![0; length];
                worker.output.read_exact(&mut pdf).await?;
                Ok(Ok(Rendered { pdf, warnings }))
            }
        }
    }

    pub async fn render(&self, job: &Job) -> Result<Rendered, Failure> {
        let internal = |error: std::io::Error| {
            let mut failure =
                Failure::new(Kind::Internal, format!("The render worker failed: {error}"));
            failure.passing = true;
            failure
        };
        let mut line = serde_json::to_vec(job).map_err(|e| internal(e.into()))?;
        line.push(b'\n');

        let _permit = timeout(self.limits.timeout, self.free.acquire())
            .await
            .ok()
            .and_then(Result::ok)
            .ok_or_else(|| Failure::new(Kind::Busy, "All workers are busy. Try again."))?;

        let waiting = self.idle.lock().ok().and_then(|mut idle| idle.pop());
        // A worker that was waiting may have died, so it gets a second chance.
        let mut reused = waiting.is_some();
        let mut worker = match waiting {
            Some(worker) => worker,
            None => self.start().map_err(internal)?,
        };
        loop {
            let Ok(answer) = timeout(self.limits.timeout, self.exchange(&mut worker, &line)).await
            else {
                return Err(Failure::new(Kind::Timeout, "The render took too long."));
            };
            match answer {
                Ok(result) => {
                    if let Ok(mut idle) = self.idle.lock() {
                        idle.push(worker);
                    }
                    return result;
                }
                Err(Broken::TooLarge) => {
                    return Err(Failure::new(
                        Kind::TooLarge,
                        "The PDF is over the size limit.",
                    ));
                }
                Err(Broken::Pipe(_)) if reused => {
                    reused = false;
                    worker = self.start().map_err(internal)?;
                }
                Err(Broken::Pipe(error)) => return Err(internal(error)),
            }
        }
    }
}
