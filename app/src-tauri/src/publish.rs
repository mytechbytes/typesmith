//! Publishing the open document to a TypeSmith Server. The key is held by the
//! window for as long as the app runs, and is never written down.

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
    key: String,
    name: String,
    version: String,
}

impl Target {
    fn url(&self, rest: &str) -> Result<String, String> {
        let server = self.server.trim().trim_end_matches('/');
        if !(server.starts_with("http://") || server.starts_with("https://")) {
            return Err("The server address starts with http:// or https://.".into());
        }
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
fn send(url: &str, key: &str, kind: &str, body: &[u8]) -> Result<String, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        // A redirect would send the key somewhere that was not typed.
        .redirects(0)
        .build();
    let answer = agent
        .post(url)
        .set("Authorization", &format!("Bearer {}", key.trim()))
        .set("Content-Type", kind)
        .send_bytes(body);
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
    let url = target.url(if draft { "?draft=true" } else { "" })?;
    let app = handle.state::<App>();
    let (text, root) = {
        let workspace = app.workspace.lock().unwrap();
        let tab = workspace.tab(id).map_err(|e| e.to_string())?;
        let root = tab.path().and_then(Path::parent).map(Path::to_owned);
        (tab.document.text().to_owned(), root)
    };
    let root = root.ok_or("Save the document before publishing it.")?;
    let bundle = {
        let mut renderer = app.renderer.lock().unwrap();
        renderer.set_root(Some(root));
        renderer.bundle(&text)?
    };
    let answer = send(&url, &target.key, "application/zip", &zip(&bundle.files)?)?;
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
    let answer = send(
        &target.url("/data")?,
        &target.key,
        "application/json",
        body.as_bytes(),
    )?;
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
    fn a_refusal_shows_the_server_s_words() {
        let body = r#"{"error":"bad_data","message":"No.","problems":["a","b"]}"#;
        assert_eq!(refusal(400, body), "No.\na\nb");
        assert!(refusal(502, "<html>").contains("502"));
    }
}
