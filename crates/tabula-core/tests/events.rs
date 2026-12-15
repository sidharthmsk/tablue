mod common;

use std::{sync::Arc, time::Duration};

use axum::http::{Method, StatusCode};
use common::{TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::{PgPool, postgres::PgPoolOptions};
use tabula_core::{ChangeEvent, Events};

#[sqlx::test]
async fn the_stream_needs_a_session(pool: PgPool) {
    let app = TestApp::new(pool);
    let res = app.get("/api/events", None).await;
    assert_eq!(
        (res.status, res.code()),
        (StatusCode::UNAUTHORIZED, "unauthenticated")
    );
}

#[sqlx::test]
async fn the_change_listener_does_not_consume_the_request_pool(pool: PgPool) {
    let options = (*pool.connect_options()).clone();
    let pool = PgPoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_millis(250))
        .connect_with(options)
        .await
        .unwrap();
    let events = Arc::new(Events::new());
    events.start(pool.clone());
    events.ready().await;

    let acquired = tokio::time::timeout(Duration::from_secs(1), pool.acquire()).await;
    assert!(
        matches!(acquired, Ok(Ok(_))),
        "the listener held the only request connection: {acquired:?}"
    );
    drop(acquired);
    pool.close().await;
}

#[sqlx::test]
async fn notifications_reach_every_open_stream(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let mut a = app.events(&admin).await;
    let mut b = app.events(&admin).await;
    app.sql(r#"SELECT pg_notify('tabula_changes', '{"kind":"workspace"}')"#)
        .await;
    assert_eq!(a.next().await, json!({ "kind": "workspace" }));
    assert_eq!(b.next().await, json!({ "kind": "workspace" }));

    // Someone's stray NOTIFY is dropped, not forwarded.
    app.sql("SELECT pg_notify('tabula_changes', 'nonsense')")
        .await;
    a.quiet().await;
}

#[sqlx::test]
async fn a_stream_that_falls_behind_is_told_to_resync(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let mut events = app.events(&admin).await;
    for _ in 0..1_100 {
        app.hub.publish(ChangeEvent::Workspace);
    }
    assert_eq!(events.next().await, json!({ "kind": "resync" }));
    assert_eq!(events.next().await, json!({ "kind": "workspace" }));
}

#[sqlx::test]
async fn a_dropped_listener_reconnects_and_asks_for_a_resync(pool: PgPool) {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let mut events = app.events(&admin).await;
    app.sql(
        "SELECT pg_terminate_backend(pid) FROM pg_stat_activity
         WHERE datname = current_database() AND query LIKE 'LISTEN%'",
    )
    .await;
    assert_eq!(events.next().await, json!({ "kind": "resync" }));
    // The resync goes out once LISTEN is back, so a change sent right after
    // it gets through.
    app.sql(r#"SELECT pg_notify('tabula_changes', '{"kind":"workspace"}')"#)
        .await;
    assert_eq!(events.next().await, json!({ "kind": "workspace" }));
}

fn ok(res: TestResponse) -> Value {
    assert!(res.status.is_success(), "{}", res.text);
    res.body
}

#[sqlx::test]
async fn schema_changes_send_events_when_they_commit(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let admin = Some(inv.admin.as_str());
    let t = inv.table.clone();
    let schema = |table: &str| json!({ "kind": "schema", "table": table });
    let workspace = json!({ "kind": "workspace" });
    let mut events = app.events(&inv.admin).await;

    // Fields. A refused change and a dry run send nothing.
    let due = ok(app
        .call(
            Method::POST,
            &format!("/api/tables/{t}/fields"),
            Some(json!({ "name": "Due", "type": "date" })),
            admin,
        )
        .await);
    let due = due["id"].as_str().unwrap().to_owned();
    assert_eq!(events.next().await, schema(&t));
    let taken = app
        .call(
            Method::POST,
            &format!("/api/tables/{t}/fields"),
            Some(json!({ "name": "due", "type": "text" })),
            admin,
        )
        .await;
    assert_eq!(taken.code(), "name_taken");
    ok(app
        .call(
            Method::PATCH,
            &format!("/api/fields/{due}?dryRun=1"),
            Some(json!({ "type": "text" })),
            admin,
        )
        .await);
    events.quiet().await;
    ok(app
        .call(
            Method::PATCH,
            &format!("/api/fields/{due}"),
            Some(json!({ "name": "Due on" })),
            admin,
        )
        .await);
    assert_eq!(events.next().await, schema(&t));
    ok(app
        .call(Method::DELETE, &format!("/api/fields/{due}"), None, admin)
        .await);
    assert_eq!(events.next().await, schema(&t));

    // Views. The workspace lists views (for ⌘K), so creating, renaming and
    // deleting one also sends `workspace`; a config change doesn't.
    let view = ok(app
        .call(
            Method::POST,
            &format!("/api/tables/{t}/views"),
            Some(json!({ "name": "Board", "type": "kanban" })),
            admin,
        )
        .await);
    let view = view["id"].as_str().unwrap().to_owned();
    assert_eq!(events.next().await, schema(&t));
    assert_eq!(events.next().await, workspace);
    ok(app
        .call(
            Method::PATCH,
            &format!("/api/views/{view}"),
            Some(json!({ "name": "Cards" })),
            admin,
        )
        .await);
    assert_eq!(events.next().await, schema(&t));
    assert_eq!(events.next().await, workspace);
    ok(app
        .call(
            Method::PATCH,
            &format!("/api/views/{view}"),
            Some(json!({ "config": { "rowHeight": "tall" } })),
            admin,
        )
        .await);
    assert_eq!(events.next().await, schema(&t));
    events.quiet().await;
    ok(app
        .call(Method::DELETE, &format!("/api/views/{view}"), None, admin)
        .await);
    assert_eq!(events.next().await, schema(&t));
    assert_eq!(events.next().await, workspace);

    // Favorites are per user.
    ok(app
        .call(Method::PUT, &format!("/api/favorites/{t}"), None, admin)
        .await);
    events.quiet().await;

    // Tables and projects. A rename changes both the table and the sidebar.
    ok(app
        .call(
            Method::PATCH,
            &format!("/api/tables/{t}"),
            Some(json!({ "name": "Bills" })),
            admin,
        )
        .await);
    assert_eq!(events.next().await, schema(&t));
    assert_eq!(events.next().await, workspace);
    let project = app.create_project(&inv.admin, "Second").await;
    let project = project["id"].as_str().unwrap().to_owned();
    assert_eq!(events.next().await, workspace);
    ok(app
        .call(
            Method::PATCH,
            &format!("/api/projects/{project}"),
            Some(json!({ "color": "red" })),
            admin,
        )
        .await);
    assert_eq!(events.next().await, workspace);
    let leads = app
        .create_table_with_starter_rows(&inv.admin, &project, "Leads")
        .await;
    assert_eq!(events.next().await, workspace);
    let leads = leads["table"]["id"].as_str().unwrap().to_owned();
    ok(app
        .call(Method::DELETE, &format!("/api/tables/{leads}"), None, admin)
        .await);
    assert_eq!(events.next().await, workspace);
    // Deleting Clients deletes Invoices' two link fields to it: one schema
    // event (identical payloads fold), then the sidebar.
    ok(app
        .call(
            Method::DELETE,
            &format!("/api/tables/{}", inv.clients),
            None,
            admin,
        )
        .await);
    assert_eq!(events.next().await, schema(&t));
    assert_eq!(events.next().await, workspace);
    ok(app
        .call(
            Method::DELETE,
            &format!("/api/projects/{project}"),
            None,
            admin,
        )
        .await);
    assert_eq!(events.next().await, workspace);

    // People: a role change, and an accepted invite (issuing it sends nothing).
    ok(app
        .call(
            Method::PATCH,
            &format!("/api/users/{}", inv.member_id),
            Some(json!({ "role": "admin" })),
            admin,
        )
        .await);
    assert_eq!(events.next().await, workspace);
    app.invite_member(&inv.admin, "lin@example.com").await;
    assert_eq!(events.next().await, workspace);
    events.quiet().await;
}
