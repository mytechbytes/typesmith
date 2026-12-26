//! Publishing the open document to a TypeSmith Server, with a key or with a
//! user's password. Either is held by the window for as long as the app runs, and
//! is never written down. With a password, each request signs in and out again.

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use serde::Serialize;
use serde_json::{Value, json};
use tauri::{AppHandle, Manager};
use typesmith_engine::zip;

use crate::App;

/// Where to send, and as whom.
#[derive(serde::Deserialize)]
pub struct Target {
    server: String,
    /// Used if no user is given.
    #[serde(default)]
    key: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    password: String,
    name: String,
    version: String,
}

impl Target {
    fn address(&self) -> Result<&str, String> {
        let server = self.server.trim().trim_end_matches('/');
        if !(server.starts_with("http://") || server.starts_with("https://")) {
            return Err("The server address starts with http:// or https://.".into());
        }
        Ok(server)
    }

    /// Sends `body` to this version of the template, signed in if there is a
    /// user.
    fn send(&self, rest: &str, kind: &str, body: &[u8]) -> Result<String, String> {
        // Made first, so that nothing is signed in to for a name that is refused.
        let url = self.url(rest)?;
        let user = self.user.trim();
        if user.is_empty() {
            return send("POST", &url, &self.key, kind, body);
        }
        let session = format!("{}/api/v1/session", self.address()?);
        let signed_in = json!({ "user": user, "password": self.password }).to_string();
        let answer = send(
            "POST",
            &session,
            "",
            "application/json",
            signed_in.as_bytes(),
        )?;
        let answer: Value =
            serde_json::from_str(&answer).map_err(|_| "The answer was not understood.")?;
        let token = answer["token"]
            .as_str()
            .ok_or("The answer was not understood.")?;
        let sent = send("POST", &url, token, kind, body);
        // What was sent stands, whether or not signing out does.
        let _ = send("DELETE", &session, token, "application/json", &[]);
        sent
    }

    fn url(&self, rest: &str) -> Result<String, String> {
        let server = self.address()?;
        let plain = |text: &str, extra: &str| {
            !text.is_empty()
                && text
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || "-_".contains(c) || extra.contains(c))
                && !text.starts_with('.')
        };
        if !plain(&self.name, "") {
            return Err("A template name has letters, digits, - and _ only.".into());
        }
        if !plain(&self.version, ".+") {
            return Err("A version has letters, digits, and . + - _ only.".into());
        }
        Ok(format!(
            "{server}/api/v1/templates/{}/versions/{}{rest}",
            self.name, self.version
        ))
    }
}

/// What the server said, or why it could not be asked.
fn send(method: &str, url: &str, key: &str, kind: &str, body: &[u8]) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        // A redirect would send the key somewhere that was not typed.
        .redirects(0)
        .build();
    let mut request = agent.request(method, url).set("Content-Type", kind);
    if !key.trim().is_empty() {
        request = request.set("Authorization", &format!("Bearer {}", key.trim()));
    }
    let answer = request.send_bytes(body);
    let read = |response: ureq::Response| {
        let mut text = String::new();
        response
            .into_reader()
            .take(20_000_000)
            .read_to_string(&mut text)
            .map(|_| text)
            .map_err(|e| format!("The server's answer was lost: {e}"))
    };
    match answer {
        Ok(response) if response.status() == 200 => read(response),
        Ok(response) => Err(format!("The server answered {}.", response.status())),
        Err(ureq::Error::Status(status, response)) => {
            Err(refusal(status, &read(response).unwrap_or_default()))
        }
        Err(error) => Err(format!("Could not reach the server: {error}")),
    }
}

/// The server's message and problems, as lines.
fn refusal(status: u16, body: &str) -> String {
    let value: Value = serde_json::from_str(body).unwrap_or_default();
    let Some(message) = value["message"].as_str() else {
        return format!("The server answered {status}. Is this a TypeSmith Server?");
    };
    let mut text = message.to_owned();
    for problem in value["problems"].as_array().into_iter().flatten() {
        if let Some(problem) = problem.as_str() {
            text.push('\n');
            text.push_str(problem);
        }
    }
    text
}

#[derive(Serialize)]
pub struct Published {
    /// The server's answer: the example request, parameters and warnings.
    answer: Value,
    files: Vec<String>,
    fonts: Vec<String>,
}

