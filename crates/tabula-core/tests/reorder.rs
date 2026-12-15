mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::{Value, json};
use sqlx::PgPool;

fn names(list: &Value, project: Option<&str>) -> Vec<String> {
    list.as_array()
        .unwrap()
        .iter()
        .filter(|x| project.is_none_or(|p| x["projectId"] == p))
        .map(|x| x["name"].as_str().unwrap().to_owned())
        .collect()
}

#[sqlx::test]
async fn projects_and_tables_move_next_to_their_siblings(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let mut ids = Vec::new();
    for name in ["Sales", "Hiring", "Content"] {
        ids.push(
            app.create_project(&admin, name).await["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let mv = |path: String, body: Value| {
        let app = &app;
        let admin = &admin;
        async move { app.call(Method::POST, &path, Some(body), Some(admin)).await }
    };

    let res = mv(
        format!("/api/projects/{}/move", ids[2]),
        json!({ "before": ids[0] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);
    let ws = app.get("/api/workspace", Some(&admin)).await.body;
    assert_eq!(names(&ws["projects"], None), ["Content", "Sales", "Hiring"]);

    mv(format!("/api/projects/{}/move", ids[2]), json!({})).await;
    let ws = app.get("/api/workspace", Some(&admin)).await.body;
    assert_eq!(names(&ws["projects"], None), ["Sales", "Hiring", "Content"]);

    // Many moves into the same gap renumber instead of running out of room.
    for _ in 0..80 {
        let res = mv(
            format!("/api/projects/{}/move", ids[2]),
            json!({ "after": ids[0] }),
        )
        .await;
        assert_eq!(res.status, StatusCode::NO_CONTENT);
        mv(
            format!("/api/projects/{}/move", ids[1]),
            json!({ "after": ids[0] }),
        )
        .await;
    }
    let ws = app.get("/api/workspace", Some(&admin)).await.body;
    assert_eq!(names(&ws["projects"], None), ["Sales", "Hiring", "Content"]);

    let mut tables = Vec::new();
    for name in ["Clients", "Deals", "Invoices"] {
        tables.push(
            app.create_table(&admin, &ids[0], name).await["table"]["id"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    let roles = app.create_table(&admin, &ids[1], "Roles").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    mv(
        format!("/api/tables/{}/move", tables[0]),
        json!({ "after": tables[2] }),
    )
    .await;
    let ws = app.get("/api/workspace", Some(&admin)).await.body;
    assert_eq!(
        names(&ws["tables"], Some(&ids[0])),
        ["Deals", "Invoices", "Clients"]
    );

    // Tables only move within their project.
    let res = mv(
        format!("/api/tables/{}/move", tables[0]),
        json!({ "before": roles }),
    )
    .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
    assert_eq!(res.body["error"]["path"], "before");
    let res = mv("/api/tables/tbl_nope/move".into(), json!({})).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn fields_and_views_move_within_their_table(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Sales").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let schema = app.create_table(&admin, &project, "Deals").await;
    let table = schema["table"]["id"].as_str().unwrap().to_owned();
    let other = app.create_table(&admin, &project, "Clients").await;
    let mv = |path: String, body: Value| {
        let app = &app;
        let admin = &admin;
        async move { app.call(Method::POST, &path, Some(body), Some(admin)).await }
    };
    let schema_of = || {
        let app = &app;
        let admin = &admin;
        let table = &table;
        async move {
            app.get(&format!("/api/tables/{table}"), Some(admin))
                .await
                .body
        }
    };

    let mut fields = Vec::new();
    for name in ["Stage", "Value", "Closes"] {
        let f = app
            .add_field(&admin, &table, json!({ "name": name, "type": "text" }))
            .await;
        fields.push(f["id"].as_str().unwrap().to_owned());
    }
    let before: Vec<String> = names(&schema_of().await["fields"], None);
    let primary = before[0].clone();
    assert_eq!(&before[before.len() - 3..], ["Stage", "Value", "Closes"]);

    let res = mv(
        format!("/api/fields/{}/move", fields[2]),
        json!({ "before": fields[0] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);
    let after = names(&schema_of().await["fields"], None);
    assert_eq!(&after[after.len() - 3..], ["Closes", "Stage", "Value"]);
    assert_eq!(after[0], primary);

    // Many moves into one gap renumber the table's fields.
    for _ in 0..80 {
        mv(
            format!("/api/fields/{}/move", fields[1]),
            json!({ "after": fields[2] }),
        )
        .await;
        mv(
            format!("/api/fields/{}/move", fields[0]),
            json!({ "after": fields[2] }),
        )
        .await;
    }
    let after = names(&schema_of().await["fields"], None);
    assert_eq!(&after[after.len() - 3..], ["Closes", "Stage", "Value"]);

    // Fields only move next to fields of the same table.
    let foreign = other["fields"][0]["id"].as_str().unwrap();
    let res = mv(
        format!("/api/fields/{}/move", fields[0]),
        json!({ "after": foreign }),
    )
    .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
    assert_eq!(res.body["error"]["path"], "after");
    let res = mv("/api/fields/fld_nope/move".into(), json!({})).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    let mut views = vec![schema["views"][0]["id"].as_str().unwrap().to_owned()];
    for (name, ty) in [("Board", "kanban"), ("Cards", "gallery")] {
        let res = app
            .call(
                Method::POST,
                &format!("/api/tables/{table}/views"),
                Some(json!({ "name": name, "type": ty })),
                Some(&admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        views.push(res.body["id"].as_str().unwrap().to_owned());
    }
    let first = names(&schema_of().await["views"], None)[0].clone();
    let res = mv(format!("/api/views/{}/move", views[0]), json!({})).await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);
    let res = mv(
        format!("/api/views/{}/move", views[2]),
        json!({ "before": views[1] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);
    assert_eq!(
        names(&schema_of().await["views"], None),
        ["Cards", "Board", first.as_str()]
    );
    // The workspace lists views in the same order, for Home and the sidebar.
    let ws = app.get("/api/workspace", Some(&admin)).await.body;
    let ws_views: Vec<String> = ws["views"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["tableId"] == table.as_str())
        .map(|v| v["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(ws_views, ["Cards", "Board", first.as_str()]);
    let foreign = other["views"][0]["id"].as_str().unwrap();
    let res = mv(
        format!("/api/views/{}/move", views[0]),
        json!({ "before": foreign }),
    )
    .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);
}
