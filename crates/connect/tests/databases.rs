//! One report read from each database: its values bound, a column of one entry
//! used by the next, exact numbers and dates kept, and nothing written.
//!
//! SQLite is always tried. The others are tried when a server is named by
//! `TYPESMITH_TEST_MYSQL`, `TYPESMITH_TEST_SQLSERVER`,
//! `TYPESMITH_TEST_ORACLE` or `TYPESMITH_TEST_MONGODB`, each a connection as JSON, with its password in
//! `TYPESMITH_TEST_PASSWORD`. `tests/seed` holds what each server must have.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::value::RawValue;
use typesmith_connect::report::Report;
use typesmith_connect::{Connection, ErrorKind, Limits, Origin, Source, fetch, gather, test};

const LIMITS: Limits = Limits {
    rows: 3,
    timeout: Duration::from_secs(20),
};

const MANIFEST: &str = r#"
connection = "billing"

[params]
no = { type = "text", required = true }
least = { type = "number", default = 0 }

[queries]
invoice = { file = "invoice", rows = "one" }
items = { file = "items", rows = "many" }
"#;

const SQL: [(&str, &str); 2] = [
    (
        "invoice",
        "select no, customer_id, total, issued, note from invoices where no = :no",
    ),
    (
        "items",
        "select name, amount from items where customer_id = :invoice.customer_id \
         and amount > :least and customer_id = :invoice.customer_id order by name",
    ),
];

async fn read(source: &Source, secret: Option<&str>, files: [(&str, &str); 2]) -> String {
    let report = Report::parse(MANIFEST, |name| {
        let found = files.iter().find(|(file, _)| *file == name);
        found
            .map(|(_, text)| (*text).to_owned())
            .ok_or_else(|| name.into())
    })
    .unwrap();
    let given: BTreeMap<String, Box<RawValue>> =
        serde_json::from_str(r#"{"no":"A-1","least":1}"#).unwrap();
    let values = report.values(&given).unwrap();
    gather(&report, &values, Origin::Saved(source, secret), LIMITS)
        .await
        .unwrap_or_else(|e| panic!("{e:?}"))
}

/// `total` is 90501.00 as the database writes it.
fn check(data: &str, total: &str) {
    let found: serde_json::Value = serde_json::from_str(data).unwrap();
    assert_eq!(found["invoice"]["no"], "A-1");
    assert!(data.contains(&format!("\"total\":{total},")), "{data}");
    assert!(data.contains("2026-12-26"), "{data}");
    assert_eq!(found["invoice"]["note"], serde_json::Value::Null);
    let names: Vec<&str> = found["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Ink", "Paper"]);
}

async fn refused(source: &Source, secret: Option<&str>, queries: &[&str]) {
    for query in queries {
        assert!(
            fetch(source, secret, query, LIMITS).await.is_err(),
            "{query}"
        );
    }
}

/// The connection a variable names, and its password.
fn server(variable: &str) -> Option<(Source, String)> {
    let Ok(written) = std::env::var(variable) else {
        println!("skipped: {variable} is not set");
        return None;
    };
    let connection: Connection = serde_json::from_str(&written).unwrap();
    let password = std::env::var("TYPESMITH_TEST_PASSWORD").unwrap_or_default();
    Some((connection.source, password))
}

