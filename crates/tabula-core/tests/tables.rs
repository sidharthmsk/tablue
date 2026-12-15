mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::json;
use sqlx::PgPool;

/// An admin, a "Studio ops" project (schema `studio_ops`), and its ID.
async fn studio(app: &TestApp) -> (String, String) {
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Studio ops").await;
    (admin, project["id"].as_str().unwrap().to_owned())
}

async fn columns(app: &TestApp, table: &str) -> Vec<String> {
    app.strings(&format!(
        "SELECT column_name::text FROM information_schema.columns
         WHERE table_schema = 'studio_ops' AND table_name = '{table}' ORDER BY ordinal_position"
    ))
    .await
    .into_iter()
    .flatten()
    .collect()
}

#[sqlx::test]
async fn a_new_table_has_system_columns_a_name_field_and_a_grid_view(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let schema = app.create_table(&admin, &project, "Invoices").await;

    assert_eq!(schema["table"]["name"], "Invoices");
    assert_eq!(schema["table"]["projectId"], project.as_str());
    assert!(schema["table"]["id"].as_str().unwrap().starts_with("tbl_"));
    let fields = schema["fields"].as_array().unwrap();
    assert_eq!(fields.len(), 1);
    assert_eq!(fields[0]["name"], "Name");
    assert_eq!(fields[0]["type"], "text");
    assert_eq!(fields[0]["primary"], true);
    assert_eq!(fields[0]["broken"], false);
    let views = schema["views"].as_array().unwrap();
    assert_eq!(views.len(), 1);
    assert_eq!(views[0]["name"], "Grid");
    assert_eq!(views[0]["type"], "grid");
    assert_eq!(
        views[0]["config"],
        json!({ "hidden": [], "widths": {}, "rowHeight": "short",
                "filter": null, "sort": [], "group": null, "footer": {},
                "stack": null, "cardFields": [], "hiddenStacks": [], "automations": [],
                "unassigned": false, "cover": null, "dateField": null, "form": null })
    );

    assert_eq!(
        columns(&app, "invoices").await,
        [
            "_id",
            "_order",
            "_created_at",
            "_created_by",
            "_created_token",
            "_updated_at",
            "name"
        ]
    );
    let indexes = app
        .strings("SELECT indexdef FROM pg_indexes WHERE schemaname = 'studio_ops' AND tablename = 'invoices'")
        .await;
    assert!(
        indexes.iter().flatten().any(|d| d.contains("(_order)")),
        "{indexes:?}"
    );
    assert!(
        indexes.iter().flatten().any(|d| d.contains("(name)")),
        "{indexes:?}"
    );

    let id = schema["table"]["id"].as_str().unwrap();
    let res = app.get(&format!("/api/tables/{id}"), Some(&admin)).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(res.body, schema);
}

#[sqlx::test]
async fn updated_at_moves_on_every_update_including_psql(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    app.create_table(&admin, &project, "Invoices").await;
    app.sql("INSERT INTO studio_ops.invoices (_id, _order, name, _updated_at) VALUES ('rec_1', 1, 'A', '2000-01-01')")
        .await;
    app.sql("UPDATE studio_ops.invoices SET name = 'B'").await;
    let fresh = app
        .strings(
            "SELECT (_updated_at > now() - interval '1 minute')::text FROM studio_ops.invoices",
        )
        .await;
    assert_eq!(fresh, [Some("true".to_owned())]);
}

