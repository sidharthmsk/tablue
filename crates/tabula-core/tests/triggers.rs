mod common;

use common::TestApp;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, PgPool};

fn record(table: &str, op: &str, ids: &[&str], client: Option<&str>) -> Value {
    json!({ "kind": "record", "table": table, "op": op, "ids": ids, "client": client })
}

#[sqlx::test]
async fn psql_writes_send_one_event_per_statement(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let q = app.qualified(&inv.table).await;
    let mut events = app.events(&inv.admin).await;

    app.sql(&format!(
        "INSERT INTO {q} (_id, _order, name) VALUES ('rec_6', 6, 'INV-6'), ('rec_7', 7, 'INV-7')"
    ))
    .await;
    assert_eq!(
        events.next().await,
        record(&inv.table, "insert", &["rec_6", "rec_7"], None)
    );

    app.sql(&format!(
        "UPDATE {q} SET amount = 1 WHERE _id IN ('rec_1', 'rec_2')"
    ))
    .await;
    assert_eq!(
        events.next().await,
        record(&inv.table, "update", &["rec_1", "rec_2"], None)
    );

    app.sql(&format!("DELETE FROM {q} WHERE _id = 'rec_7'"))
        .await;
    assert_eq!(
        events.next().await,
        record(&inv.table, "delete", &["rec_7"], None)
    );

    // A statement that touches nothing says nothing.
    app.sql(&format!("UPDATE {q} SET amount = 1 WHERE false"))
        .await;
    events.quiet().await;
}

#[sqlx::test]
async fn big_statements_and_truncate_send_bulk(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let q = app.qualified(&inv.table).await;
    let mut events = app.events(&inv.admin).await;
    let bulk = record(&inv.table, "bulk", &[], None);

    // 900 IDs of about 12 bytes each don't fit in 7,900 bytes.
    app.sql(&format!(
        "INSERT INTO {q} (_id, _order) SELECT 'rec_b' || g, 10 + g FROM generate_series(1, 900) g"
    ))
    .await;
    assert_eq!(events.next().await, bulk);

    // More than 1,000 rows is bulk without listing them.
    app.sql(&format!("UPDATE {q} SET done = true")).await;
    app.sql(&format!(
        "INSERT INTO {q} (_id, _order) SELECT 'rec_m' || g, 2000 + g FROM generate_series(1, 2000) g"
    ))
    .await;
    assert_eq!(events.next().await, bulk);
    assert_eq!(events.next().await, bulk);

    // The junction's TRUNCATE sends the same payload in the same transaction,
    // and Postgres folds identical notifications into one.
    app.sql(&format!("TRUNCATE {q} CASCADE")).await;
    assert_eq!(events.next().await, bulk);
    events.quiet().await;
}

#[sqlx::test]
async fn junction_changes_are_updates_to_the_owning_records(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let j = format!("studio_ops.{}", app.field_db_name(inv.f("contacts")).await);
    let mut events = app.events(&inv.admin).await;

    app.sql(&format!(
        "INSERT INTO {j} (_from, _to, _order) VALUES ('rec_2', 'rec_c1', 1), ('rec_2', 'rec_c2', 2)"
    ))
    .await;
    assert_eq!(
        events.next().await,
        record(&inv.table, "update", &["rec_2"], None)
    );

    app.sql(&format!("DELETE FROM {j} WHERE _to = 'rec_c1'"))
        .await;
    assert_eq!(
        events.next().await,
        record(&inv.table, "update", &["rec_1", "rec_2"], None)
    );

    // Moving a link reports the record it left and the one it joined.
    app.sql(&format!(
        "UPDATE {j} SET _from = 'rec_3' WHERE _from = 'rec_4'"
    ))
    .await;
    assert_eq!(
        events.next().await,
        record(&inv.table, "update", &["rec_3", "rec_4"], None)
    );
}

#[sqlx::test]
async fn the_client_tag_lasts_for_its_transaction(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let q = app.qualified(&inv.table).await;
    let mut events = app.events(&inv.admin).await;

    let mut conn = app.pool.acquire().await.unwrap();
    let mut tx = conn.begin().await.unwrap();
    sqlx::query("SELECT set_config('tabula.client', 'tab0000001', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query(AssertSqlSafe(format!(
        "UPDATE {q} SET done = true WHERE _id = 'rec_2'"
    )))
    .execute(&mut *tx)
    .await
    .unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        events.next().await,
        record(&inv.table, "update", &["rec_2"], Some("tab0000001"))
    );

    // The same connection afterwards reports '' for the setting: no client.
    sqlx::query(AssertSqlSafe(format!(
        "UPDATE {q} SET done = true WHERE _id = 'rec_3'"
    )))
    .execute(&mut *conn)
    .await
    .unwrap();
    assert_eq!(
        events.next().await,
        record(&inv.table, "update", &["rec_3"], None)
    );
}

#[sqlx::test]
async fn startup_installs_triggers_on_older_tables(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let q = app.qualified(&inv.table).await;
    let j = format!("studio_ops.{}", app.field_db_name(inv.f("contacts")).await);
    let count = format!(
        "SELECT count(*)::text FROM pg_trigger
         WHERE tgname LIKE 'tabula_notify_%' AND tgrelid IN ('{q}'::regclass, '{j}'::regclass)"
    );
    assert_eq!(app.strings(&count).await, [Some("8".to_owned())]);

    for relation in [&q, &j] {
        for op in ["insert", "update", "delete", "truncate"] {
            app.sql(&format!("DROP TRIGGER tabula_notify_{op} ON {relation}"))
                .await;
        }
    }
    // Clients keeps its insert trigger, so startup leaves it alone.
    let c = app.qualified(&inv.clients).await;
    app.sql(&format!("DROP TRIGGER tabula_notify_update ON {c}"))
        .await;
    let mut events = app.events(&inv.admin).await;
    app.sql(&format!(
        "INSERT INTO {q} (_id, _order) VALUES ('rec_6', 6)"
    ))
    .await;
    events.quiet().await;

    // Twice: installing is idempotent.
    tabula_core::install_triggers(&app.pool).await.unwrap();
    tabula_core::install_triggers(&app.pool).await.unwrap();
    assert_eq!(app.strings(&count).await, [Some("8".to_owned())]);
    let clients = format!(
        "SELECT count(*)::text FROM pg_trigger
         WHERE tgname LIKE 'tabula_notify_%' AND tgrelid = '{c}'::regclass"
    );
    assert_eq!(app.strings(&clients).await, [Some("3".to_owned())]);

    app.sql(&format!(
        "INSERT INTO {q} (_id, _order) VALUES ('rec_7', 7)"
    ))
    .await;
    assert_eq!(
        events.next().await,
        record(&inv.table, "insert", &["rec_7"], None)
    );
    app.sql(&format!(
        "INSERT INTO {j} (_from, _to, _order) VALUES ('rec_7', 'rec_c1', 1)"
    ))
    .await;
    assert_eq!(
        events.next().await,
        record(&inv.table, "update", &["rec_7"], None)
    );
}
