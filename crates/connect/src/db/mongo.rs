//! Documents from a MongoDB database, asked for with an aggregation pipeline.
//!
//! Stages that write are refused. Each entry of a report is read on its own, so
//! entries do not share one moment as they do for the SQL databases.

use mongodb::bson::{Bson, Document};
use mongodb::options::{ClientOptions, Credential, ServerAddress, Tls, TlsOptions};
use mongodb::{Client, Database};
use serde::{Deserialize, Serialize};

use super::{Bound, Fault, float, hex, object, text};
use crate::Limits;
use crate::report::PLACE;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Mongo {
    pub host: String,
    /// Zero for the usual port.
    #[serde(default)]
    pub port: u16,
    pub database: String,
    /// Empty for a server that asks for no sign-in.
    #[serde(default)]
    pub user: String,
    #[serde(default = "crate::yes")]
    pub tls: bool,
    #[serde(default)]
    pub ca_file: String,
    /// The database that knows the user; `admin` when empty.
    #[serde(default)]
    pub auth_source: String,
    /// The host names the cluster's address records, as for Atlas.
    #[serde(default)]
    pub srv: bool,
}

fn fault(error: mongodb::error::Error) -> Fault {
    use mongodb::error::ErrorKind;
    match *error.kind {
        ErrorKind::Command(ref said) => Fault::source(said.message.clone()),
        ErrorKind::Io(_) | ErrorKind::ServerSelection { .. } => Fault::passing(error.to_string()),
        _ => Fault::source(error.to_string()),
    }
}

pub(crate) struct Session {
    database: Database,
    limits: Limits,
}

impl Session {
    pub(super) async fn open(
        mongo: &Mongo,
        secret: Option<&str>,
        limits: Limits,
    ) -> Result<Self, Fault> {
        let (host, name) = (mongo.host.trim(), mongo.database.trim());
        if host.is_empty() || name.is_empty() {
            return Err(Fault::source("Give the host and database."));
        }
        let mut options = match mongo.srv {
            true => {
                let plain = host
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
                if !plain {
                    return Err(Fault::source("Give the host's name only."));
                }
                ClientOptions::parse(format!("mongodb+srv://{host}/"))
                    .await
                    .map_err(fault)?
            }
            false => {
                let mut options = ClientOptions::default();
                options.hosts = vec![ServerAddress::Tcp {
                    host: host.to_owned(),
                    port: Some(match mongo.port {
                        0 => 27017,
                        port => port,
                    }),
                }];
                options
            }
        };
        if !mongo.user.is_empty() {
            let source = match mongo.auth_source.trim() {
                "" => "admin",
                source => source,
            };
            options.credential = Some(
                Credential::builder()
                    .username(mongo.user.clone())
                    .password(secret.map(str::to_owned))
                    .source(source.to_owned())
                    .build(),
            );
        }
        options.tls = Some(match mongo.tls {
            true => {
                let mut tls = TlsOptions::default();
                if !mongo.ca_file.trim().is_empty() {
                    tls.ca_file_path = Some(mongo.ca_file.trim().into());
                }
                Tls::Enabled(tls)
            }
            false => Tls::Disabled,
        });
        // Shorter than the whole limit, so that the reason is what is shown.
        let patience = limits.timeout.mul_f32(0.8);
        options.server_selection_timeout = Some(patience);
        options.connect_timeout = Some(patience);
        let database = Client::with_options(options).map_err(fault)?.database(name);
        database
            .run_command(mongodb::bson::doc! { "ping": 1 })
            .await
            .map_err(|e| Fault::passing(format!("Could not connect: {}", fault(e).detail)))?;
        Ok(Self { database, limits })
    }

    pub(super) async fn rows(
        &mut self,
        query: &str,
        values: &[Bound],
        most: usize,
    ) -> Result<Vec<String>, Fault> {
        let (collection, mut stages) = pipeline(query, values)?;
        let most = i64::try_from(most).unwrap_or(i64::MAX);
        stages.push(mongodb::bson::doc! { "$limit": most });
        let mut cursor = self
            .database
            .collection::<Document>(&collection)
            .aggregate(stages)
            .max_time(self.limits.timeout)
            .await
            .map_err(fault)?;
        let mut rows = Vec::new();
        while cursor.advance().await.map_err(fault)? {
            let found = cursor.deserialize_current().map_err(fault)?;
            rows.push(object(
                found.into_iter().map(|(name, value)| (name, json(value))),
            )?);
        }
        Ok(rows)
    }
}

