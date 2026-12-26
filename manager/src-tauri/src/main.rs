//! TypeSmith Server Manager: the screens of a server's admin page, for any
//! number of servers. The screens ask this program to send their requests, so
//! nothing from a server ever runs here.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod service;

use std::io::Read;
use std::time::Duration;

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_dialog::DialogExt;

/// The most an answer may hold, PDFs included.
const MAX_ANSWER: u64 = 100_000_000;

#[derive(Serialize)]
struct Answer {
    status: u16,
    body: String,
}

/// The full address of `path` on `server`. Only the server's API is asked for.
fn address(server: &str, path: &str) -> Result<String, String> {
    let server = server.trim().trim_end_matches('/');
    if !(server.starts_with("http://") || server.starts_with("https://")) {
        return Err("The server address starts with http:// or https://.".into());
    }
    if !path.starts_with("/api/v1/") || path.contains("..") {
        return Err("That is not a request the server takes.".into());
    }
    Ok(format!("{server}{path}"))
}

fn send(url: &str, key: &str, method: &str, body: Option<&[u8]>) -> Result<(u16, Vec<u8>), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(60))
        // A redirect would send the key somewhere that was not typed.
        .redirects(0)
        .build();
    let request = agent
        .request(method, url)
        .set("Authorization", &format!("Bearer {}", key.trim()));
    let answered = match body {
        Some(body) => request.send_bytes(body),
        None => request.call(),
    };
    let response = match answered {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response,
        Err(error) => return Err(format!("Could not reach the server: {error}")),
    };
    let status = response.status();
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(MAX_ANSWER)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("The server's answer was lost: {e}"))?;
    Ok((status, bytes))
}

#[tauri::command(async)]
fn request(
    server: String,
    key: String,
    method: String,
    path: String,
    body: Option<String>,
) -> Result<Answer, String> {
    let url = address(&server, &path)?;
    let (status, bytes) = send(&url, &key, &method, body.as_deref().map(str::as_bytes))?;
    Ok(Answer {
        status,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

/// Fetches a PDF and saves it where the person chooses. With a body it is asked
/// for by sending that, as a preview is. A refusal is given back to the screens.
#[tauri::command(async)]
fn save_pdf(
    handle: AppHandle,
    server: String,
    key: String,
    path: String,
    body: Option<String>,
    name: String,
) -> Result<Option<Answer>, String> {
    let url = address(&server, &path)?;
    let method = if body.is_some() { "POST" } else { "GET" };
    let (status, pdf) = send(&url, &key, method, body.as_deref().map(str::as_bytes))?;
    if status != 200 {
        return Ok(Some(Answer {
            status,
            body: String::from_utf8_lossy(&pdf).into_owned(),
        }));
    }
    // A batch's output may be a ZIP of PDFs.
    let kind = match name.ends_with(".zip") {
        true => ("ZIP", "zip"),
        false => ("PDF", "pdf"),
    };
    let chosen = handle
        .dialog()
        .file()
        .add_filter(kind.0, &[kind.1])
        .set_file_name(name)
        .blocking_save_file();
    let Some(file) = chosen else {
        return Ok(None);
    };
    let path = file.into_path().map_err(|e| e.to_string())?;
    std::fs::write(&path, pdf)
        .map(|()| None)
        .map_err(|e| format!("Cannot write {}: {e}", path.display()))
}

/// Sends a chosen file to the server. The file's bytes are the request's body,
/// and where it goes is in its headers.
#[tauri::command(async)]
fn upload(request: tauri::ipc::Request) -> Result<Answer, String> {
    let tauri::ipc::InvokeBody::Raw(file) = request.body() else {
        return Err("There is no file.".into());
    };
    let header = |name: &str| {
        let found = request.headers().get(name).and_then(|v| v.to_str().ok());
        found.ok_or(format!("The {name} is missing."))
    };
    let url = address(header("server")?, header("path")?)?;
    let (status, bytes) = send(&url, header("key")?, "POST", Some(file))?;
    Ok(Answer {
        status,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            request,
            save_pdf,
            upload,
            service::this_computer,
            service::change_service
        ])
        .run(tauri::generate_context!())
        .expect("TypeSmith Server Manager could not start");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    #[test]
    fn only_the_api_of_a_web_address_is_asked() {
        assert_eq!(
            address("http://localhost:8080/", "/api/v1/jobs").unwrap(),
            "http://localhost:8080/api/v1/jobs"
        );
        for (server, path) in [
            ("file:///etc", "/api/v1/jobs"),
            ("localhost", "/api/v1/jobs"),
            ("http://x", "@other/api/v1/jobs"),
            ("http://x", "/metrics"),
            ("http://x", "/api/v1/../../metrics"),
        ] {
            assert!(address(server, path).is_err(), "{server} {path}");
        }
    }

    /// Answers one request with `answer`, and gives back what was asked.
    fn server(answer: &'static str) -> (String, std::thread::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = std::thread::spawn(move || {
            let mut input = BufReader::new(listener.accept().unwrap().0);
            let mut head = String::new();
            while !head.ends_with("\r\n\r\n") {
                assert!(input.read_line(&mut head).unwrap() > 0);
            }
            input.get_mut().write_all(answer.as_bytes()).unwrap();
            head
        });
        (url, asked)
    }

    #[test]
    fn a_refusal_is_an_answer_and_a_redirect_is_not_followed() {
        let (url, asked) = server("HTTP/1.1 403 Forbidden\r\nContent-Length: 2\r\n\r\n{}");
        let (status, body) = send(&url, " k ", "DELETE", None).unwrap();
        assert_eq!((status, body.as_slice()), (403, b"{}".as_slice()));
        let head = asked.join().unwrap();
        assert!(head.starts_with("DELETE / "), "{head}");
        assert!(head.contains("Authorization: Bearer k\r\n"), "{head}");

        let (url, asked) = server(
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/\r\nContent-Length: 0\r\n\r\n",
        );
        assert_eq!(send(&url, "k", "GET", None).unwrap().0, 302);
        asked.join().unwrap();
    }
}
