//! Email and webhooks, sent by the built program to stand-ins on this machine.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use aws_lc_rs::hmac;
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_typesmith-server");
const SECRET: &str = "a secret for the test";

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

/// Speaks just enough SMTP to take mail, and hands each one on.
fn mail_server(listener: TcpListener, taken: Sender<String>) {
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut out = stream.unwrap();
            let taken = taken.clone();
            std::thread::spawn(move || {
                let mut lines = BufReader::new(out.try_clone().unwrap()).lines();
                let mut say = |text: &str| out.write_all(format!("{text}\r\n").as_bytes());
                say("220 test").unwrap();
                let mut to = String::new();
                while let Some(Ok(line)) = lines.next() {
                    let word = line.to_ascii_uppercase();
                    if word.starts_with("RCPT") {
                        to = line.clone();
                    }
                    if word == "DATA" {
                        say("354 go on").unwrap();
                        let mut mail = format!("{to}\n");
                        while let Some(Ok(line)) = lines.next() {
                            if line == "." {
                                break;
                            }
                            mail.push_str(&line);
                            mail.push('\n');
                        }
                        taken.send(mail).unwrap();
                        say("250 taken").unwrap();
                    } else if word == "QUIT" {
                        let _ = say("221 bye");
                        break;
                    } else {
                        say("250 ok").unwrap();
                    }
                }
            });
        }
    });
}

struct Hook {
    head: String,
    body: String,
}

fn hook_server(listener: TcpListener, taken: Sender<Hook>) {
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut lines = BufReader::new(stream.try_clone().unwrap());
            let mut head = String::new();
            let mut length = 0;
            loop {
                let mut line = String::new();
                if lines.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                let line = line.to_ascii_lowercase();
                if let Some(n) = line.strip_prefix("content-length:") {
                    length = n.trim().parse().unwrap();
                }
                head.push_str(&line);
            }
            let mut body = vec![0; length];
            lines.read_exact(&mut body).unwrap();
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
            let body = String::from_utf8(body).unwrap();
            taken.send(Hook { head, body }).unwrap();
        }
    });
}

fn request(
    address: &str,
    key: Option<&str>,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, Vec<u8>) {
    let mut stream = TcpStream::connect(address).unwrap();
    let key = key.map_or(String::new(), |key| {
        format!("Authorization: Bearer {key}\r\n")
    });
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n{key}\
         Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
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

fn next<T>(from: &Receiver<T>) -> T {
    from.recv_timeout(Duration::from_secs(30)).unwrap()
}

fn free() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap().to_string();
    (listener, address)
}

