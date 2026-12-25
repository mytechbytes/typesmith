//! The built server, run as a person would run it.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use typesmith_engine::{GST_INVOICE_DATA, Renderer, gst_invoice};

const PROGRAM: &str = env!("CARGO_BIN_EXE_typesmith-server");

/// The sample invoice as a template folder.
fn invoice(folder: &Path) {
    std::fs::create_dir_all(folder).unwrap();
    let text = gst_invoice("report.data.json").unwrap();
    std::fs::write(folder.join("report.typ"), text).unwrap();
    std::fs::write(folder.join("report.data.json"), GST_INVOICE_DATA).unwrap();
}

fn simple(folder: &Path, text: &str) {
    std::fs::create_dir_all(folder).unwrap();
    std::fs::write(folder.join("report.typ"), text).unwrap();
}

/// Runs a `template` command against the data folder in `root`.
fn template(root: &Path, words: &[&str]) {
    let status = Command::new(PROGRAM)
        .arg("template")
        .args(words)
        .args(["--data-dir", "data"])
        .current_dir(root)
        .stdout(Stdio::null())
        .status()
        .unwrap();
    assert!(status.success(), "{words:?}");
}

/// Runs a `key` command and gives back what it printed.
fn key(root: &Path, words: &[&str]) -> String {
    let output = Command::new(PROGRAM)
        .arg("key")
        .args(words)
        .args(["--data-dir", "data"])
        .current_dir(root)
        .stderr(Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success(), "{words:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

struct Running {
    child: Child,
    address: String,
    key: String,
}

impl Running {
    /// Publishes every folder in `templates` as version 1 and serves them.
    fn start(templates: &Path, options: &[&str]) -> Self {
        for entry in std::fs::read_dir(templates).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            if name != "data" {
                template(templates, &["publish", &name, "--version", "1"]);
            }
        }
        Self::serve(templates, options)
    }

    fn serve(root: &Path, options: &[&str]) -> Self {
        Self::serve_with(root, options, &[])
    }

    fn serve_with(root: &Path, options: &[&str], environment: &[(&str, &str)]) -> Self {
        let key = key(root, &["create"]);
        let mut child = Command::new(PROGRAM)
            .args(["serve", "--listen", "127.0.0.1:0", "--data-dir", "data"])
            .current_dir(root)
            .args(options)
            .envs(environment.iter().copied())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let address = line.trim().rsplit("http://").next().unwrap().to_owned();
        // The log has to be read, or the server would stop when its pipe fills.
        std::thread::spawn(move || std::io::copy(&mut output, &mut std::io::sink()));
        Self {
            child,
            address,
            key,
        }
    }

    fn post(&self, body: &str) -> (u16, Vec<u8>) {
        self.send(&format!("Authorization: Bearer {}\r\n", self.key), body)
    }

    fn send(&self, headers: &str, body: &str) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        let head = format!(
            "POST /api/v1/render HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        // A refused request may be answered before all of it is sent.
        let _ = stream.write_all(body.as_bytes());
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let end = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&answer[..end]);
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, answer[end + 4..].to_vec())
    }

    fn refused(&self, body: &str) -> (u16, String) {
        let (status, body) = self.post(body);
        (
            status,
            String::from_utf8_lossy(&body).chars().take(300).collect(),
        )
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn request(template: &str, data: &str) -> String {
    format!(r#"{{"template":"{template}","data":{data}}}"#)
}

#[test]
fn renders_what_was_sent_and_not_the_sample() {
    let templates = tempfile::tempdir().unwrap();
    invoice(&templates.path().join("gst-invoice"));
    let server = Running::start(templates.path(), &["--workers", "1"]);

    let (status, sample) = server.post(&request("gst-invoice", GST_INVOICE_DATA));
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&sample));
    assert!(sample.starts_with(b"%PDF"));
    // No data is an empty invoice, not the sample beside the template.
    let (status, empty) = server.post(r#"{"template":"gst-invoice"}"#);
    assert_eq!(status, 200);
    assert_ne!(empty.len(), sample.len());
    // The same worker gives the same file again.
    let (_, again) = server.post(&request("gst-invoice", GST_INVOICE_DATA));
    assert_eq!(again, sample);
}

#[test]
fn lays_out_as_studio_does() {
    let folder = tempfile::tempdir().unwrap();
    invoice(folder.path());
    let text = std::fs::read_to_string(folder.path().join("report.typ")).unwrap();
    let pages = |mut renderer: Renderer| {
        renderer.set_root(Some(folder.path().to_owned()));
        let (pages, problems) = renderer.render(&text);
        let pages = pages.unwrap_or_else(|| panic!("{problems:?}"));
        pages.into_iter().map(|p| p.hash).collect::<Vec<_>>()
    };
    let studio = pages(Renderer::new());

    let mut server = Renderer::without_system_fonts(None);
    std::fs::remove_file(folder.path().join("report.data.json")).unwrap();
    assert!(server.set_file("report.data.json", GST_INVOICE_DATA.into()));
    let served = pages(server);
    std::fs::write(folder.path().join("report.data.json"), GST_INVOICE_DATA).unwrap();
    assert_eq!(studio, pages(Renderer::new()));
    assert_eq!(studio, served);
}

#[test]
fn says_what_is_wrong() {
    let templates = tempfile::tempdir().unwrap();
    invoice(&templates.path().join("gst-invoice"));
    std::fs::write(
        templates.path().join("gst-invoice/report.schema.json"),
        r#"{"type":"object","required":["invoice"]}"#,
    )
    .unwrap();
    simple(&templates.path().join("broken"), "#nothing()");
    simple(&templates.path().join("plain"), "Hello");
    // Outside the templates folder, though a name could point at it.
    let server = Running::start(templates.path(), &["--max-request-bytes", "1000"]);

    let cases = [
        ("not json".to_owned(), 400, "bad_request"),
        (
            r#"{"template":"plain","format":"png"}"#.to_owned(),
            400,
            "format",
        ),
        (
            r#"{"template":"plain","version":"9"}"#.to_owned(),
            404,
            "version",
        ),
        (request("missing", "{}"), 404, "unknown_template"),
        (request("../gst-invoice", "{}"), 404, "unknown_template"),
        (request("gst-invoice", "{}"), 400, "invoice"),
        (request("gst-invoice", "[1]"), 400, "JSON object"),
        (request("plain", r#"{"a":1}"#), 400, "reads no data"),
        (request("broken", "{}"), 422, "report.typ:1:"),
        (request("plain", &"9".repeat(2000)), 413, "too_large"),
    ];
    for (body, expected, says) in cases {
        let (status, answer) = server.refused(&body);
        assert_eq!(status, expected, "{body}: {answer}");
        assert!(answer.contains(says), "{body}: {answer}");
    }
}

#[test]
fn a_render_that_takes_too_long_is_stopped() {
    let templates = tempfile::tempdir().unwrap();
    simple(
        &templates.path().join("endless"),
        "#{ for i in range(100000) { for j in range(100000) { let x = calc.sqrt(i * j) } } }",
    );
    simple(&templates.path().join("plain"), "Hello");
    let server = Running::start(
        templates.path(),
        &["--workers", "1", "--timeout-seconds", "2"],
    );

    let (status, answer) = server.refused(&request("endless", "{}"));
    assert_eq!(status, 504, "{answer}");
    // A new worker takes the next one.
    assert_eq!(server.post(&request("plain", "{}")).0, 200);
}

#[test]
fn a_running_server_follows_what_is_published() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("note");
    let server = Running::serve(root.path(), &["--workers", "1"]);
    let active = r#"{"template":"note"}"#;
    let publish = |text: &str, version: &str, draft: &[&str]| {
        simple(&source, text);
        let mut words = vec!["publish", "note", "--version", version];
        words.extend(draft);
        template(root.path(), &words);
    };
    assert_eq!(server.post(active).0, 404);

    publish("First", "1.0.0", &[]);
    let (_, first) = server.post(active);
    publish("Second, longer than the first", "2.0.0", &[]);
    let (_, second) = server.post(active);
    assert_ne!(first, second);
    // An earlier version is still there by its number.
    let (status, asked) = server.post(r#"{"template":"note","version":"1.0.0"}"#);
    assert_eq!((status, &asked), (200, &first));

    publish("A draft", "3.0.0", &["--draft"]);
    assert_eq!(server.post(active).1, second);
    assert_eq!(
        server.post(r#"{"template":"note","version":"3.0.0"}"#).0,
        200
    );

    template(root.path(), &["rollback", "note"]);
    assert_eq!(server.post(active).1, first);
}

#[test]
fn a_published_template_has_no_sample_data() {
    let root = tempfile::tempdir().unwrap();
    invoice(&root.path().join("gst-invoice"));
    template(root.path(), &["publish", "gst-invoice", "--version", "1"]);
    let files = std::fs::read_dir(root.path().join("data/files")).unwrap();
    let stored = files.into_iter().next().unwrap().unwrap().path();
    assert!(stored.join("report.typ").is_file());
    assert!(!stored.join("report.data.json").exists());
}

#[test]
fn nothing_is_rendered_without_a_key_in_force() {
    let root = tempfile::tempdir().unwrap();
    simple(&root.path().join("note"), "Hello");
    template(root.path(), &["publish", "note", "--version", "1"]);
    let server = Running::serve(root.path(), &["--workers", "1"]);
    let body = r#"{"template":"note"}"#;
    let bearer = |key: &str| format!("Authorization: Bearer {key}\r\n");

    assert_eq!(server.send("", body).0, 401);
    assert_eq!(server.send(&bearer("ts_00000000_wrong"), body).0, 401);
    // A template that is not there is not told apart from one that is.
    assert_eq!(server.send("", r#"{"template":"missing"}"#).0, 401);
    let publisher = key(root.path(), &["create", "--publish"]);
    assert_eq!(server.send(&bearer(&publisher), body).0, 200);

    let id = server.key.split('_').nth(1).unwrap();
    key(root.path(), &["revoke", id]);
    assert_eq!(server.post(body).0, 401);
    assert!(!key(root.path(), &["list"]).contains(&server.key));
}

/// Needs `TYPESMITH_TEST_POSTGRES`, and does nothing without it.
#[test]
fn a_report_with_queries_renders_as_the_same_data_sent() {
    let Ok(url) = std::env::var("TYPESMITH_TEST_POSTGRES") else {
        println!("skipped: TYPESMITH_TEST_POSTGRES is not set");
        return;
    };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    runtime.block_on(async {
        let (client, connection) = tokio_postgres::connect(&url, tokio_postgres::NoTls)
            .await
            .unwrap();
        tokio::spawn(connection);
        client
            .batch_execute(
                "drop schema if exists ts_render cascade;
                 create schema ts_render;
                 create table ts_render.document (number text, body json);",
            )
            .await
            .unwrap();
        client
            .execute(
                "insert into ts_render.document values ('INV-2026-0001', $1::text::json)",
                &[&GST_INVOICE_DATA],
            )
            .await
            .unwrap();
    });

    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("gst-invoice");
    invoice(&source);
    std::fs::create_dir(source.join("queries")).unwrap();
    let mut manifest = "connection = \"billing\"\n[params]\n\
        number = { type = \"text\", required = true }\n[queries]\n"
        .to_owned();
    let part = |name: &str, columns: &str| {
        format!(
            "select p.* from ts_render.document d, \
             json_to_record(d.body->'{name}') as p({columns}) where d.number = :number"
        )
    };
    let queries = [
        (
            "seller",
            "one",
            part(
                "seller",
                "name text, address text, gstin text, state text, upi text",
            ),
        ),
        (
            "buyer",
            "one",
            part("buyer", "name text, address text, gstin text, state text"),
        ),
        (
            "invoice",
            "one",
            part("invoice", "number text, date date, due date"),
        ),
        (
            "items",
            "many",
            "select p.* from ts_render.document d, json_to_recordset(d.body->'items') \
             as p(name text, hsn text, qty int, rate numeric, gst int) where d.number = :number"
                .to_owned(),
        ),
    ];
    for (name, rows, sql) in queries {
        manifest.push_str(&format!(
            "{name} = {{ file = \"queries/{name}.sql\", rows = \"{rows}\" }}\n"
        ));
        std::fs::write(source.join(format!("queries/{name}.sql")), sql).unwrap();
    }
    std::fs::write(source.join("report.toml"), manifest).unwrap();
    std::fs::write(
        root.path().join("config.toml"),
        format!("[connections.billing]\nurl = \"{url}\"\n"),
    )
    .unwrap();
    template(root.path(), &["publish", "gst-invoice", "--version", "1"]);
    let server = Running::serve(root.path(), &["--workers", "1"]);

    let asked = r#"{"template":"gst-invoice","params":{"number":"INV-2026-0001"}}"#;
    let (status, queried) = server.post(asked);
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&queried));
    let (_, sent) = server.post(&request("gst-invoice", GST_INVOICE_DATA));
    assert_eq!(queried, sent);

    let publisher = key(root.path(), &["create", "--publish"]);
    let path = "/api/v1/templates/gst-invoice/versions/1/data";
    let params = br#"{"params":{"number":"INV-2026-0001"}}"#;
    assert_eq!(server.request("POST", path, &server.key, params).0, 403);
    let (status, data) = server.request("POST", path, &publisher, params);
    let data = String::from_utf8_lossy(&data);
    assert_eq!(status, 200, "{data}");
    assert!(data.contains("Sample Traders"), "{data}");

    let missing = asked.replace("0001", "9999");
    assert_eq!(server.post(&missing).0, 404);
    let (status, answer) = server.refused(r#"{"template":"gst-invoice"}"#);
    assert_eq!(status, 400, "{answer}");
    let both = r#"{"template":"gst-invoice","params":{},"data":{}}"#;
    assert_eq!(server.post(both).0, 400);

    let params = root.path().join("params.json");
    std::fs::write(&params, r#"{"number":"INV-2026-0001"}"#).unwrap();
    let status = Command::new(PROGRAM)
        .args([
            "render",
            "gst-invoice",
            "--params",
            "params.json",
            "-o",
            "a.pdf",
        ])
        .current_dir(root.path())
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(std::fs::read(root.path().join("a.pdf")).unwrap(), queried);
}

impl Running {
    /// A request with a key and a body of bytes.
    fn request(&self, method: &str, path: &str, key: &str, body: &[u8]) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        let head = format!(
            "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
             Authorization: Bearer {key}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        stream.write_all(head.as_bytes()).unwrap();
        let _ = stream.write_all(body);
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let end = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&answer[..end]);
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, answer[end + 4..].to_vec())
    }
}

#[test]
fn what_studio_gathers_can_be_published_and_rendered() {
    let studio = tempfile::tempdir().unwrap();
    invoice(studio.path());
    let text = std::fs::read_to_string(studio.path().join("report.typ")).unwrap();
    let mut renderer = Renderer::new();
    renderer.set_root(Some(studio.path().to_owned()));
    let packed = typesmith_engine::zip(&renderer.bundle(&text).unwrap().files).unwrap();

    let root = tempfile::tempdir().unwrap();
    let server = Running::serve(root.path(), &["--workers", "1"]);
    let publisher = key(root.path(), &["create", "--publish"]);
    let path = "/api/v1/templates/gst-invoice/versions/1.0.0";

    let (status, _) = server.request("POST", path, &server.key, &packed);
    assert_eq!(status, 403);
    let (status, answer) = server.request("POST", path, &publisher, &packed);
    let answer = String::from_utf8_lossy(&answer);
    assert_eq!(status, 200, "{answer}");
    // Names from the template, and no value from the sample.
    assert!(answer.contains("\"seller\""), "{answer}");
    assert!(!answer.contains("Sample Traders"), "{answer}");
    assert_eq!(server.request("POST", path, &publisher, &packed).0, 400);
    assert_eq!(
        server.request("POST", path, &publisher, b"not a zip").0,
        400
    );
    let (status, _) = server.request("GET", &format!("{path}/example"), &publisher, b"");
    assert_eq!(status, 200);
    assert!(answer.contains("\"state\":\"pending\""), "{answer}");
    let left = std::fs::read_dir(root.path().join("data/uploads")).unwrap();
    assert_eq!(left.count(), 0);

    // Nothing is rendered until it is approved.
    let body = request("gst-invoice", GST_INVOICE_DATA);
    assert_eq!(server.post(&body).0, 404);
    let approver = key(root.path(), &["create", "--approve"]);
    let approve = "/api/v1/admin/templates/gst-invoice/approve";
    let (status, _) = server.ask("POST", approve, &approver, r#"{"version":"1.0.0"}"#);
    assert_eq!(status, 200);
    let (status, pdf) = server.post(&body);
    assert_eq!(status, 200);
    assert!(pdf.starts_with(b"%PDF"));
}

#[test]
fn renders_from_the_command_line() {
    let folder = tempfile::tempdir().unwrap();
    invoice(folder.path());
    let output = folder.path().join("invoice.pdf");
    let status = Command::new(PROGRAM)
        .arg("render")
        .arg(folder.path())
        .arg("--data")
        .arg(folder.path().join("report.data.json"))
        .arg("-o")
        .arg(&output)
        .status()
        .unwrap();
    assert!(status.success());
    assert!(std::fs::read(output).unwrap().starts_with(b"%PDF"));
}

impl Running {
    fn submit(&self, body: &str) -> String {
        let (status, answer) = self.request("POST", "/api/v1/jobs", &self.key, body.as_bytes());
        let answer = String::from_utf8_lossy(&answer);
        assert_eq!(status, 202, "{answer}");
        field(&answer, "id")
    }

    fn job(&self, id: &str) -> String {
        let (status, answer) = self.request("GET", &format!("/api/v1/jobs/{id}"), &self.key, b"");
        assert_eq!(status, 200);
        String::from_utf8(answer).unwrap()
    }

    /// Waits for a job to finish one way or another.
    fn finished(&self, id: &str) -> String {
        let started = Instant::now();
        loop {
            let job = self.job(id);
            if !["queued", "running"].contains(&field(&job, "status").as_str()) {
                return job;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "{job}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}

fn field(json: &str, name: &str) -> String {
    let value: serde_json::Value = serde_json::from_str(json).unwrap();
    match &value[name] {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[test]
fn a_job_gives_the_same_pdf_as_a_render() {
    let templates = tempfile::tempdir().unwrap();
    invoice(&templates.path().join("gst-invoice"));
    simple(&templates.path().join("broken"), "#nothing");
    let server = Running::start(templates.path(), &["--workers", "1"]);
    let body = request("gst-invoice", GST_INVOICE_DATA);

    let id = server.submit(&body);
    assert_eq!(field(&server.finished(&id), "status"), "done");
    let (status, pdf) = server.request("GET", &format!("/api/v1/jobs/{id}/pdf"), &server.key, b"");
    assert_eq!(status, 200);
    assert_eq!(pdf, server.post(&body).1);

    // Another render key is told nothing of it; a publish key is.
    let other = key(templates.path(), &["create"]);
    let path = format!("/api/v1/jobs/{id}");
    assert_eq!(server.request("GET", &path, &other, b"").0, 404);
    let (_, list) = server.request("GET", "/api/v1/jobs", &other, b"");
    assert_eq!(String::from_utf8(list).unwrap(), r#"{"jobs":[]}"#);
    let publisher = key(templates.path(), &["create", "--publish"]);
    assert_eq!(server.request("GET", &path, &publisher, b"").0, 200);

    // A broken template fails at once, and again when asked to retry.
    let id = server.submit(r#"{"template":"broken"}"#);
    let job = server.finished(&id);
    assert_eq!(
        (
            field(&job, "status").as_str(),
            field(&job, "attempts").as_str()
        ),
        ("failed", "1"),
        "{job}"
    );
    assert!(job.contains("template_error"), "{job}");
    let path = format!("/api/v1/jobs/{id}");
    assert_eq!(
        server
            .request("GET", &format!("{path}/pdf"), &server.key, b"")
            .0,
        409
    );
    assert_eq!(
        server
            .request("POST", &format!("{path}/cancel"), &server.key, b"")
            .0,
        409
    );
    assert_eq!(
        server
            .request("POST", &format!("{path}/retry"), &server.key, b"")
            .0,
        200
    );
    assert_eq!(field(&server.finished(&id), "status"), "failed");

    let refused = br#"{"template":"gst-invoice","params":{}}"#;
    assert_eq!(
        server
            .request("POST", "/api/v1/jobs", &server.key, refused)
            .0,
        400
    );
    assert_eq!(
        server.request("POST", "/api/v1/jobs", "wrong", refused).0,
        401
    );
}

#[test]
fn no_accepted_job_is_lost_when_the_server_is_killed() {
    let templates = tempfile::tempdir().unwrap();
    simple(
        &templates.path().join("long"),
        "#for i in range(4000) [Line #i \\ ]",
    );
    let server = Running::start(templates.path(), &["--workers", "1"]);
    let ids: Vec<String> = (0..6)
        .map(|_| server.submit(r#"{"template":"long"}"#))
        .collect();
    let old = server.key.clone();
    let unfinished = ids
        .iter()
        .filter(|id| field(&server.job(id), "status") != "done")
        .count();
    assert!(
        unfinished > 0,
        "the jobs were done before the server was killed"
    );
    drop(server);

    let mut server = Running::serve(templates.path(), &["--workers", "2"]);
    server.key = old;
    for id in ids {
        let job = server.finished(&id);
        assert_eq!(field(&job, "status"), "done", "{job}");
        assert_eq!(field(&job, "attempts"), "1", "{job}");
    }
}

#[test]
fn a_passing_fault_is_tried_three_times() {
    let templates = tempfile::tempdir().unwrap();
    let report = templates.path().join("report");
    simple(&report, "Hello");
    std::fs::write(
        report.join("report.toml"),
        "connection = \"gone\"\n[queries]\nq = { file = \"q.sql\", rows = \"many\" }",
    )
    .unwrap();
    std::fs::write(report.join("q.sql"), "select 1 as a").unwrap();
    // Nothing listens on port 1.
    std::fs::write(
        templates.path().join("config.toml"),
        "job_retry_seconds = 1\n[connections.gone]\nurl = \"postgres://reader@127.0.0.1:1/none\"",
    )
    .unwrap();
    template(templates.path(), &["publish", "report", "--version", "1"]);
    let server = Running::serve(templates.path(), &[]);

    let id = server.submit(r#"{"template":"report"}"#);
    let job = server.finished(&id);
    assert_eq!(
        (
            field(&job, "status").as_str(),
            field(&job, "attempts").as_str()
        ),
        ("failed", "3"),
        "{job}"
    );
    assert!(job.contains("\"database\""), "{job}");
}

#[test]
fn metrics_count_renders_and_jobs_for_a_publish_key() {
    let templates = tempfile::tempdir().unwrap();
    simple(&templates.path().join("plain"), "Hello");
    let server = Running::start(templates.path(), &["--workers", "2"]);
    assert_eq!(server.post(r#"{"template":"plain"}"#).0, 200);
    server.finished(&server.submit(r#"{"template":"plain"}"#));

    assert_eq!(server.request("GET", "/metrics", &server.key, b"").0, 403);
    let publisher = key(templates.path(), &["create", "--publish"]);
    let (status, text) = server.request("GET", "/metrics", &publisher, b"");
    let text = String::from_utf8(text).unwrap();
    assert_eq!(status, 200, "{text}");
    for line in [
        "typesmith_renders_total{status=\"200\"} 1",
        "typesmith_job_attempts_total{outcome=\"done\"} 1",
        "typesmith_render_seconds_count 2",
        "typesmith_jobs{status=\"done\"} 1",
        "typesmith_workers 2",
    ] {
        assert!(text.lines().any(|l| l == line), "{line}\n{text}");
    }
}

type Objects = Arc<Mutex<HashMap<String, Vec<u8>>>>;

/// Enough of S3 to keep, give and remove objects. It does not check who asks.
fn stand_in_bucket() -> (String, Objects) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    let objects = Arc::new(Mutex::new(HashMap::new()));
    let kept = objects.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let objects = kept.clone();
            std::thread::spawn(move || answer(stream.unwrap(), &objects));
        }
    });
    (address, objects)
}

fn answer(stream: TcpStream, objects: &Mutex<HashMap<String, Vec<u8>>>) {
    let mut input = BufReader::new(stream);
    loop {
        let mut line = String::new();
        if input.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        let mut words = line.split(' ');
        let method = words.next().unwrap().to_owned();
        let path = words.next().unwrap().to_owned();
        let mut length = 0;
        loop {
            let mut header = String::new();
            input.read_line(&mut header).unwrap();
            if header.trim().is_empty() {
                break;
            }
            let (name, value) = header.split_once(':').unwrap();
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        input.read_exact(&mut body).unwrap();
        let mut objects = objects.lock().unwrap();
        let (status, sent) = match method.as_str() {
            "PUT" => {
                objects.insert(path, body);
                ("200 OK", Vec::new())
            }
            "GET" => match objects.get(&path) {
                Some(found) => ("200 OK", found.clone()),
                None => ("404 Not Found", Vec::new()),
            },
            // Removing several at once, which is how one is removed too.
            "POST" if path.ends_with("?delete") => {
                let asked = String::from_utf8(body).unwrap();
                let bucket = path.trim_end_matches("?delete");
                let mut removed = String::new();
                for part in asked.split("<Key>").skip(1) {
                    let key = part.split("</Key>").next().unwrap();
                    objects.remove(&format!("{bucket}/{key}"));
                    removed.push_str(&format!("<Deleted><Key>{key}</Key></Deleted>"));
                }
                let result = format!("<DeleteResult>{removed}</DeleteResult>");
                ("200 OK", result.into_bytes())
            }
            _ => {
                objects.remove(&path);
                ("204 No Content", Vec::new())
            }
        };
        let head = format!(
            "HTTP/1.1 {status}\r\nETag: \"x\"\r\nLast-Modified: Mon, 01 Jan 2024 00:00:00 GMT\r\n\
             Content-Length: {}\r\n\r\n",
            sent.len()
        );
        let output = input.get_mut();
        output.write_all(head.as_bytes()).unwrap();
        output.write_all(&sent).unwrap();
    }
}

/// Against the stand-in above, or a server with a bucket called `typesmith` at
/// `TYPESMITH_TEST_S3`, with its keys in the usual `AWS_` variables.
#[test]
fn job_pdfs_can_be_kept_in_a_bucket() {
    let real = std::env::var("TYPESMITH_TEST_S3").ok();
    let (endpoint, objects) = match &real {
        Some(endpoint) => (endpoint.clone(), None),
        None => {
            let (endpoint, objects) = stand_in_bucket();
            (endpoint, Some(objects))
        }
    };
    let templates = tempfile::tempdir().unwrap();
    simple(&templates.path().join("plain"), "Hello");
    template(templates.path(), &["publish", "plain", "--version", "1"]);
    std::fs::write(
        templates.path().join("config.toml"),
        format!("[s3]\nbucket = \"typesmith\"\nendpoint = \"{endpoint}\""),
    )
    .unwrap();
    // Keys for the stand-in, which takes any.
    let keys: &[(&str, &str)] = match real {
        Some(_) => &[],
        None => &[
            ("AWS_ACCESS_KEY_ID", "test"),
            ("AWS_SECRET_ACCESS_KEY", "test"),
        ],
    };
    let server = Running::serve_with(templates.path(), &["--workers", "1"], keys);
    let id = server.submit(r#"{"template":"plain"}"#);
    assert_eq!(field(&server.finished(&id), "status"), "done");
    let path = format!("/api/v1/jobs/{id}/pdf");
    let (status, pdf) = server.request("GET", &path, &server.key, b"");
    assert_eq!(status, 200);
    assert!(pdf.starts_with(b"%PDF"));
    if let Some(objects) = objects {
        let objects = objects.lock().unwrap();
        let name = format!("/typesmith/jobs/{id}.pdf");
        // The probe made at the start is gone.
        assert_eq!(objects.keys().collect::<Vec<_>>(), [&name]);
        assert_eq!(objects[&name], pdf);
    }
    let local = templates.path().join("data/jobs");
    assert!(!local.exists(), "the PDF was kept on disk");
}

#[test]
fn a_backup_taken_from_a_running_server_serves_again() {
    let templates = tempfile::tempdir().unwrap();
    simple(&templates.path().join("plain"), "Hello");
    let server = Running::start(templates.path(), &["--workers", "1"]);
    let command = |words: &[&str]| {
        Command::new(PROGRAM)
            .args(words)
            .current_dir(templates.path())
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success()
    };
    assert!(command(&["backup", "all.zip", "--data-dir", "data"]));
    let restored = tempfile::tempdir().unwrap();
    let data = restored.path().join("data");
    let zip = templates.path().join("all.zip");
    assert!(command(&[
        "restore",
        zip.to_str().unwrap(),
        "--data-dir",
        data.to_str().unwrap(),
    ]));
    let mut again = Running::serve(restored.path(), &[]);
    // The keys came back with the rest.
    again.key = server.key.clone();
    assert_eq!(again.post(r#"{"template":"plain"}"#).0, 200);
}

impl Running {
    /// A request whose answer is JSON.
    fn ask(&self, method: &str, path: &str, key: &str, body: &str) -> (u16, serde_json::Value) {
        let (status, answer) = self.request(method, path, key, body.as_bytes());
        let answer = serde_json::from_slice(&answer).unwrap_or_default();
        (status, answer)
    }
}

#[test]
fn a_published_version_waits_to_be_approved() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("plain");
    simple(&folder, "One");
    template(root.path(), &["publish", "plain", "--version", "1"]);
    let server = Running::serve(root.path(), &[]);
    let writer = key(root.path(), &["create", "--write"]);
    let approver = key(root.path(), &["create", "--approve"]);
    let admin = key(root.path(), &["create", "--admin"]);
    let at = "/api/v1/admin";
    let plain = format!("{at}/templates/plain");

    let publish = |version: &str| {
        let packed =
            typesmith_engine::zip(&[("report.typ".to_owned(), version.as_bytes().to_vec())])
                .unwrap();
        let path = format!("/api/v1/templates/plain/versions/{version}");
        let (status, answer) = server.request("POST", &path, &writer, &packed);
        let answer = String::from_utf8_lossy(&answer).into_owned();
        assert_eq!(status, 200, "{answer}");
        answer
    };
    let render = |version: &str| {
        let body = format!(r#"{{"template":"plain"{version}}}"#);
        server
            .request("POST", "/api/v1/render", &server.key, body.as_bytes())
            .0
    };
    let act = |action: &str, key: &str, body: &str| {
        server.ask("POST", &format!("{plain}/{action}"), key, body)
    };

    assert!(publish("2").contains("\"state\":\"pending\""));
    // The one in use goes on rendering, and the new one is not rendered.
    assert_eq!(render(""), 200);
    assert_eq!(render(r#","version":"2""#), 409);
    let job = br#"{"template":"plain","version":"2"}"#;
    assert_eq!(
        server.request("POST", "/api/v1/jobs", &server.key, job).0,
        409
    );
    let two = r#"{"version":"2"}"#;
    assert_eq!(act("activate", &approver, two).0, 400);
    let (_, waiting) = server.ask("GET", &format!("{at}/pending"), &approver, "");
    assert_eq!(waiting["pending"][0]["version"], "2", "{waiting}");

    // Writing is not approving, and approving is not managing the server.
    for action in ["approve", "preview", "activate", "rollback"] {
        assert_eq!(act(action, &writer, two).0, 403, "{action}");
    }
    for path in ["keys", "settings", "auto-approve"] {
        let asked = server.ask("GET", &format!("{at}/{path}"), &approver, "");
        assert_eq!(asked.0, 403, "{path}");
    }
    let preview = format!("{plain}/preview");
    let (status, pdf) = server.request("POST", &preview, &approver, two.as_bytes());
    assert_eq!(status, 200);
    assert!(pdf.starts_with(b"%PDF"));

    let (status, history) = act("approve", &approver, two);
    assert_eq!(status, 200, "{history}");
    assert_eq!(history["versions"][0]["active"], true, "{history}");
    let by = approver.split('_').nth(1).unwrap();
    assert!(history.to_string().contains(by), "{history}");
    assert_eq!(act("approve", &approver, two).0, 400);
    // Any approved version can be gone back to.
    assert_eq!(act("activate", &approver, r#"{"version":"1"}"#).0, 200);

    publish("3");
    let no_reason = r#"{"version":"3","reason":" "}"#;
    assert_eq!(act("reject", &approver, no_reason).0, 400);
    let why = r#"{"version":"3","reason":"Wrong total"}"#;
    let (status, history) = act("reject", &approver, why);
    assert_eq!(status, 200);
    assert_eq!(history["versions"][0]["state"], "rejected", "{history}");
    assert!(history.to_string().contains("Wrong total"), "{history}");
    assert_eq!(render(r#","version":"3""#), 409);
    assert_eq!(act("activate", &approver, r#"{"version":"3"}"#).0, 400);

    // Auto-approve: the server's setting, and a report's own before it.
    let set = |body: &str| server.ask("PUT", &format!("{at}/auto-approve"), &admin, body);
    assert_eq!(set(r#"{"enabled":true}"#).0, 200);
    assert!(publish("4").contains("\"state\":\"approved\""));
    assert_eq!(set(r#"{"template":"plain","enabled":false}"#).0, 200);
    assert!(publish("5").contains("\"state\":\"pending\""));
    let (status, now) = set(r#"{"template":"plain","enabled":null}"#);
    assert_eq!(status, 200);
    assert_eq!(now["server"], true, "{now}");
    assert!(publish("6").contains("\"state\":\"approved\""));
}

/// Runs `user create` with the password on standard input.
fn user(root: &Path, name: &str, role: &str, password: &str) -> bool {
    let mut child = Command::new(PROGRAM)
        .args(["user", "create", name, "--role", role, "--data-dir", "data"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{password}").unwrap();
    child.wait().unwrap().success()
}

#[test]
fn a_user_signs_in_and_does_what_their_role_allows() {
    let root = tempfile::tempdir().unwrap();
    simple(&root.path().join("plain"), "One");
    template(root.path(), &["publish", "plain", "--version", "1"]);
    let server = Running::serve(root.path(), &[]);
    assert!(user(root.path(), "root", "admin", "a long password"));
    assert!(!user(root.path(), "root", "admin", "a long password"));
    assert!(!user(root.path(), "brief", "viewer", "short"));

    let sign_in = |name: &str, password: &str| {
        let body = format!(r#"{{"user":"{name}","password":"{password}"}}"#);
        server.ask("POST", "/api/v1/session", "", &body)
    };
    let token = |name: &str, password: &str| {
        let (status, answer) = sign_in(name, password);
        assert_eq!(status, 200, "{answer}");
        answer["token"].as_str().unwrap().to_owned()
    };
    let admin = token("root", "a long password");
    let status = |method: &str, path: &str, token: &str, body: &str| {
        server
            .ask(method, &format!("/api/v1/{path}"), token, body)
            .0
    };

    let add = |name: &str, role: &str| {
        let body = format!(r#"{{"name":"{name}","role":"{role}","password":"{name} password"}}"#);
        status("POST", "admin/users", &admin, &body)
    };
    for role in ["viewer", "publisher", "approver"] {
        assert_eq!(add(role, role), 201, "{role}");
    }
    // Admins are made and changed only on the server's machine.
    assert_eq!(add("other", "admin"), 403);
    let promote = r#"{"role":"admin"}"#;
    assert_eq!(status("PATCH", "admin/users/viewer", &admin, promote), 403);
    let off = r#"{"disabled":true}"#;
    assert_eq!(status("PATCH", "admin/users/root", &admin, off), 403);

    let viewer = token("viewer", "viewer password");
    let publisher = token("publisher", "publisher password");
    let approver = token("approver", "approver password");
    let render = r#"{"template":"plain"}"#;
    assert_eq!(
        server
            .request("POST", "/api/v1/render", &viewer, render.as_bytes())
            .0,
        200
    );
    assert_eq!(status("GET", "admin/templates", &viewer, ""), 200);
    for other in [&viewer, &publisher] {
        assert_eq!(status("GET", "admin/pending", other, ""), 403);
    }
    for other in [&viewer, &publisher, &approver] {
        assert_eq!(status("GET", "admin/users", other, ""), 403);
    }

    // What is published waits, and the history says who did what.
    let packed = typesmith_engine::zip(&[("report.typ".to_owned(), b"Two".to_vec())]).unwrap();
    let path = "/api/v1/templates/plain/versions/2";
    assert_eq!(server.request("POST", path, &viewer, &packed).0, 403);
    assert_eq!(server.request("POST", path, &publisher, &packed).0, 200);
    let two = r#"{"version":"2"}"#;
    let approve = "admin/templates/plain/approve";
    assert_eq!(status("POST", approve, &publisher, two), 403);
    let (code, history) = server.ask("POST", &format!("/api/v1/{approve}"), &approver, two);
    assert_eq!(code, 200, "{history}");
    let history = history.to_string();
    assert!(history.contains("user:publisher"), "{history}");
    assert!(history.contains("user:approver"), "{history}");

    // One's own password: the other sign-ins end.
    let again = token("viewer", "viewer password");
    let own = "session/password";
    let wrong = r#"{"old":"not it","new":"a newer password"}"#;
    assert_eq!(status("POST", own, &viewer, wrong), 400);
    let right = r#"{"old":"viewer password","new":"a newer password"}"#;
    assert_eq!(status("POST", own, &viewer, right), 200);
    assert_eq!(status("GET", "session", &viewer, ""), 200);
    assert_eq!(status("GET", "session", &again, ""), 401);
    assert_eq!(sign_in("viewer", "viewer password").0, 401);

    assert_eq!(status("DELETE", "session", &viewer, ""), 200);
    assert_eq!(status("GET", "session", &viewer, ""), 401);
    assert_eq!(status("PATCH", "admin/users/approver", &admin, off), 200);
    assert_eq!(status("GET", "session", &approver, ""), 401);
    assert_eq!(sign_in("approver", "approver password").0, 401);

    // Five wrong passwords, and even the right one waits.
    for _ in 0..5 {
        assert_eq!(sign_in("publisher", "a guess").0, 401);
    }
    assert_eq!(sign_in("publisher", "publisher password").0, 429);
    assert_eq!(sign_in("root", "a long password").0, 200);
    assert_eq!(sign_in("nobody", "a guess").0, 401);
}

#[test]
fn only_an_admin_key_manages_templates_and_keys() {
    let templates = tempfile::tempdir().unwrap();
    let folder = templates.path().join("plain");
    simple(&folder, "One");
    let server = Running::start(templates.path(), &[]);
    simple(&folder, "Two");
    template(templates.path(), &["publish", "plain", "--version", "2"]);
    let publisher = key(templates.path(), &["create", "--publish"]);
    let admin = key(templates.path(), &["create", "--admin"]);
    let at = "/api/v1/admin";

    for other in [&server.key, &publisher] {
        for path in ["status", "keys", "settings"] {
            let asked = server.ask("GET", &format!("{at}/{path}"), other, "");
            assert_eq!(asked.0, 403, "{path}");
        }
        // Reading includes seeing which reports there are.
        let listed = server.ask("GET", &format!("{at}/templates"), other, "");
        assert_eq!(listed.0, 200);
        let restart = server.ask("POST", &format!("{at}/restart"), other, "");
        assert_eq!(restart.0, 403);
    }
    assert_eq!(server.ask("GET", &format!("{at}/status"), "no", "").0, 401);

    let (_, listed) = server.ask("GET", &format!("{at}/templates"), &admin, "");
    assert_eq!(listed["templates"][0]["active"], "2", "{listed}");
    let plain = format!("{at}/templates/plain");
    let (status, _) = server.ask("POST", &format!("{plain}/rollback"), &admin, "");
    assert_eq!(status, 200);
    let tag = r#"{"version":"1","tag":"approved"}"#;
    let (status, history) = server.ask("POST", &format!("{plain}/tags"), &admin, tag);
    assert_eq!(status, 200);
    assert!(history.to_string().contains("approved"), "{history}");
    let back = r#"{"version":"2"}"#;
    let (status, _) = server.ask("POST", &format!("{plain}/activate"), &admin, back);
    assert_eq!(status, 200);
    let unknown = r#"{"version":"9"}"#;
    let refused = server.ask("POST", &format!("{plain}/activate"), &admin, unknown);
    assert_eq!(refused.0, 400);

    let new = r#"{"permissions":["read"],"name":"billing"}"#;
    let (status, made) = server.ask("POST", &format!("{at}/keys"), &admin, new);
    assert_eq!(status, 201, "{made}");
    let render = made["key"].as_str().unwrap().to_owned();
    let body = br#"{"template":"plain"}"#;
    let rendered = |key: &str| server.request("POST", "/api/v1/render", key, body).0;
    assert_eq!(rendered(&render), 200);
    assert_eq!(rendered(&admin), 200);
    let (_, listed) = server.ask("GET", &format!("{at}/keys"), &admin, "");
    assert!(listed.to_string().contains("billing"));
    assert!(!listed.to_string().contains(&render), "{listed}");
    let id = made["id"].as_str().unwrap();
    let revoke = format!("{at}/keys/{id}");
    assert_eq!(server.ask("DELETE", &revoke, &admin, "").0, 200);
    assert_eq!(rendered(&render), 401);
    // Not an admin key from here, nor the one in use taken away.
    let more = r#"{"permissions":["admin"]}"#;
    assert_eq!(
        server.ask("POST", &format!("{at}/keys"), &admin, more).0,
        400
    );
    let own = admin.split('_').nth(1).unwrap();
    let revoke = format!("{at}/keys/{own}");
    assert_eq!(server.ask("DELETE", &revoke, &admin, "").0, 409);
}

#[test]
fn limits_changed_over_http_take_effect_after_a_restart() {
    let root = tempfile::tempdir().unwrap();
    simple(&root.path().join("plain"), "Hello");
    template(root.path(), &["publish", "plain", "--version", "1"]);
    std::fs::write(root.path().join("config.toml"), "job_hours = 5").unwrap();
    let admin = key(root.path(), &["create", "--admin"]);
    // A port that stays the same across the restart.
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = free.local_addr().unwrap().to_string();
    drop(free);
    let server = Running::serve(
        root.path(),
        &["--listen", &address, "--max-pdf-bytes", "9000000"],
    );
    let path = "/api/v1/admin/settings";

    let (status, shown) = server.ask("GET", path, &admin, "");
    assert_eq!(status, 200, "{shown}");
    let limits = &shown["limits"];
    assert_eq!(limits["job_hours"]["source"], "file");
    assert_eq!(limits["max_pdf_bytes"]["source"], "option");
    assert_eq!(limits["timeout_seconds"]["source"], "default");

    for (change, expected) in [
        (r#"{"max_pdf_bytes":8000000}"#, 409),
        (r#"{"workers":0}"#, 400),
        (r#"{"listen":1}"#, 400),
        (r#"{"workers":"3"}"#, 400),
        // One wrong value, so neither is kept.
        (r#"{"workers":3,"job_attempts":1000}"#, 400),
    ] {
        assert_eq!(
            server.ask("PATCH", path, &admin, change).0,
            expected,
            "{change}"
        );
    }
    assert!(!root.path().join("data/settings.toml").exists());

    let change = r#"{"workers":3,"job_hours":48}"#;
    let (status, shown) = server.ask("PATCH", path, &admin, change);
    assert_eq!(status, 200, "{shown}");
    assert_eq!(shown["restart_needed"], true);
    assert_eq!(shown["limits"]["job_hours"]["value"], 5);
    assert_eq!(shown["limits"]["job_hours"]["after_restart"], 48);
    let file = std::fs::read_to_string(root.path().join("config.toml")).unwrap();
    assert_eq!(file, "job_hours = 5");

    let (status, _) = server.ask("POST", "/api/v1/admin/restart", &admin, "");
    assert_eq!(status, 202);
    let started = Instant::now();
    loop {
        // Until the new one is listening, the connection fails.
        std::thread::sleep(Duration::from_millis(100));
        if TcpStream::connect(&server.address).is_ok() {
            let (status, now) = server.ask("GET", "/api/v1/admin/status", &admin, "");
            if status == 200 && now["workers"] == 3 {
                assert_eq!(now["restart_needed"], false);
                break;
            }
        }
        assert!(started.elapsed() < Duration::from_secs(30));
    }
    assert_eq!(server.post(r#"{"template":"plain"}"#).0, 200);

    // Null gives the file's value back.
    let (_, shown) = server.ask("PATCH", path, &admin, r#"{"job_hours":null}"#);
    assert_eq!(shown["limits"]["job_hours"]["after_restart"], 5);
}

#[test]
fn the_admin_page_is_served_unless_turned_off() {
    let root = tempfile::tempdir().unwrap();
    let on = Running::serve(root.path(), &[]);
    for (path, holds) in [
        ("/admin", "admin.js"),
        ("/admin/admin.js", "sessionStorage"),
        ("/admin/admin.css", "color-scheme"),
    ] {
        // No key: the page holds nothing that is not in the program.
        let (status, body) = on.request("GET", path, "", b"");
        assert_eq!(status, 200, "{path}");
        assert!(String::from_utf8(body).unwrap().contains(holds), "{path}");
    }
    drop(on);
    std::fs::write(root.path().join("config.toml"), "admin_page = false").unwrap();
    let off = Running::serve(root.path(), &[]);
    assert_eq!(off.request("GET", "/admin", "", b"").0, 404);
    assert_eq!(off.request("GET", "/admin/admin.js", "", b"").0, 404);
}
