//! Protected PDFs, asked of the built program over HTTP.

use std::io::{Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use lopdf::{Document, LoadOptions};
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

fn opens(pdf: &[u8], password: &str) -> bool {
    Document::load_mem_with_options(pdf, LoadOptions::with_password(password))
        .is_ok_and(|d| d.get_pages().len() == 1)
}

fn locked(pdf: &[u8]) -> bool {
    Document::load_mem(pdf).map_or(true, |d| d.is_encrypted())
}

#[test]
fn what_is_asked_to_be_protected_needs_its_password() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("data");
    let template = folder.path().join("note");
    std::fs::create_dir_all(&template).unwrap();
    std::fs::write(template.join("report.typ"), "= A note\n").unwrap();
    let template = template.to_str().unwrap();
    run(&data, &["template", "publish", template, "--version", "1"]);
    let made = run(&data, &["key", "create", "--admin"]);
    let key = made
        .split_whitespace()
        .find(|word| word.starts_with("ts_"))
        .unwrap()
        .to_owned();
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
    let request = |method: &str, path: &str, body: &Value| {
        let body = match body {
            Value::Null => String::new(),
            body => body.to_string(),
        };
        let mut stream = TcpStream::connect(&address).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
             Authorization: Bearer {key}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let split = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&answer[..split]);
        let status: u16 = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, answer[split + 4..].to_vec())
    };
    let ask = |method: &str, path: &str, body: Value| {
        let (status, answer) = request(method, path, &body);
        let answer: Value = serde_json::from_slice(&answer).unwrap_or_default();
        (status, answer)
    };
    let fetch = |path: String| {
        let (status, bytes) = request("GET", &path, &Value::Null);
        assert_eq!(status, 200, "{path}");
        bytes
    };
    let ended = |path: String| {
        let started = Instant::now();
        loop {
            let (_, found) = ask("GET", &path, Value::Null);
            if !["queued", "running"].contains(&found["status"].as_str().unwrap()) {
                return found;
            }
            assert!(started.elapsed() < Duration::from_secs(30), "{found}");
            std::thread::sleep(Duration::from_millis(100));
        }
    };

    // Asked for at once.
    let body = json!({ "template": "note", "protect": { "password": "open-me" } });
    let (status, pdf) = request("POST", "/api/v1/render", &body);
    assert_eq!(status, 200);
    assert!(locked(&pdf) && opens(&pdf, "open-me") && !opens(&pdf, "guess"));
    let body = json!({ "template": "note", "protect": {} });
    assert_eq!(request("POST", "/api/v1/render", &body).0, 400);

    // As a job, whose password is gone once it has been used.
    let body = json!({ "template": "note", "protect": { "password": "job-secret" } });
    let (status, job) = ask("POST", "/api/v1/jobs", body);
    assert_eq!(status, 202, "{job}");
    let path = format!("/api/v1/jobs/{}", job["id"].as_str().unwrap());
    assert_eq!(ended(path.clone())["status"], "done");
    assert!(opens(&fetch(format!("{path}/pdf")), "job-secret"));
    let database = rusqlite::Connection::open(data.join("typesmith.db")).unwrap();
    let kept: u32 = database
        .query_row(
            "select count(*) from jobs where protect is not null",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(kept, 0);

    // Each record its own; one with none is not rendered without.
    let records = json!([
        { "name": "a", "password": "pass-a" },
        { "name": "b", "password": "pass-b" },
        { "name": "c" },
    ]);
    let (status, batch) = ask(
        "POST",
        "/api/v1/batches",
        json!({ "template": "note", "records": records }),
    );
    assert_eq!(status, 202, "{batch}");
    let path = format!("/api/v1/batches/{}", batch["id"].as_str().unwrap());
    let found = ended(path.clone());
    assert_eq!((&found["done"], &found["failed"]), (&json!(2), &json!(1)));
    let mut zip = zip::ZipArchive::new(Cursor::new(fetch(format!("{path}/output")))).unwrap();
    for (name, password) in [("a.pdf", "pass-a"), ("b.pdf", "pass-b")] {
        let mut pdf = Vec::new();
        zip.by_name(name).unwrap().read_to_end(&mut pdf).unwrap();
        assert!(opens(&pdf, password) && !opens(&pdf, "pass-x"), "{name}");
    }
    // Trying again still does not render it unprotected.
    ask("POST", &format!("{path}/retry"), Value::Null);
    assert_eq!(ended(path)["failed"], 1);

    // One merged PDF has one password.
    let merged = json!({ "template": "note", "output": "merged", "records": records });
    assert_eq!(ask("POST", "/api/v1/batches", merged).0, 400);
    let (status, batch) = ask(
        "POST",
        "/api/v1/batches",
        json!({ "template": "note", "output": "merged", "records": [{}],
            "protect": { "password": "whole", "print": false } }),
    );
    assert_eq!(status, 202, "{batch}");
    let path = format!("/api/v1/batches/{}", batch["id"].as_str().unwrap());
    assert_eq!(ended(path.clone())["status"], "done");
    assert!(opens(&fetch(format!("{path}/output")), "whole"));

    // A schedule keeps its password out of sight, and keeps it through a change.
    let wanted = json!({ "name": "s", "cron": "0 6 * * *", "timezone": "UTC",
        "job": { "template": "note", "protect": { "password": "scheduled" } } });
    let (status, made) = ask("POST", "/api/v1/schedules", wanted);
    assert_eq!(status, 201, "{made}");
    assert_eq!(made["request"]["protect"]["password"], "********");
    let stored: String = database
        .query_row("select request from schedules", [], |r| r.get(0))
        .unwrap();
    assert!(!stored.contains("scheduled"), "{stored}");
    let path = format!("/api/v1/schedules/{}", made["id"].as_str().unwrap());
    let changed = json!({ "name": "s", "cron": "0 7 * * *", "timezone": "UTC",
        "job": made["request"] });
    assert_eq!(ask("PUT", &path, changed).0, 200);
    ask("POST", &format!("{path}/run"), Value::Null);
    let started = Instant::now();
    let job = loop {
        let (_, found) = ask("GET", &path, Value::Null);
        if let Some(job) = found["runs"][0]["made"].as_str() {
            break job.to_owned();
        }
        assert!(started.elapsed() < Duration::from_secs(30), "{found}");
        std::thread::sleep(Duration::from_millis(100));
    };
    let path = format!("/api/v1/jobs/{job}");
    assert_eq!(ended(path.clone())["status"], "done");
    let pdf = fetch(format!("{path}/pdf"));
    assert!(opens(&pdf, "scheduled"));
}
