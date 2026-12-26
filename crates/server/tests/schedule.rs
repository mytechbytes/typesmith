//! Schedules, asked of the built program over HTTP.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_typesmith-server");

struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn run(data: &Path, words: &[&str]) -> String {
    let output = Command::new(PROGRAM)
        .args(words)
        .arg("--data-dir")
        .arg(data)
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{said}");
    String::from_utf8(output.stdout).unwrap()
}

fn key(data: &Path, may: &[&str]) -> String {
    let made = run(data, &[&["key", "create"], may].concat());
    let key = made.split_whitespace().find(|word| word.starts_with("ts_"));
    key.unwrap().to_owned()
}

fn ask(address: &str, key: &str, method: &str, path: &str, body: &str) -> (u16, Value) {
    let mut stream = TcpStream::connect(address).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
         Authorization: Bearer {key}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut answer = String::new();
    stream.read_to_string(&mut answer).unwrap();
    let (head, body) = answer.split_once("\r\n\r\n").unwrap();
    let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(body).unwrap_or_default())
}

#[test]
fn a_schedule_sends_its_job_and_can_be_paused() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("data");
    let template = folder.path().join("note");
    std::fs::create_dir_all(&template).unwrap();
    std::fs::write(template.join("report.typ"), "= A note\n").unwrap();
    let template = template.to_str().unwrap();
    run(&data, &["template", "publish", template, "--version", "1"]);
    let writer = key(&data, &["--read", "--write"]);
    let reader = key(&data, &["--read"]);
    let publisher = key(&data, &["--write"]);

    let address = {
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        free.local_addr().unwrap().to_string()
    };
    let child = Command::new(PROGRAM)
        .args(["serve", "--listen", &address, "--data-dir"])
        .arg(&data)
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let _running = Running(child);
    let started = Instant::now();
    while TcpStream::connect(&address).is_err() {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(50));
    }
    let as_writer =
        |method: &str, path: &str, body: &str| ask(&address, &writer, method, path, body);

    let wanted = json!({
        "name": "Mondays", "cron": "0 6 * * 1", "timezone": "Asia/Kolkata",
        "job": { "template": "note" },
    })
    .to_string();
    let (status, _) = ask(&address, &reader, "POST", "/api/v1/schedules", &wanted);
    assert_eq!(status, 403);
    let (status, _) = ask(&address, &publisher, "POST", "/api/v1/schedules", &wanted);
    assert_eq!(status, 403);
    let (status, refused) = as_writer(
        "POST",
        "/api/v1/schedules",
        &wanted.replace("Asia/Kolkata", "Mars/Base"),
    );
    assert_eq!(status, 400, "{refused}");

    let (status, made) = as_writer("POST", "/api/v1/schedules", &wanted);
    assert_eq!(status, 201, "{made}");
    assert!(made["next_local"].as_str().unwrap().ends_with("T06:00:00"));
    let path = format!("/api/v1/schedules/{}", made["id"].as_str().unwrap());

    let (status, _) = as_writer("POST", &format!("{path}/run"), "");
    assert_eq!(status, 200);
    let started = Instant::now();
    let job = loop {
        let (_, schedule) = as_writer("GET", &path, "");
        if let Some(job) = schedule["runs"][0]["made"].as_str() {
            assert_eq!(schedule["runs"][0]["status"], "queued");
            break job.to_owned();
        }
        assert!(started.elapsed() < Duration::from_secs(30), "{schedule}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let started = Instant::now();
    loop {
        // The job is the writer's, who sent the schedule.
        let (status, found) = as_writer("GET", &format!("/api/v1/jobs/{job}"), "");
        assert_eq!(status, 200, "{found}");
        if found["status"] == "done" {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(30), "{found}");
        std::thread::sleep(Duration::from_millis(100));
    }

    // The list says how the run ended, not only that it was sent.
    let (_, listed) = as_writer("GET", "/api/v1/schedules", "");
    assert_eq!(listed["schedules"][0]["last"], "queued");
    assert_eq!(listed["schedules"][0]["outcome"], "done");
    assert_eq!(listed["schedules"][0]["undelivered"], false);
    let (_, shown) = as_writer("GET", &path, "");
    assert_eq!(shown["runs"][0]["outcome"], "done");

    let (_, paused) = as_writer("POST", &format!("{path}/pause"), "");
    assert_eq!(paused["enabled"], false);
    assert_eq!(paused["next_run"], Value::Null);
    let (_, resumed) = as_writer("POST", &format!("{path}/resume"), "");
    assert!(resumed["next_run"].is_string());

    // A schedule stops when its key is revoked, until another takes it over.
    let second = key(&data, &["--read", "--write"]);
    let id = writer.split('_').nth(1).unwrap();
    run(&data, &["key", "revoke", id]);
    let as_second =
        |method: &str, path: &str, body: &str| ask(&address, &second, method, path, body);
    let started = Instant::now();
    loop {
        let (_, schedule) = as_second("GET", &path, "");
        if schedule["enabled"] == false {
            assert!(schedule["paused"].as_str().unwrap().contains("revoked"));
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(20), "{schedule}");
        std::thread::sleep(Duration::from_millis(100));
    }
    let (status, refused) = as_second("POST", &format!("{path}/run"), "");
    assert_eq!(status, 409, "{refused}");
    let (_, resumed) = as_second("POST", &format!("{path}/resume"), "");
    assert_eq!(resumed["enabled"], true);
    assert_eq!(resumed["paused"], Value::Null);
    std::thread::sleep(Duration::from_secs(2));
    let (_, schedule) = as_second("GET", &path, "");
    assert_eq!(schedule["enabled"], true, "{schedule}");
    let as_writer = as_second;

    let (status, _) = as_writer("DELETE", &path, "");
    assert_eq!(status, 200);
    let (status, _) = as_writer("GET", &path, "");
    assert_eq!(status, 404);
}
