//! Where a render's data comes from: what was sent, or the report's queries.

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::value::RawValue;

use crate::database::Database;
use crate::render::{Failure, Kind};
use typesmith_connect::Report;

pub type Params = BTreeMap<String, Box<RawValue>>;

/// The data to render with. Sent data is used as it is, and no query runs.
pub async fn data(
    database: &Database,
    folder: &Path,
    data: Option<String>,
    params: Option<Params>,
) -> Result<String, Failure> {
    if data.is_some() && params.is_some() {
        return Err(Failure::new(
            Kind::BadRequest,
            "Send data or params, not both.",
        ));
    }
    if let Some(data) = data {
        return Ok(data);
    }
    let report = Report::load(folder).map_err(|e| Failure::new(Kind::TemplateError, e))?;
    let Some(report) = report else {
        return match params {
            Some(_) => Err(Failure::new(
                Kind::BadRequest,
                "This template takes data, not params.",
            )),
            None => Ok("{}".into()),
        };
    };
    let values = report
        .values(&params.unwrap_or_default())
        .map_err(|problems| {
            Failure::new(Kind::BadData, "The parameters do not fit.").with(problems)
        })?;
    database.gather(&report, &values).await
}
