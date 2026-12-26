//! JSON from a web address.

use reqwest::{Client, Method, redirect};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Headers, MAX_BYTES};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rest {
    pub url: String,
    /// `GET` or `POST`.
    #[serde(default = "get")]
    pub method: String,
    #[serde(default)]
    pub headers: Headers,
    #[serde(default)]
    pub auth: Auth,
    /// Sent with a `POST`, as JSON.
    #[serde(default)]
    pub body: String,
    /// Where the rows are in the answer, such as `data.items`.
    #[serde(default)]
    pub records: String,
}

/// How it signs in. The password, token or key is the connection's secret.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Auth {
    #[default]
    None,
    Basic {
        user: String,
    },
    Bearer,
    /// A key sent in a header of this name.
    Header {
        name: String,
    },
}

fn get() -> String {
    "GET".into()
}

/// The part of an answer named by a dotted path.
fn at<'a>(value: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .filter(|part| !part.is_empty())
        .try_fold(value, |value, part| match value {
            Value::Array(list) => list.get(part.parse::<usize>().ok()?),
            _ => value.get(part),
        })
}

impl Rest {
    pub(crate) async fn fetch(&self, secret: Option<&str>) -> Result<Value, String> {
        let url = self.url.trim();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err("The address starts with https:// or http://".into());
        }
        let method = match self.method.as_str() {
            "GET" => Method::GET,
            "POST" => Method::POST,
            _ => return Err("The method is GET or POST.".into()),
        };
        // A sign-in is not carried to wherever a redirect points.
        let redirects = match self.auth {
            Auth::None => redirect::Policy::limited(5),
            _ => redirect::Policy::none(),
        };
        let client = Client::builder()
            .redirect(redirects)
            .user_agent("TypeSmith")
            .build()
            .map_err(|e| e.to_string())?;
        let mut request = client
            .request(method.clone(), url)
            .header("accept", "application/json");
        for (name, value) in &self.headers {
            request = request.header(name, value);
        }
        let secret = secret.unwrap_or_default();
        request = match &self.auth {
            Auth::None => request,
            Auth::Basic { user } => request.basic_auth(user, Some(secret)),
            Auth::Bearer => request.bearer_auth(secret),
            Auth::Header { name } => request.header(name, secret),
        };
        if method == Method::POST && !self.body.trim().is_empty() {
            request = request
                .header("content-type", "application/json")
                .body(self.body.clone());
        }
        // An error's text can hold the address, with whatever was typed in it.
        let failed = |e: reqwest::Error| {
            let e = e.without_url();
            let cause = std::error::Error::source(&e).map(|c| format!(": {c}"));
            format!("Could not reach it: {e}{}", cause.unwrap_or_default())
        };
        let mut response = request.send().await.map_err(failed)?;
        if !response.status().is_success() {
            return Err(format!("It answered {}.", response.status()));
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(failed)? {
            body.extend_from_slice(&chunk);
            if body.len() as u64 > MAX_BYTES {
                return Err("The answer is larger than 10 MB.".into());
            }
        }
        let value: Value = serde_json::from_slice(&body)
            .map_err(|e| format!("The answer is not valid JSON: {e}"))?;
        at(&value, &self.records)
            .cloned()
            .ok_or_else(|| format!("The answer has nothing at {}.", self.records))
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    /// Answers one request and gives back what was asked.
    async fn serve(answer: &'static str) -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/items", listener.local_addr().unwrap());
        let asked = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut read = vec![0; 4096];
            let length = stream.read(&mut read).await.unwrap();
            stream.write_all(answer.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&read[..length]).into_owned()
        });
        (url, asked)
    }

    fn rest(url: String, auth: Auth, records: &str) -> Rest {
        Rest {
            url,
            method: get(),
            headers: Headers::from([("x-team".into(), "billing".into())]),
            auth,
            body: String::new(),
            records: records.into(),
        }
    }

    #[tokio::test]
    async fn the_token_is_sent_and_the_records_are_picked_out() {
        let (url, asked) = serve(
            "HTTP/1.1 200 OK\r\ncontent-length: 26\r\nconnection: close\r\n\r\n{\"data\":{\"items\":[1,2,3]}}",
        )
        .await;
        let found = rest(url, Auth::Bearer, "data.items")
            .fetch(Some("t0ken"))
            .await
            .unwrap();
        assert_eq!(found.to_string(), "[1,2,3]");
        let asked = asked.await.unwrap().to_lowercase();
        assert!(asked.contains("authorization: bearer t0ken") && asked.contains("x-team: billing"));
    }

    #[tokio::test]
    async fn a_redirect_is_not_followed_with_a_sign_in() {
        let (url, asked) = serve(
            "HTTP/1.1 302 Found\r\nlocation: http://127.0.0.1:1/\r\ncontent-length: 0\r\nconnection: close\r\n\r\n",
        )
        .await;
        let auth = Auth::Header {
            name: "x-api-key".into(),
        };
        let error = rest(url, auth, "").fetch(Some("k")).await.unwrap_err();
        assert!(error.contains("302"), "{error}");
        asked.await.unwrap();
    }
}