#[test]
fn what_is_made_is_mailed_and_webhooks_are_told() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("data");
    let template = folder.path().join("note");
    std::fs::create_dir_all(&template).unwrap();
    std::fs::write(template.join("report.typ"), "= A note\n").unwrap();
    run(
        &data,
        &[
            "template",
            "publish",
            template.to_str().unwrap(),
            "--version",
            "1",
        ],
    );
    // A report that lists its records, with an address for each.
    let files = data.join("connection-files");
    std::fs::create_dir_all(&files).unwrap();
    rusqlite::Connection::open(files.join("shop.db"))
        .unwrap()
        .execute_batch(
            "create table customers (code text, mail text);
             insert into customers values ('c1', 'c1@example.com');",
        )
        .unwrap();
    std::fs::write(
        data.join("connections.json"),
        r#"{"shop":{"type":"sqlite","path":"shop.db"}}"#,
    )
    .unwrap();
    let listed = folder.path().join("listed");
    std::fs::create_dir_all(&listed).unwrap();
    let text = typesmith_engine::gst_invoice("report.data.json").unwrap();
    std::fs::write(listed.join("report.typ"), text).unwrap();
    std::fs::write(
        listed.join("report.toml"),
        "connection = \"shop\"\n[queries.invoice]\nfile = \"one.sql\"\nrows = \"one\"\n\
         [batch]\nfile = \"batch.sql\"\nname = \"code\"\nemail = \"mail\"\n",
    )
    .unwrap();
    std::fs::write(listed.join("one.sql"), "select 1 as no").unwrap();
    std::fs::write(listed.join("batch.sql"), "select code, mail from customers").unwrap();
    run(
        &data,
        &[
            "template",
            "publish",
            listed.to_str().unwrap(),
            "--version",
            "1",
        ],
    );
    let made = run(&data, &["key", "create"]);
    let key = made
        .split_whitespace()
        .find(|word| word.starts_with("ts_"))
        .unwrap()
        .to_owned();

    let (mail_listener, mail_address) = free();
    let (hook_listener, hook_address) = free();
    let (mail_sent, mails) = channel();
    let (hook_sent, hooks) = channel();
    mail_server(mail_listener, mail_sent);
    hook_server(hook_listener, hook_sent);
    let address = free().1;
    let secret = folder.path().join("secret");
    std::fs::write(&secret, SECRET).unwrap();
    let port = mail_address.rsplit(':').next().unwrap();
    let config = folder.path().join("config.toml");
    std::fs::write(
        &config,
        format!(
            "public_url = \"http://{address}\"\n\
             [email]\nhost = \"127.0.0.1\"\nport = {port}\nsecurity = \"none\"\n\
             from = \"reports@example.com\"\ndomains = [\"example.com\"]\n\
             [webhooks]\nhosts = [\"127.0.0.1\"]\nsecret_file = '{}'\n",
            secret.display()
        ),
    )
    .unwrap();
    let child = Command::new(PROGRAM)
        .args(["serve", "--listen", &address, "--config"])
        .arg(&config)
        .arg("--data-dir")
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
    let ask = |method: &str, path: &str, body: Value| {
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        let (status, answer) = request(&address, Some(&key), method, path, &body);
        let answer: Value = serde_json::from_slice(&answer).unwrap_or_default();
        (status, answer)
    };
    let hook_url = format!("http://{hook_address}/told");

    // What config.toml does not list is refused.
    for deliver in [
        json!({ "email": ["a@elsewhere.org"] }),
        json!({ "webhooks": ["https://elsewhere.org/x"] }),
    ] {
        let body = json!({ "template": "note", "deliver": deliver });
        let (status, refused) = ask("POST", "/api/v1/jobs", body);
        assert_eq!(status, 400, "{refused}");
    }

    let (status, job) = ask(
        "POST",
        "/api/v1/jobs",
        json!({ "template": "note",
            "deliver": { "email": ["a@example.com"], "webhooks": [hook_url], "subject": "Ready" } }),
    );
    assert_eq!(status, 202, "{job}");
    let mail = next(&mails);
    assert!(mail.contains("a@example.com"), "{mail}");
    assert!(mail.contains("Subject: Ready"));
    assert!(mail.contains("filename=\"note.pdf\""));

    let hook = next(&hooks);
    let header = |name: &str| {
        let line = hook.head.lines().find(|l| l.starts_with(name)).unwrap();
        line.split_once(':').unwrap().1.trim().to_owned()
    };
    let signed = format!("{}.{}", header("x-typesmith-timestamp"), hook.body);
    let expected = hmac::sign(
        &hmac::Key::new(hmac::HMAC_SHA256, SECRET.as_bytes()),
        signed.as_bytes(),
    );
    let hex: String = expected
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert_eq!(header("x-typesmith-signature"), format!("sha256={hex}"));
    let told: Value = serde_json::from_str(&hook.body).unwrap();
    assert_eq!(told["event"], "job.done");
    assert_eq!(told["id"], job["id"]);
    // The link needs no key.
    let link = told["download"].as_str().unwrap();
    let path = link.strip_prefix(&format!("http://{address}")).unwrap();
    let (status, pdf) = request(&address, None, "GET", path, "");
    assert_eq!(status, 200);
    assert!(pdf.starts_with(b"%PDF"));
    let (status, _) = request(&address, None, "GET", "/api/v1/download/nothing", "");
    assert_eq!(status, 404);

    let shown = |path: String| ask("GET", &path, Value::Null).1;
    let job_path = format!("/api/v1/jobs/{}", job["id"].as_str().unwrap());
    let started = Instant::now();
    while shown(job_path.clone())["delivery"] != "sent" {
        assert!(started.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(100));
    }

    // Each record to its own address; one that is not allowed says why.
    let (status, batch) = ask(
        "POST",
        "/api/v1/batches",
        json!({ "template": "note",
            "records": [
                { "name": "one", "email": ["one@example.com"] },
                { "name": "two", "email": ["two@elsewhere.org"] },
            ],
            "deliver": { "each": true, "webhooks": [hook_url] } }),
    );
    assert_eq!(status, 202, "{batch}");
    let mail = next(&mails);
    assert!(mail.contains("one@example.com") && mail.contains("filename=\"one.pdf\""));
    let told: Value = serde_json::from_str(&next(&hooks).body).unwrap();
    assert_eq!(told["event"], "batch.done");
    assert_eq!(told["done"], 2);
    let path = format!("/api/v1/batches/{}", batch["id"].as_str().unwrap());
    let started = Instant::now();
    loop {
        let (_, found) = ask("GET", &path, Value::Null);
        if found["record_mail"] == json!({ "failed": 1, "sent": 1 }) {
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(30), "{found}");
        std::thread::sleep(Duration::from_millis(100));
    }

    // One record's mail failed, and the list says so.
    let listed = shown("/api/v1/batches".into());
    assert_eq!(listed["batches"][0]["delivery"], "failed", "{listed}");
    assert_eq!(listed["more"], false);

    // What a schedule would make today, with nothing sent for it.
    let admin = run(&data, &["key", "create", "--admin"]);
    let admin = admin
        .split_whitespace()
        .find(|word| word.starts_with("ts_"))
        .unwrap()
        .to_owned();
    let as_admin = |method: &str, path: &str, body: Value| {
        let body = if body.is_null() {
            String::new()
        } else {
            body.to_string()
        };
        request(&address, Some(&admin), method, path, &body)
    };
    let planned = json!({ "name": "", "cron": "0 6 * * *", "timezone": "UTC",
        "batch": { "template": "listed", "deliver": { "each": true } } });
    let (status, counted) = as_admin("POST", "/api/v1/schedules/preview/records", planned.clone());
    assert_eq!(status, 200);
    let counted: Value = serde_json::from_slice(&counted).unwrap();
    assert_eq!(counted, json!({ "total": 1, "name": "c1" }));
    let (status, pdf) = as_admin("POST", "/api/v1/schedules/preview", planned);
    assert_eq!(status, 200);
    assert!(pdf.starts_with(b"%PDF"));
    assert!(mails.try_recv().is_err());

    // What is set up, and a test of each way of sending.
    let (status, about) = as_admin("GET", "/api/v1/admin/delivery", Value::Null);
    assert_eq!(status, 200);
    let about: Value = serde_json::from_slice(&about).unwrap();
    assert_eq!(about["email"]["from"], "reports@example.com");
    assert_eq!(about["signing"], Value::Null);
    assert!(!about.to_string().contains(SECRET));
    let test = "/api/v1/admin/delivery/test";
    let (status, _) = as_admin("POST", test, json!({ "email": "me@example.com" }));
    assert_eq!(status, 200);
    assert!(next(&mails).contains("A test from TypeSmith"));
    let (status, _) = as_admin("POST", test, json!({ "webhook": hook_url }));
    assert_eq!(status, 200);
    let tried: Value = serde_json::from_str(&next(&hooks).body).unwrap();
    assert_eq!(tried, json!({ "event": "test" }));
    let (status, _) = as_admin("POST", test, json!({ "email": "me@elsewhere.org" }));
    assert_eq!(status, 400);
    // Only an admin may send one.
    assert_eq!(
        ask("POST", test, json!({ "email": "me@example.com" })).0,
        403
    );

    let (status, batch) = ask(
        "POST",
        "/api/v1/batches",
        json!({ "template": "listed", "deliver": { "each": true } }),
    );
    assert_eq!(status, 202, "{batch}");
    let mail = next(&mails);
    assert!(
        mail.contains("c1@example.com") && mail.contains("filename=\"c1.pdf\""),
        "{mail}"
    );

    // Pages of one, searched by template name, and by status.
    let page = shown("/api/v1/batches?limit=1".into());
    assert_eq!(page["batches"].as_array().unwrap().len(), 1);
    assert_eq!(page["more"], true);
    let found = shown("/api/v1/batches?search=LIST&status=done&limit=1&offset=1".into());
    assert_eq!(found["batches"], json!([]), "{found}");
    let found = shown("/api/v1/batches?search=note".into());
    assert_eq!(found["batches"][0]["template"], "note");
    assert_eq!(found["batches"].as_array().unwrap().len(), 1);

    // A failure is told to webhooks, and there is nothing to mail.
    let (status, failed) = ask(
        "POST",
        "/api/v1/jobs",
        json!({ "template": "note", "data": { "unread": 1 },
            "deliver": { "email": ["a@example.com"], "webhooks": [hook_url] } }),
    );
    assert_eq!(status, 202, "{failed}");
    let told: Value = serde_json::from_str(&next(&hooks).body).unwrap();
    assert_eq!(told["event"], "job.failed");
    assert!(told.get("download").is_none());
    let path = format!("/api/v1/jobs/{}", failed["id"].as_str().unwrap());
    let (_, found) = ask("GET", &path, Value::Null);
    let held = found["deliveries"].as_array().unwrap();
    assert!(
        held.iter()
            .any(|d| d["kind"] == "email" && d["status"] == "held")
    );
    assert!(mails.try_recv().is_err());

    // The same for a record of a batch, which is not said to be waiting.
    let (status, batch) = ask(
        "POST",
        "/api/v1/batches",
        json!({ "template": "note",
            "records": [{ "data": { "unread": 1 }, "email": ["b@example.com"] }] }),
    );
    assert_eq!(status, 202, "{batch}");
    let path = format!("/api/v1/batches/{}", batch["id"].as_str().unwrap());
    let mut found = Value::Null;
    for _ in 0..200 {
        found = ask("GET", &path, Value::Null).1;
        if found["status"] != "running" {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(found["record_mail"], json!({ "held": 1 }), "{found}");
}

#[test]
fn what_an_admin_sets_up_is_used_after_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let data = folder.path().join("data");
    let made = run(&data, &["key", "create", "--admin"]);
    let key = made
        .split_whitespace()
        .find(|word| word.starts_with("ts_"))
        .unwrap()
        .to_owned();
    let (mail_listener, mail_address) = free();
    let (mail_sent, mails) = channel();
    mail_server(mail_listener, mail_sent);
    let port: u16 = mail_address.rsplit(':').next().unwrap().parse().unwrap();
    let address = free().1;
    let child = Command::new(PROGRAM)
        .args(["serve", "--listen", &address, "--data-dir"])
        .arg(&data)
        .current_dir(folder.path())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let _running = Running(child);
    let wait = || {
        let started = Instant::now();
        while TcpStream::connect(&address).is_err() {
            assert!(started.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(50));
        }
    };
    wait();
    let ask = |method: &str, path: &str, body: &str| {
        let (status, answer) = request(&address, Some(&key), method, path, body);
        let answer: Value = serde_json::from_slice(&answer).unwrap_or_default();
        (status, answer)
    };
    let email = json!({
        "host": "127.0.0.1", "port": port, "security": "none",
        "from": "reports@example.com", "domains": ["example.com"],
    })
    .to_string();
    let (status, kept) = ask("PUT", "/api/v1/admin/delivery/email", &email);
    assert_eq!(status, 200, "{kept}");
    assert_eq!(kept["setup"]["email"]["source"], "page");
    assert_eq!(kept["email"], Value::Null);
    assert_eq!(kept["restart_needed"], true);

    let (status, _) = ask("POST", "/api/v1/admin/restart", "");
    assert_eq!(status, 202);
    let started = Instant::now();
    loop {
        std::thread::sleep(Duration::from_millis(200));
        wait();
        // The old listener may still answer for a moment.
        let answered = std::panic::catch_unwind(|| ask("GET", "/api/v1/admin/delivery", ""));
        if let Ok((200, about)) = answered
            && about["restart_needed"] == false
        {
            assert_eq!(about["email"]["from"], "reports@example.com");
            break;
        }
        assert!(started.elapsed() < Duration::from_secs(20));
    }
    let test = json!({ "email": "a@example.com" }).to_string();
    let (status, said) = ask("POST", "/api/v1/admin/delivery/test", &test);
    assert_eq!(status, 200, "{said}");
    assert!(next(&mails).contains("a@example.com"));
}
