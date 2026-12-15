mod common;

use axum::http::StatusCode;
use common::TestApp;
use sqlx::PgPool;

#[sqlx::test]
async fn the_gallery_lists_the_three_templates(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let res = app.get("/api/templates", Some(&admin)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let keys: Vec<&str> = res
        .body
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["key"].as_str().unwrap())
        .collect();
    assert_eq!(keys, ["todo", "notes", "habits"]);
    let habits = &res.body[2];
    assert_eq!(habits["name"], "Habits");
    assert_eq!(habits["tables"][1]["name"], "Check-ins");
    assert_eq!(habits["tables"][1]["fields"][0]["type"], "link");
    assert!(habits["source"].is_null(), "the gallery has no source");
}

#[sqlx::test]
async fn the_gallery_needs_a_session(pool: PgPool) {
    let app = TestApp::new(pool);
    let res = app.get("/api/templates", None).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

use axum::http::Method;
use common::TestResponse;
use serde_json::{Value, json};

async fn project(app: &TestApp, admin: &str) -> String {
    app.create_project(admin, "Life").await["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn install(app: &TestApp, admin: &str, project: &str, key: &str) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/projects/{project}/templates/{key}"),
        None,
        Some(admin),
    )
    .await
}

/// The project's tables in order, as the workspace lists them.
async fn tables(app: &TestApp, admin: &str, project: &str) -> Vec<Value> {
    let ws = app.get("/api/workspace", Some(admin)).await;
    ws.body["tables"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["projectId"] == project)
        .cloned()
        .collect()
}

async fn fields(app: &TestApp, admin: &str, table: &str) -> Vec<Value> {
    let schema = app.get(&format!("/api/tables/{table}"), Some(admin)).await;
    schema.body["fields"].as_array().unwrap().clone()
}

#[sqlx::test]
async fn installing_tasks_creates_its_table_fields_and_a_granted_app(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = project(&app, &admin).await;

    let res = install(&app, &admin, &project, "todo").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["name"], "Tasks");
    assert_eq!(res.body["projectId"], project.as_str());
    assert_eq!(res.body["currentVersion"], 1);
    assert_eq!(res.body["icon"], json!({ "kind": "emoji", "value": "✅" }));
    assert_eq!(res.body["report"]["ok"], true);
    assert!(res.body["id"].as_str().unwrap().starts_with("app_"));

    let made = tables(&app, &admin, &project).await;
    assert_eq!(made.len(), 1);
    let table = made[0]["id"].as_str().unwrap();
    assert_eq!(made[0]["name"], "Tasks");
    assert_eq!(made[0]["icon"]["bits"], "011011011");

    let made_fields = fields(&app, &admin, table).await;
    let names: Vec<&str> = made_fields
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Name", "List", "Done", "Due"]);
    assert_eq!(made_fields[0]["primary"], true);
    let list = &made_fields[1];
    assert_eq!(list["type"], "singleSelect");
    assert_eq!(
        list["options"]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c["name"].as_str().unwrap(), c["color"].as_str().unwrap()))
            .collect::<Vec<_>>(),
        [("Now", "green"), ("Today", "yellow"), ("Later", "purple")]
    );
    assert_eq!(made_fields[2]["type"], "checkbox");
    assert_eq!(made_fields[3]["type"], "date");

    // Write on every field of the table it made.
    let grant = &res.body["access"][table];
    assert_eq!(grant["level"], "write");
    let granted: Vec<&str> = grant["fields"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f.as_str().unwrap())
        .collect();
    let all: Vec<&str> = made_fields
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert_eq!(granted, all);

    // Schema only: no starter rows.
    let rows = app
        .call(
            Method::POST,
            &format!("/api/tables/{table}/records/query"),
            Some(json!({})),
            Some(&admin),
        )
        .await;
    assert_eq!(rows.body["total"], 0);
}

#[sqlx::test]
async fn installing_notes_creates_the_body_and_folder(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = project(&app, &admin).await;

    let res = install(&app, &admin, &project, "notes").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["name"], "Notes");

    let made = tables(&app, &admin, &project).await;
    assert_eq!(made.len(), 1);
    let made_fields = fields(&app, &admin, made[0]["id"].as_str().unwrap()).await;
    let names: Vec<&str> = made_fields
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["Name", "Body", "Folder"]);
    assert_eq!(made_fields[1]["type"], "longText");
    assert_eq!(made_fields[2]["type"], "singleSelect");
    assert_eq!(
        made_fields[2]["options"]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Inbox", "Work", "Personal"]
    );
    assert_eq!(res.body["access"].as_object().unwrap().len(), 1);
}