#[sqlx::test]
async fn table_names_are_unique_and_postgres_names_get_suffixes(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    app.create_table(&admin, &project, "Invoices").await;
    let res = app
        .call(
            Method::POST,
            &format!("/api/projects/{project}/tables"),
            Some(json!({ "name": "INVOICES" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT);
    assert_eq!(res.code(), "name_taken");

    app.create_table(&admin, &project, "Invoices!").await;
    assert_eq!(columns(&app, "invoices_2").await.len(), 7);
}

#[sqlx::test]
async fn renaming_a_table_renames_it_in_postgres(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let id = app.create_table(&admin, &project, "Invoices").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/tables/{id}"),
            Some(json!({ "name": "Bills" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["name"], "Bills");
    assert!(columns(&app, "invoices").await.is_empty());
    assert_eq!(columns(&app, "bills").await.len(), 7);
}

#[sqlx::test]
async fn schema_changes_fail_fast_when_the_table_is_busy(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let (admin, project) = studio(&app).await;
    let id = app.create_table(&admin, &project, "Invoices").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let mut other = pool.begin().await.unwrap();
    sqlx::query("LOCK TABLE studio_ops.invoices IN ACCESS EXCLUSIVE MODE")
        .execute(&mut *other)
        .await
        .unwrap();
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/tables/{id}"),
            Some(json!({ "name": "Bills" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.text);
    assert_eq!(res.code(), "table_busy");
    other.rollback().await.unwrap();
}

#[sqlx::test]
async fn deleting_a_table_drops_it(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let id = app.create_table(&admin, &project, "Invoices").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let res = app
        .call(
            Method::DELETE,
            &format!("/api/tables/{id}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
    assert!(columns(&app, "invoices").await.is_empty());
    assert_eq!(
        app.get(&format!("/api/tables/{id}"), Some(&admin))
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[sqlx::test]
async fn a_new_table_starts_with_three_empty_records(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let admin_id = app.get("/api/me", Some(&admin)).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.create_table_with_starter_rows(&admin, &project, "Invoices")
        .await;

    let rows = app
        .strings(
            "SELECT format('%s %s %s %s', left(_id, 4), length(_id), _order, coalesce(name, 'null'))
             FROM studio_ops.invoices ORDER BY _order",
        )
        .await;
    assert_eq!(
        rows,
        ["rec_ 16 1 null", "rec_ 16 2 null", "rec_ 16 3 null"].map(|r| Some(r.to_owned()))
    );
    let creators = app
        .strings("SELECT DISTINCT _created_by FROM studio_ops.invoices")
        .await;
    assert_eq!(creators, [Some(admin_id)]);
}

async fn workspace_table(app: &TestApp, admin: &str, id: &str) -> serde_json::Value {
    let ws = app.get("/api/workspace", Some(admin)).await;
    ws.body["tables"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["id"] == id)
        .unwrap()
        .clone()
}

#[sqlx::test]
async fn a_table_keeps_sets_and_removes_its_icon(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let res = app
        .call(
            Method::POST,
            &format!("/api/projects/{project}/tables"),
            Some(json!({ "name": "Expenses", "icon": { "kind": "glyph", "bits": "111/010/010" } })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let id = res.body["table"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        res.body["table"]["icon"],
        json!({ "kind": "glyph", "bits": "111010010" })
    );
    assert_eq!(
        workspace_table(&app, &admin, &id).await["icon"],
        json!({ "kind": "glyph", "bits": "111010010" })
    );

    let patch = |body: serde_json::Value| {
        let (app, admin, id) = (&app, &admin, &id);
        async move {
            app.call(
                Method::PATCH,
                &format!("/api/tables/{id}"),
                Some(body),
                Some(admin),
            )
            .await
        }
    };
    // Renaming leaves the icon alone.
    let res = patch(json!({ "name": "Spending" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["icon"]["bits"], "111010010");

    let res = patch(json!({ "icon": { "kind": "glyph", "bits": "200111222" } })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["icon"],
        json!({ "kind": "glyph", "bits": "200111222" })
    );
    assert_eq!(res.body["name"], "Spending");

    let res = patch(json!({ "icon": null })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["icon"], serde_json::Value::Null);
    assert_eq!(
        workspace_table(&app, &admin, &id).await["icon"],
        serde_json::Value::Null
    );
}

#[sqlx::test]
async fn a_table_takes_only_a_glyph_icon(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let emoji = json!({ "kind": "emoji", "value": "💰" });
    let named = json!({ "kind": "icon", "name": "star" });
    for icon in [&emoji, &named] {
        let res = app
            .call(
                Method::POST,
                &format!("/api/projects/{project}/tables"),
                Some(json!({ "name": "Expenses", "icon": icon })),
                Some(&admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{icon}: {}", res.text);
        assert_eq!(res.body["error"]["path"], "icon");
    }
    let schema = app.create_table(&admin, &project, "Expenses").await;
    let id = schema["table"]["id"].as_str().unwrap();
    for icon in [&emoji, &named] {
        let res = app
            .call(
                Method::PATCH,
                &format!("/api/tables/{id}"),
                Some(json!({ "icon": icon })),
                Some(&admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{icon}: {}", res.text);
        assert_eq!(res.body["error"]["path"], "icon");
    }
}

#[sqlx::test]
async fn a_bad_table_icon_is_refused(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    for icon in [
        json!({ "kind": "emoji", "value": "" }),
        json!({ "kind": "emoji", "value": "abc" }),
        json!({ "kind": "icon", "name": "../x" }),
        json!({ "kind": "sticker", "value": "x" }),
        json!({ "kind": "glyph", "bits": "000000000" }),
        json!({ "kind": "glyph", "bits": "12" }),
    ] {
        let res = app
            .call(
                Method::POST,
                &format!("/api/projects/{project}/tables"),
                Some(json!({ "name": "Expenses", "icon": icon })),
                Some(&admin),
            )
            .await;
        assert!(
            res.status.is_client_error(),
            "{icon}: {} {}",
            res.status,
            res.text
        );
    }
    assert!(
        app.get("/api/workspace", Some(&admin)).await.body["tables"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[sqlx::test]
async fn a_table_moves_to_another_project_with_its_records(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let id = app.create_table(&admin, &project, "Invoices").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // A link to itself moves too: its junction table belongs to the table.
    app.add_field(
        &admin,
        &id,
        json!({ "name": "Replaces", "type": "link",
                "options": { "linkTableId": id, "single": false } }),
    )
    .await;
    app.sql("INSERT INTO studio_ops.invoices (_id, _order, name) VALUES ('rec_1', 1, 'Acme')")
        .await;
    app.sql("INSERT INTO studio_ops.invoices__replaces (_from, _to, _order) VALUES ('rec_1', 'rec_1', 1)")
        .await;
    let other = app.create_project(&admin, "Finance").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.create_table(&admin, &other, "Expenses").await;

    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{id}/move-to-project"),
            Some(json!({ "projectId": other })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["projectId"], other.as_str());
    // It lands after the tables the project already had.
    assert_eq!(res.body["order"], 2.0);

    assert_eq!(app.qualified(&id).await, "finance.invoices");
    assert_eq!(
        app.strings("SELECT name FROM finance.invoices").await,
        [Some("Acme".to_owned())]
    );
    assert_eq!(
        app.strings("SELECT _to FROM finance.invoices__replaces")
            .await,
        [Some("rec_1".to_owned())]
    );
    let left = app
        .strings("SELECT tablename::text FROM pg_tables WHERE schemaname = 'studio_ops'")
        .await;
    assert!(left.is_empty(), "{left:?}");
    assert_eq!(
        workspace_table(&app, &admin, &id).await["projectId"],
        other.as_str()
    );
}

#[sqlx::test]
async fn a_linked_table_stays_in_its_project(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let clients = app.create_table(&admin, &project, "Clients").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let invoices = app.create_table(&admin, &project, "Invoices").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.add_field(
        &admin,
        &invoices,
        json!({ "name": "Client", "type": "link",
                "options": { "linkTableId": clients, "single": true } }),
    )
    .await;
    let other = app.create_project(&admin, "Finance").await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Both ends of a link stay: the table it points at, and the table that points at it.
    for (table, linked) in [(&clients, "Invoices"), (&invoices, "Clients")] {
        let res = app
            .call(
                Method::POST,
                &format!("/api/tables/{table}/move-to-project"),
                Some(json!({ "projectId": other })),
                Some(&admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.text);
        assert_eq!(res.code(), "table_linked");
        let message = res.body["error"]["message"].as_str().unwrap();
        assert!(message.contains(linked), "{message}");
    }
    assert_eq!(app.qualified(&clients).await, "studio_ops.clients");
    assert_eq!(app.qualified(&invoices).await, "studio_ops.invoices");
}

#[sqlx::test]
async fn a_table_does_not_move_onto_a_table_of_its_name(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let id = app.create_table(&admin, &project, "Invoices").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let other = app.create_project(&admin, "Finance").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.create_table(&admin, &other, "Invoices").await;

    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{id}/move-to-project"),
            Some(json!({ "projectId": other })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.text);
    assert_eq!(res.code(), "name_taken");
    assert_eq!(app.qualified(&id).await, "studio_ops.invoices");
}

#[sqlx::test]
async fn a_table_an_app_uses_stays_in_its_project(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, project) = studio(&app).await;
    let id = app.create_table(&admin, &project, "Invoices").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // An app of the project granting the table, as the app editor saves it.
    app.sql(&format!(
        "INSERT INTO tabula.apps (id, project_id, name, current_version, \"order\")
         VALUES ('app_cash001', '{project}', 'Cash flow', 1, 1)"
    ))
    .await;
    app.sql(&format!(
        "INSERT INTO tabula.app_grants (app_id, table_id, level, fields)
         VALUES ('app_cash001', '{id}', 'read', '{{}}')"
    ))
    .await;
    let other = app.create_project(&admin, "Finance").await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{id}/move-to-project"),
            Some(json!({ "projectId": other })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT, "{}", res.text);
    assert_eq!(res.code(), "table_in_app");
    let message = res.body["error"]["message"].as_str().unwrap();
    assert!(message.contains("Cash flow"), "{message}");
    assert_eq!(app.qualified(&id).await, "studio_ops.invoices");
}