#[tauri::command]
pub async fn publish_document(
    handle: AppHandle,
    id: u32,
    target: Target,
    draft: bool,
) -> Result<Published, String> {
    let rest = if draft { "?draft=true" } else { "" };
    // Refused before the document is laid out.
    target.url(rest)?;
    let app = handle.state::<App>();
    let (text, root) = {
        let workspace = app.workspace.lock().unwrap();
        let tab = workspace.tab(id).map_err(|e| e.to_string())?;
        let root = tab.path().and_then(Path::parent).map(Path::to_owned);
        (tab.document.text().to_owned(), root)
    };
    let root = root.ok_or("Save the document before publishing it.")?;
    crate::blocks::update(&handle, &root)?;
    let bundle = {
        let mut renderer = app.renderer.lock().unwrap();
        renderer.set_root(Some(root));
        renderer.bundle(&text)?
    };
    let answer = target.send(rest, "application/zip", &zip(&bundle.files)?)?;
    Ok(Published {
        answer: serde_json::from_str(&answer).map_err(|_| "The answer was not understood.")?,
        files: bundle.files.into_iter().map(|(name, _)| name).collect(),
        fonts: bundle.fonts,
    })
}

/// What the queries of a published version give for these parameters.
#[tauri::command]
pub async fn published_data(target: Target, params: Value) -> Result<String, String> {
    let body = json!({ "params": params }).to_string();
    let answer = target.send("/data", "application/json", body.as_bytes())?;
    // Set out to be read. Numbers keep the digits the server sent.
    let value: Value =
        serde_json::from_str(&answer).map_err(|_| "The answer was not understood.")?;
    serde_json::to_string_pretty(&value).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(server: &str, name: &str, version: &str) -> Target {
        Target {
            server: server.into(),
            key: "k".into(),
            user: String::new(),
            password: String::new(),
            name: name.into(),
            version: version.into(),
        }
    }

    #[test]
    fn addresses_are_built_from_plain_parts_only() {
        let url = target("http://localhost:8080/", "gst-invoice", "1.0.0").url("/data");
        assert_eq!(
            url.unwrap(),
            "http://localhost:8080/api/v1/templates/gst-invoice/versions/1.0.0/data"
        );
        for (server, name, version) in [
            ("localhost", "a", "1"),
            ("http://x", "../a", "1"),
            ("http://x", "a", "1/2"),
            ("http://x", "a", "..?"),
            ("http://x", "", "1"),
        ] {
            assert!(target(server, name, version).url("").is_err());
        }
    }

    #[test]
    fn a_password_signs_in_sends_and_signs_out() {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        // Answers three requests, and gives back what each asked.
        let server = std::thread::spawn(move || {
            [r#"{"token":"ss_1"}"#, "{}", "{}"].map(|answer| {
                let mut input = BufReader::new(listener.accept().unwrap().0);
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    assert!(input.read_line(&mut head).unwrap() > 0);
                }
                let length = head
                    .lines()
                    .find_map(|line| line.strip_prefix("Content-Length: "))
                    .map_or(0, |n| n.parse().unwrap());
                let mut body = vec![0; length];
                input.read_exact(&mut body).unwrap();
                write!(
                    input.get_mut(),
                    "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{answer}",
                    answer.len()
                )
                .unwrap();
                head + &String::from_utf8(body).unwrap()
            })
        });
        let mut wanted = target(&address, "bill", "1");
        wanted.user = "pia".into();
        wanted.password = "a password".into();
        wanted.send("/data", "application/json", b"sent").unwrap();

        let [sign_in, sent, sign_out] = server.join().unwrap();
        assert!(sign_in.starts_with("POST /api/v1/session "), "{sign_in}");
        assert!(sign_in.contains(r#""password":"a password""#), "{sign_in}");
        assert!(!sign_in.contains("Authorization"), "{sign_in}");
        assert!(
            sent.contains("Bearer ss_1") && sent.ends_with("sent"),
            "{sent}"
        );
        assert!(!sent.contains("a password"), "{sent}");
        assert!(
            sign_out.starts_with("DELETE /api/v1/session "),
            "{sign_out}"
        );
    }

    #[test]
    fn a_refusal_shows_the_server_s_words() {
        let body = r#"{"error":"bad_data","message":"No.","problems":["a","b"]}"#;
        assert_eq!(refusal(400, body), "No.\na\nb");
        assert!(refusal(502, "<html>").contains("502"));
    }
}
