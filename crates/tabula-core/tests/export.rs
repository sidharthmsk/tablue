mod common;

use axum::http::{StatusCode, header};
use common::TestApp;
use serde_json::json;
use sqlx::PgPool;

impl TestApp {
    async fn grid_view(&self, table: &str) -> String {
        self.strings(&format!(
            "SELECT id FROM tabula.views WHERE table_id = '{table}' ORDER BY \"order\" LIMIT 1"
        ))
        .await[0]
            .clone()
            .unwrap()
    }
}

#[sqlx::test]
async fn a_view_exports_what_it_shows(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let view = app.grid_view(&inv.table).await;
    let q = app.qualified(&inv.table).await;
    app.sql(&format!(
        "UPDATE {q} SET notes = E'Said \"hi\", then\\nleft — café ☕' WHERE _id = 'rec_2'"
    ))
    .await;
    let path = format!("/api/views/{view}/export.csv");

    let res = app.get(&path, None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    let res = app
        .get("/api/views/viw_nope/export.csv", Some(&inv.admin))
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    let res = app.get(&path, Some(&inv.member)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.headers[header::CONTENT_TYPE], "text/csv; charset=utf-8");
    assert_eq!(
        res.headers[header::CONTENT_DISPOSITION],
        "attachment; filename=\"Invoices - Grid.csv\"; filename*=UTF-8''Invoices%20-%20Grid.csv"
    );
    assert_eq!(
        res.text,
        "Name,Notes,Amount,Status,Issued,Done,Owner,Client,Contacts,Email\r\n\
         INV-1,Rush job,42000.00,Paid,2025-09-01,true,Ada Lovelace,Kestrel Labs,\"Monsoon Coffee, Kestrel Labs\",a@x.com\r\n\
         INV-2,\"Said \"\"hi\"\", then\nleft — café ☕\",18500.50,Sent,2025-09-03,false,Grace Hopper,Monsoon Coffee,,\r\n\
         inv-3,,,,,false,,,,\r\n\
         50% off_,rush,38000.00,Overdue,2025-10-01,true,Ada Lovelace,Untitled,Untitled,\r\n\
         ,,0.00,Draft,2025-09-01,false,,Kestrel Labs,,\r\n"
    );

    // The view's filter, sort and hidden fields, a group, and the search box.
    let res = app
        .call(
            axum::http::Method::PATCH,
            &format!("/api/views/{view}"),
            Some(json!({ "config": {
                "filter": { (inv.f("status")): { "isNot": "Draft" } },
                "sort": [{ "field": inv.f("amount"), "dir": "desc" }],
                "hidden": [inv.f("notes"), inv.f("contacts"), inv.f("email"), inv.f("owner")],
                "group": inv.f("done"),
            } })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let res = app.get(&format!("{path}?bom=true"), Some(&inv.admin)).await;
    assert_eq!(
        res.text,
        "\u{feff}Name,Amount,Status,Issued,Done,Client\r\n\
         INV-2,18500.50,Sent,2025-09-03,false,Monsoon Coffee\r\n\
         inv-3,,,,false,\r\n\
         INV-1,42000.00,Paid,2025-09-01,true,Kestrel Labs\r\n\
         50% off_,38000.00,Overdue,2025-10-01,true,Untitled\r\n"
    );
    let res = app
        .get(&format!("{path}?search=kestrel"), Some(&inv.admin))
        .await;
    assert_eq!(
        res.text,
        "Name,Amount,Status,Issued,Done,Client\r\n\
         INV-1,42000.00,Paid,2025-09-01,true,Kestrel Labs\r\n"
    );
}

#[sqlx::test]
async fn big_tables_stream_in_batches(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let view = app.grid_view(&inv.table).await;
    let q = app.qualified(&inv.table).await;
    app.sql(&format!(
        "INSERT INTO {q} (_id, _order, name, client)
         SELECT 'rec_n' || i, 100 + i, 'Row ' || i, 'rec_c2' FROM generate_series(1, 1234) AS i"
    ))
    .await;
    let res = app
        .get(&format!("/api/views/{view}/export.csv"), Some(&inv.admin))
        .await;
    assert_eq!(res.status, StatusCode::OK);
    let lines: Vec<&str> = res.text.split("\r\n").collect();
    // Header, five fixture rows, 1,234 more, and the empty string after the last CRLF.
    assert_eq!(lines.len(), 1 + 5 + 1234 + 1);
    assert_eq!(lines[1 + 5 + 1233], "Row 1234,,,,,false,,Monsoon Coffee,,");
}
