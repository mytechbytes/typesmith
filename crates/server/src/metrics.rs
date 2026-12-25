//! Counts for `/metrics`, in the text form Prometheus reads. They start from
//! nothing when the server does.

use std::collections::BTreeMap;
use std::fmt::Write;
use std::sync::Mutex;
use std::time::Duration;

/// The upper bounds, in seconds, of the render time buckets.
const BUCKETS: [f64; 9] = [0.05, 0.1, 0.25, 0.5, 1.0, 2.5, 5.0, 10.0, 30.0];

#[derive(Default)]
struct Counts {
    /// Renders that were waited for, by HTTP status.
    renders: BTreeMap<u16, u64>,
    /// Attempts at jobs, by how they ended.
    attempts: BTreeMap<&'static str, u64>,
    /// Times of the PDFs made, either way.
    buckets: [u64; BUCKETS.len()],
    made: u64,
    seconds: f64,
}

impl Counts {
    fn time(&mut self, took: Duration) {
        let seconds = took.as_secs_f64();
        for (bound, count) in BUCKETS.iter().zip(&mut self.buckets) {
            if seconds <= *bound {
                *count += 1;
            }
        }
        self.made += 1;
        self.seconds += seconds;
    }
}

#[derive(Default)]
pub struct Metrics(Mutex<Counts>);

impl Metrics {
    pub fn render(&self, status: u16, took: Duration) {
        if let Ok(mut counts) = self.0.lock() {
            *counts.renders.entry(status).or_default() += 1;
            if status == 200 {
                counts.time(took);
            }
        }
    }

    pub fn attempt(&self, outcome: &'static str, took: Duration) {
        if let Ok(mut counts) = self.0.lock() {
            *counts.attempts.entry(outcome).or_default() += 1;
            if outcome == "done" {
                counts.time(took);
            }
        }
    }

    /// The text of `/metrics`, with what is true now added.
    pub fn text(&self, jobs: &[(&str, u64)], workers: usize, busy: usize) -> String {
        let Ok(counts) = self.0.lock() else {
            return String::new();
        };
        let mut out = String::new();
        // Writing to a string does not fail.
        let _ = writeln!(out, "# TYPE typesmith_renders_total counter");
        for (status, count) in &counts.renders {
            let _ = writeln!(
                out,
                "typesmith_renders_total{{status=\"{status}\"}} {count}"
            );
        }
        let _ = writeln!(out, "# TYPE typesmith_job_attempts_total counter");
        for (outcome, count) in &counts.attempts {
            let _ = writeln!(
                out,
                "typesmith_job_attempts_total{{outcome=\"{outcome}\"}} {count}"
            );
        }
        let _ = writeln!(out, "# TYPE typesmith_render_seconds histogram");
        for (bound, count) in BUCKETS.iter().zip(&counts.buckets) {
            let _ = writeln!(
                out,
                "typesmith_render_seconds_bucket{{le=\"{bound}\"}} {count}"
            );
        }
        let (made, seconds) = (counts.made, counts.seconds);
        let _ = writeln!(out, "typesmith_render_seconds_bucket{{le=\"+Inf\"}} {made}");
        let _ = writeln!(out, "typesmith_render_seconds_sum {seconds}");
        let _ = writeln!(out, "typesmith_render_seconds_count {made}");
        let _ = writeln!(out, "# TYPE typesmith_jobs gauge");
        for (status, count) in jobs {
            let _ = writeln!(out, "typesmith_jobs{{status=\"{status}\"}} {count}");
        }
        let _ = writeln!(out, "# TYPE typesmith_workers gauge");
        let _ = writeln!(out, "typesmith_workers {workers}");
        let _ = writeln!(out, "# TYPE typesmith_workers_busy gauge");
        let _ = writeln!(out, "typesmith_workers_busy {busy}");
        out
    }
}
