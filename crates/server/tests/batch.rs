//! Batches, asked of the built program over HTTP.

use std::io::{Cursor, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use typesmith_engine::{GST_INVOICE_DATA, gst_invoice};

const PROGRAM: &str = env!("CARGO_BIN_EXE_typesmith-server");

struct Running {
    child: Child,
    address: String,
    key: String,
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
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

impl Running {
    fn start(data: &Path) -> Self {
        let made = run(data, &["key", "create"]);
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
            .arg(data)
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let started = Instant::now();
        while TcpStream::connect(&address).is_err() {
            assert!(started.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(50));
        }
        Self {
            child,
            address,
            key,
        }
    }

    fn request(&self, method: &str, path: &str, body: &str) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\
             Authorization: Bearer {}\r\nContent-Type: application/json\r\n\
             Content-Length: {}\r\n\r\n{body}",
            self.key,
            body.len()
        )
        .unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        let split = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let head = String::from_utf8_lossy(&answer[..split]);
        let status = head.split_whitespace().nth(1).unwrap().parse().unwrap();
        (status, answer[split + 4..].to_vec())
    }

    fn ask(&self, method: &str, path: &str, body: &str) -> (u16, Value) {
        let (status, answer) = self.request(method, path, body);
        (status, serde_json::from_slice(&answer).unwrap_or_default())
    }

    /// Sends a batch and waits for it to end.
    fn batch(&self, body: &Value) -> Value {
        let (status, accepted) = self.ask("POST", "/api/v1/batches", &body.to_string());
        assert_eq!(status, 202, "{accepted}");
        self.ended(accepted["id"].as_str().unwrap())
    }

    fn ended(&self, id: &str) -> Value {
        let started = Instant::now();
        loop {
            let (status, batch) = self.ask("GET", &format!("/api/v1/batches/{id}"), "");
            assert_eq!(status, 200);
            if batch["status"] != "running" {
                return batch;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "{batch}");
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn output(&self, batch: &Value) -> Vec<u8> {
        let id = batch["id"].as_str().unwrap();
        let (status, bytes) = self.request("GET", &format!("/api/v1/batches/{id}/output"), "");
        assert_eq!(status, 200);
        bytes
    }
}

fn names(zipped: Vec<u8>) -> Vec<String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(zipped)).unwrap();
    (0..zip.len())
        .map(|i| zip.by_index(i).unwrap().name().to_owned())
        .collect()
}

fn pages(pdf: &[u8]) -> usize {
    lopdf::Document::load_mem(pdf).unwrap().get_pages().len()
}

/// The invoice, published as `invoice`, with more files if given.
fn publish(data: &Path, files: &[(&str, &str)]) {
    let source = tempfile::tempdir().unwrap();
    let folder = source.path().join("invoice");
    std::fs::create_dir_all(&folder).unwrap();
    let text = gst_invoice("report.data.json").unwrap();
    std::fs::write(folder.join("report.typ"), text).unwrap();
    for (name, text) in files {
        std::fs::write(folder.join(name), text).unwrap();
    }
    run(
        data,
        &[
            "template",
            "publish",
            folder.to_str().unwrap(),
            "--version",
            "1",
        ],
    );
}

#[test]
fn a_batch_gives_a_zip_or_one_pdf_and_says_which_record_failed() {
    let data = tempfile::tempdir().unwrap();
    publish(data.path(), &[]);
    let server = Running::start(data.path());
    let invoice: Value = serde_json::from_str(GST_INVOICE_DATA).unwrap();
    let records = json!([
        { "name": "first", "data": invoice },
        { "name": "bad", "data": [1] },
        { "data": invoice },
    ]);

    let batch = server.batch(&json!({ "template": "invoice", "records": records }));
    assert_eq!(
        (&batch["status"], &batch["total"], &batch["done"]),
        (&json!("done"), &json!(3), &json!(2)),
        "{batch}"
    );
    assert_eq!(batch["errors"][0]["record"], 2);
    assert_eq!(batch["errors"][0]["name"], "bad");
    assert_eq!(
        names(server.output(&batch)),
        ["first.pdf", "record-00003.pdf", "errors.json"]
    );

    let merged = server.batch(&json!({
        "template": "invoice", "output": "merged", "records": records
    }));
    let each = {
        let body = json!({ "template": "invoice", "data": invoice }).to_string();
        pages(&server.request("POST", "/api/v1/render", &body).1)
    };
    assert_eq!(pages(&server.output(&merged)), each * 2);

    // Nothing rendered, nothing to fetch.
    let none = server.batch(&json!({ "template": "invoice", "records": [{ "data": [1] }] }));
    assert_eq!(none["status"], "failed", "{none}");
    // Records of a batch are not listed with the jobs.
    assert_eq!(server.ask("GET", "/api/v1/jobs", "").1["jobs"], json!([]));
    let (status, _) = server.ask("POST", "/api/v1/batches", r#"{"template":"invoice"}"#);
    assert_eq!(status, 400);
}

#[test]
fn a_report_lists_its_own_records() {
    let data = tempfile::tempdir().unwrap();
    let files = data.path().join("connection-files");
    std::fs::create_dir_all(&files).unwrap();
    rusqlite::Connection::open(files.join("shop.db"))
        .unwrap()
        .execute_batch(
            "create table invoices (number integer, month text);
             insert into invoices values (101, 'May'), (102, 'May'), (103, 'June');",
        )
        .unwrap();
    std::fs::write(
        data.path().join("connections.json"),
        r#"{"shop":{"type":"sqlite","path":"shop.db"}}"#,
    )
    .unwrap();
    let manifest = r#"connection = "shop"
[params]
month = { type = "text" }
number = { type = "text", required = true }
[queries.invoice]
file = "invoice.sql"
rows = "one"
[batch]
file = "batch.sql"
name = "number"
"#;
    publish(
        data.path(),
        &[
            ("report.toml", manifest),
            ("invoice.sql", "select :number as no"),
            (
                "batch.sql",
                "select number from invoices where month = :month order by number",
            ),
        ],
    );
    let server = Running::start(data.path());
    let batch = server.batch(&json!({ "template": "invoice", "params": { "month": "May" } }));
    assert_eq!(batch["done"], 2, "{batch}");
    assert_eq!(names(server.output(&batch)), ["101.pdf", "102.pdf"]);

    let body = r#"{"template":"invoice","params":{"month":"July"}}"#;
    let (status, answer) = server.ask("POST", "/api/v1/batches", body);
    assert_eq!(status, 404, "{answer}");
}