#[sqlx::test]
async fn installing_habits_creates_two_tables_and_points_the_link_at_the_habits(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = project(&app, &admin).await;

    let res = install(&app, &admin, &project, "habits").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["name"], "Habits");
    assert_eq!(res.body["icon"]["value"], "🌱");

    let made = tables(&app, &admin, &project).await;
    let names: Vec<&str> = made.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Habits", "Check-ins"]);
    let habits = made[0]["id"].as_str().unwrap();
    let checkins = made[1]["id"].as_str().unwrap();

    let habit_fields = fields(&app, &admin, habits).await;
    let habit_names: Vec<&str> = habit_fields
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(habit_names, ["Name", "Group", "Priority"]);
    assert_eq!(
        habit_fields[2]["options"]["choices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| (c["name"].as_str().unwrap(), c["color"].as_str().unwrap()))
            .collect::<Vec<_>>(),
        [("High", "red"), ("Medium", "yellow"), ("Low", "gray")]
    );

    let checkin_fields = fields(&app, &admin, checkins).await;
    let checkin_names: Vec<&str> = checkin_fields
        .iter()
        .map(|f| f["name"].as_str().unwrap())
        .collect();
    assert_eq!(checkin_names, ["Name", "Habit", "Day"]);
    let link = &checkin_fields[1];
    assert_eq!(link["type"], "link");
    assert_eq!(link["options"]["single"], true);
    assert_eq!(link["options"]["linkTableId"], habits);
    assert_eq!(checkin_fields[2]["type"], "date");

    // Both tables are granted, every field, at write.
    let access = res.body["access"].as_object().unwrap();
    assert_eq!(access.len(), 2);
    for (table, grant) in access {
        assert_eq!(grant["level"], "write");
        let ids = fields(&app, &admin, table).await;
        let all: Vec<&str> = ids.iter().map(|f| f["id"].as_str().unwrap()).collect();
        let granted: Vec<&str> = grant["fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|f| f.as_str().unwrap())
            .collect();
        assert_eq!(granted, all, "{table}");
    }

    // One app, v1, and the empty tables can be read through it.
    let ws = app.get("/api/workspace", Some(&admin)).await;
    let apps = ws.body["apps"].as_array().unwrap();
    assert_eq!(apps.len(), 1);
    assert_eq!(apps[0]["name"], "Habits");
    for table in [habits, checkins] {
        let rows = app
            .call(
                Method::POST,
                &format!("/api/tables/{table}/records/query"),
                Some(json!({})),
                Some(&admin),
            )
            .await;
        assert_eq!(rows.body["total"], 0);
    }
}

#[sqlx::test]
async fn a_second_install_numbers_the_tables(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = project(&app, &admin).await;
    let one = install(&app, &admin, &project, "todo").await;
    assert_eq!(one.status, StatusCode::OK, "{}", one.text);
    let two = install(&app, &admin, &project, "todo").await;
    assert_eq!(two.status, StatusCode::OK, "{}", two.text);
    assert_ne!(one.body["id"], two.body["id"], "a second app");

    let made = tables(&app, &admin, &project).await;
    let names: Vec<&str> = made.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Tasks", "Tasks 2"]);

    let ws = app.get("/api/workspace", Some(&admin)).await;
    let apps: Vec<&Value> = ws.body["apps"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["projectId"] == project.as_str())
        .collect();
    assert_eq!(apps.len(), 2);
    assert_eq!(apps[0]["name"], "Tasks");
    assert_eq!(apps[1]["name"], "Tasks");
}

#[sqlx::test]
async fn an_unknown_template_or_project_is_a_404(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = project(&app, &admin).await;

    let res = install(&app, &admin, &project, "nope").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(res.code(), "not_found");

    let res = install(&app, &admin, "prj_gone0000", "todo").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(res.code(), "not_found");
    assert!(tables(&app, &admin, &project).await.is_empty());

    let res = app
        .call(
            Method::POST,
            &format!("/api/projects/{project}/templates/todo"),
            None,
            None,
        )
        .await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
}

/// Migration 0018 itself, run against a database that still holds the old
/// constraint, the body table and one view of each removed type.
#[sqlx::test]
async fn the_migration_turns_old_views_into_a_list_and_a_grid(pool: PgPool) {
    let app = TestApp::new(pool.clone());
    let admin = app.setup_admin().await;
    let project = project(&app, &admin).await;
    let schema = app.create_table(&admin, &project, "Docs").await;
    let table = schema["table"]["id"].as_str().unwrap();

    // The pre-0018 world: both view types allowed, the body store, one of each view.
    app.sql("ALTER TABLE tabula.views DROP CONSTRAINT views_type_check")
        .await;
    app.sql(
        "ALTER TABLE tabula.views ADD CONSTRAINT views_type_check
         CHECK (type IN ('grid', 'kanban', 'form', 'gallery', 'calendar', 'todo', 'list', 'notes'))",
    )
    .await;
    app.sql(
        "CREATE TABLE tabula.record_bodies (
           table_id text NOT NULL REFERENCES tabula.tables(id) ON DELETE CASCADE,
           record_id text NOT NULL,
           body text NOT NULL,
           plain text NOT NULL,
           updated_at timestamptz NOT NULL DEFAULT now(),
           updated_by text REFERENCES tabula.users(id) ON DELETE SET NULL,
           PRIMARY KEY (table_id, record_id)
         )",
    )
    .await;
    app.sql(&format!(
        "INSERT INTO tabula.views (id, table_id, name, type, \"order\") VALUES
           ('viw_todo01', '{table}', 'Todo', 'todo', 2),
           ('viw_note01', '{table}', 'Notes', 'notes', 3)"
    ))
    .await;

    sqlx::raw_sql(include_str!("../migrations/0018_remove_todo_and_notes.sql"))
        .execute(&pool)
        .await
        .unwrap();

    let types = app
        .strings(&format!(
            "SELECT type FROM tabula.views WHERE table_id = '{table}' ORDER BY \"order\""
        ))
        .await;
    assert_eq!(
        types,
        [
            Some("grid".to_owned()),
            Some("list".to_owned()),
            Some("grid".to_owned())
        ],
        "saved views keep their place as the nearest plain view"
    );
    let bodies: Option<String> =
        sqlx::query_scalar("SELECT to_regclass('tabula.record_bodies')::text")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(bodies, None, "the body table is gone");

    // The removed types can't come back.
    let refused = sqlx::query(
        "INSERT INTO tabula.views (id, table_id, name, type, \"order\")
         VALUES ('viw_todo02', $1, 'Todo again', 'todo', 4)",
    )
    .bind(table)
    .execute(&pool)
    .await;
    assert!(refused.is_err());
}
