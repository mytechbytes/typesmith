//! The built server, run as a person would run it.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::process::{Child, Command, Stdio};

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

struct Running {
    child: Child,
    address: String,
}

impl Running {
    fn start(templates: &Path, options: &[&str]) -> Self {
        let mut child = Command::new(PROGRAM)
            .args(["serve", "--listen", "127.0.0.1:0", "--templates"])
            .arg(templates)
            .args(options)
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let address = line.trim().rsplit("http://").next().unwrap().to_owned();
        // The log has to be read, or the server would stop when its pipe fills.
        std::thread::spawn(move || std::io::copy(&mut output, &mut std::io::sink()));
        Self { child, address }
    }

    fn post(&self, body: &str) -> (u16, Vec<u8>) {
        let mut stream = TcpStream::connect(&self.address).unwrap();
        let head = format!(
            "POST /api/v1/render HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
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
        (status, String::from_utf8(body).unwrap())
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
            r#"{"template":"plain","version":"1"}"#.to_owned(),
            400,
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