/// The collection and stages of a written pipeline, with its values in place.
fn pipeline(query: &str, values: &[Bound]) -> Result<(String, Vec<Document>), Fault> {
    let wrong =
        || Fault::source(r#"Write {"collection": "invoices", "pipeline": [{"$match": {}}]}"#);
    let written: serde_json::Value = serde_json::from_str(query)
        .map_err(|e| Fault::source(format!("That is not valid JSON: {e}")))?;
    let Ok(Bson::Document(mut written)) = Bson::try_from(written) else {
        return Err(wrong());
    };
    let Some(Bson::String(collection)) = written.remove("collection") else {
        return Err(wrong());
    };
    let Some(Bson::Array(stages)) = written.remove("pipeline") else {
        return Err(wrong());
    };
    let stages = stages
        .into_iter()
        .map(|stage| match filled(stage, values)? {
            Bson::Document(stage) => Ok(stage),
            _ => Err(wrong()),
        })
        .collect::<Result<_, _>>()?;
    Ok((collection, stages))
}

/// Puts each value where its mark is, and refuses a stage that writes.
fn filled(value: Bson, values: &[Bound]) -> Result<Bson, Fault> {
    Ok(match value {
        Bson::Document(document) => {
            if let Some(number) = document
                .get(PLACE)
                .and_then(|n| n.as_i32().map(i64::from).or(n.as_i64()))
            {
                let value = usize::try_from(number)
                    .ok()
                    .and_then(|n| n.checked_sub(1))
                    .and_then(|n| values.get(n))
                    .ok_or_else(|| Fault::source("A value is missing."))?;
                return Ok(match value {
                    Bound::Null => Bson::Null,
                    Bound::Bool(b) => Bson::Boolean(*b),
                    Bound::Number(n) => match (n.parse(), n.parse()) {
                        (Ok(whole), _) => Bson::Int64(whole),
                        (_, Ok(part)) => Bson::Double(part),
                        _ => Bson::String(n.clone()),
                    },
                    Bound::Text(t) => Bson::String(t.clone()),
                });
            }
            let mut out = Document::new();
            for (key, value) in document {
                if key == "$out" || key == "$merge" {
                    return Err(Fault::source(format!("{key} writes, so it is not run.")));
                }
                out.insert(key, filled(value, values)?);
            }
            Bson::Document(out)
        }
        Bson::Array(list) => Bson::Array(
            list.into_iter()
                .map(|value| filled(value, values))
                .collect::<Result<_, _>>()?,
        ),
        other => other,
    })
}

/// A value as plain JSON: ids and dates as text, decimals with their digits.
fn json(value: Bson) -> String {
    match value {
        Bson::Null | Bson::Undefined => "null".into(),
        Bson::Boolean(b) => b.to_string(),
        Bson::Int32(n) => n.to_string(),
        Bson::Int64(n) => n.to_string(),
        Bson::Double(n) => float(n),
        Bson::String(s) | Bson::Symbol(s) => text(&s),
        Bson::ObjectId(id) => text(&id.to_hex()),
        Bson::DateTime(at) => text(&at.try_to_rfc3339_string().unwrap_or_default()),
        Bson::Decimal128(number) => {
            let written = number.to_string();
            match serde_json::from_str::<serde_json::Number>(&written) {
                Ok(_) => written,
                Err(_) => text(&written),
            }
        }
        Bson::Binary(binary) => text(&hex(&binary.bytes)),
        Bson::Array(list) => {
            let items: Vec<String> = list.into_iter().map(json).collect();
            format!("[{}]", items.join(","))
        }
        Bson::Document(document) => {
            let fields: Vec<String> = document
                .into_iter()
                .map(|(name, value)| format!("{}:{}", text(&name), json(value)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        other => text(&other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::{Dialect, placeholders};

    #[test]
    fn values_are_put_in_place_and_writing_is_refused() {
        let written = r#"{"collection":"c","pipeline":[{"$match":{"a": :a,"b":{"$in":[ :a , :b ]},"c":true,"d":"x:y"}}]}"#;
        let (marked, sources) = placeholders(written, Dialect::Json).unwrap();
        assert_eq!(sources.len(), 2);
        let values = [Bound::Text("\"}".into()), Bound::Number("2".into())];
        let (collection, stages) = pipeline(&marked, &values).unwrap();
        assert_eq!(collection, "c");
        assert_eq!(
            json(Bson::Document(stages[0].clone())),
            r#"{"$match":{"a":"\"}","b":{"$in":["\"}",2]},"c":true,"d":"x:y"}}"#
        );
        for writing in [
            r#"{"collection":"c","pipeline":[{"$out":"x"}]}"#,
            r#"{"collection":"c","pipeline":[{"$lookup":{"from":"y","pipeline":[{"$merge":"x"}]}}]}"#,
        ] {
            assert!(pipeline(writing, &[]).is_err());
        }
    }
}