#[tokio::test]
async fn sqlite() {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("billing.db");
    rusqlite::Connection::open(&file)
        .unwrap()
        .execute_batch(
            "create table invoices (no text, customer_id integer, total numeric, issued text, note text);
             insert into invoices values ('A-1', 7, 90501.00, '2026-12-26', null);
             create table items (customer_id integer, name text, amount real);
             insert into items values (7, 'Paper', 500.5), (7, 'Ink', 90000.5), (7, 'Free', 0), (8, 'Other', 9);",
        )
        .unwrap();
    let source: Source = serde_json::from_value(serde_json::json!({
        "type": "sqlite", "path": file,
    }))
    .unwrap();
    test(&source, None, LIMITS).await.unwrap();
    check(&read(&source, None, SQL).await, "90501");

    let many = fetch(&source, None, "select name from items", LIMITS)
        .await
        .unwrap();
    assert!(many.truncated);
    assert_eq!(many.value.as_array().unwrap().len(), 3);

    let other = folder.path().join("other.db");
    let attach = format!("attach '{}' as other", other.display());
    refused(
        &source,
        None,
        &[
            "delete from items",
            "with a as (select 1) delete from items",
            "select 1; delete from items",
            "pragma journal_mode = wal",
            &attach,
        ],
    )
    .await;
    assert!(!other.exists());
    let still = fetch(&source, None, "select count(*) as n from items", LIMITS)
        .await
        .unwrap();
    assert_eq!(still.value.to_string(), r#"[{"n":4}]"#);

    let report = Report::parse(
        "connection = \"billing\"\n[queries]\nx = { file = \"q\", rows = \"one\" }",
        |_| Ok("select 1 as a where 1 = 0".into()),
    )
    .unwrap();
    let none = gather(&report, &[], Origin::Saved(&source, None), LIMITS).await;
    assert_eq!(none.unwrap_err().kind, ErrorKind::NoData);
}

#[tokio::test]
async fn mysql() {
    let Some((source, password)) = server("TYPESMITH_TEST_MYSQL") else {
        return;
    };
    let secret = Some(password.as_str());
    test(&source, secret, LIMITS).await.unwrap();
    check(&read(&source, secret, SQL).await, "90501.00");
    refused(
        &source,
        secret,
        &[
            "delete from items",
            "drop table items",
            "with a as (select 1) delete from items",
            "select 1; delete from items",
        ],
    )
    .await;
    let still = fetch(&source, secret, "select count(*) as n from items", LIMITS)
        .await
        .unwrap();
    assert_eq!(still.value.to_string(), r#"[{"n":4}]"#);
}

#[tokio::test]
async fn sqlserver() {
    let Some((source, password)) = server("TYPESMITH_TEST_SQLSERVER") else {
        return;
    };
    let secret = Some(password.as_str());
    test(&source, secret, LIMITS).await.unwrap();
    check(&read(&source, secret, SQL).await, "90501.00");
    let many = fetch(&source, secret, "select name from items", LIMITS)
        .await
        .unwrap();
    assert!(many.truncated);
    // A statement that writes after a select is rolled back.
    for after in ["delete from items", "drop table items"] {
        let query = format!("select 1 as a {after}");
        let _ = fetch(&source, secret, &query, LIMITS).await;
    }
    refused(&source, secret, &["delete from items", "exec sp_who"]).await;
    let still = fetch(&source, secret, "select count(*) as n from items", LIMITS)
        .await
        .unwrap();
    assert_eq!(still.value.to_string(), r#"[{"n":4}]"#);
}

#[tokio::test]
async fn oracle() {
    let Some((source, password)) = server("TYPESMITH_TEST_ORACLE") else {
        return;
    };
    let secret = Some(password.as_str());
    test(&source, secret, LIMITS).await.unwrap();
    // Oracle drops the trailing zeros of a number.
    check(&read(&source, secret, SQL).await, "90501");
    let many = fetch(&source, secret, "select name from items", LIMITS)
        .await
        .unwrap();
    assert!(many.truncated);
    refused(
        &source,
        secret,
        &[
            "delete from items",
            "drop table items",
            "begin delete from items; end",
            "select * from items for update",
        ],
    )
    .await;
    let still = fetch(&source, secret, "select count(*) as n from items", LIMITS)
        .await
        .unwrap();
    assert_eq!(still.value.to_string(), r#"[{"n":4}]"#);
}

#[tokio::test]
async fn mongodb() {
    let Some((source, password)) = server("TYPESMITH_TEST_MONGODB") else {
        return;
    };
    let secret = Some(password.as_str());
    test(&source, secret, LIMITS).await.unwrap();
    let pipelines = [
        (
            "invoice",
            r#"{"collection": "invoices", "pipeline": [{"$match": {"no": :no}}, {"$project": {"_id": 0}}]}"#,
        ),
        (
            "items",
            r#"{"collection": "items", "pipeline": [
                {"$match": {"customer_id": :invoice.customer_id, "amount": {"$gt": :least}}},
                {"$sort": {"name": 1}},
                {"$project": {"_id": 0, "name": 1, "amount": 1}}]}"#,
        ),
    ];
    check(&read(&source, secret, pipelines).await, "90501.00");
    refused(
        &source,
        secret,
        &[
            r#"{"collection": "items", "pipeline": [{"$out": "stolen"}]}"#,
            r#"{"collection": "items", "pipeline": [{"$merge": "stolen"}]}"#,
            "select * from items",
        ],
    )
    .await;
}
