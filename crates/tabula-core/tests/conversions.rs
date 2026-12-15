mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::{Value, json};
use sqlx::PgPool;

/// Types to convert from. Links come in both shapes.
const FROM: [&str; 14] = [
    "text",
    "longText",
    "number",
    "currency",
    "singleSelect",
    "multiSelect",
    "date",
    "checkbox",
    "user",
    "email",
    "phone",
    "url",
    "linkOne",
    "linkMany",
];
/// Types to convert into. Nothing converts into a link.
const TO: [&str; 12] = [
    "text",
    "longText",
    "number",
    "currency",
    "singleSelect",
    "multiSelect",
    "date",
    "checkbox",
    "user",
    "email",
    "phone",
    "url",
];

struct Fixture {
    app: TestApp,
    admin: String,
    admin_id: String,
    clients: String,
    items: String,
}

/// Project "Conversions": Clients (rec_c1 Acme, rec_c2 Globex) and Items (rec_1 … rec_6).
async fn fixture(pool: PgPool) -> Fixture {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let admin_id = app.get("/api/me", Some(&admin)).await.body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let project = app.create_project(&admin, "Conversions").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let clients = app.create_table(&admin, &project, "Clients").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let items = app.create_table(&admin, &project, "Items").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.sql("INSERT INTO conversions.clients (_id, _order, name) VALUES ('rec_c1', 1, 'Acme'), ('rec_c2', 2, 'Globex')").await;
    app.sql("INSERT INTO conversions.items (_id, _order) SELECT 'rec_' || g, g FROM generate_series(1, 6) g").await;
    Fixture {
        app,
        admin,
        admin_id,
        clients,
        items,
    }
}

fn field_body(name: &str, from: &str, clients: &str) -> Value {
    match from {
        "linkOne" => {
            json!({ "name": name, "type": "link", "options": { "linkTableId": clients, "single": true } })
        }
        "linkMany" => {
            json!({ "name": name, "type": "link", "options": { "linkTableId": clients } })
        }
        "singleSelect" => json!({ "name": name, "type": "singleSelect", "options": { "choices": [
            { "name": "Todo", "color": "gray" }, { "name": "Done", "color": "green" } ] } }),
        "multiSelect" => json!({ "name": name, "type": "multiSelect", "options": { "choices": [
            { "name": "Todo", "color": "gray" }, { "name": "Done", "color": "green" } ] } }),
        t => json!({ "name": name, "type": t }),
    }
}

/// Six values per type, as SQL literals, one per row. Some aren't valid for
/// their type, as psql could write them.
fn samples(from: &str, admin_id: &str) -> Vec<String> {
    let admin = format!("'{admin_id}'");
    let v: Vec<&str> = match from {
        "text" | "longText" => vec![
            "'hello'",
            "'1,200'",
            "'2024-02-29'",
            "'yes'",
            "'ada@example.com'",
            "NULL",
        ],
        "number" | "currency" => vec!["12.50", "0", "-3", "NULL", "1e3", "7"],
        "singleSelect" => vec![
            "'Todo'",
            "'Done'",
            "'Todo'",
            "NULL",
            "'42'",
            "'https://example.com'",
        ],
        "multiSelect" => vec![
            "ARRAY['Todo', 'Done']",
            "ARRAY['Done']",
            "'{}'",
            "NULL",
            "ARRAY['42']",
            "ARRAY['2024-01-01']",
        ],
        "date" => vec![
            "'2024-02-29'",
            "'1999-12-31'",
            "NULL",
            "'2024-01-01'",
            "NULL",
            "'2000-01-01'",
        ],
        "checkbox" => vec!["true", "false", "true", "false", "true", "false"],
        "user" => vec![&admin, "NULL", &admin, "NULL", "NULL", "NULL"],
        "email" => vec![
            "'ada@example.com'",
            "'not an email'",
            "NULL",
            "'bob@example.com'",
            "NULL",
            "NULL",
        ],
        "phone" => vec![
            "'+1 (555) 123-4567'",
            "'call me'",
            "NULL",
            "'12345'",
            "NULL",
            "NULL",
        ],
        "url" => vec![
            "'https://example.com'",
            "'example.org'",
            "NULL",
            "'nope'",
            "NULL",
            "NULL",
        ],
        "linkOne" => vec!["'rec_c1'", "'rec_c2'", "NULL", "'rec_c1'", "NULL", "NULL"],
        other => panic!("no samples for {other}"),
    };
    v.into_iter().map(str::to_owned).collect()
}

/// SQL that's true where `col` (a value of type `t`) is empty.
fn empty_sql(t: &str, col: &str) -> String {
    match t {
        "checkbox" => format!("NOT {col}"),
        "number" | "currency" | "date" | "user" | "linkOne" => format!("{col} IS NULL"),
        "multiSelect" => format!("coalesce(cardinality({col}), 0) = 0"),
        _ => format!("coalesce({col}, '') = ''"),
    }
}

impl Fixture {
    async fn ids(&self, sql: &str) -> Vec<String> {
        self.app.strings(sql).await.into_iter().flatten().collect()
    }

    async fn fill(&self, from: &str, db: &str) {
        if from == "linkMany" {
            self.app
                .sql(&format!(
                    "INSERT INTO conversions.\"{db}\" (_from, _to, _order) VALUES
                    ('rec_1', 'rec_c1', 1), ('rec_1', 'rec_c2', 2), ('rec_2', 'rec_c2', 1)"
                ))
                .await;
            return;
        }
        for (i, v) in samples(from, &self.admin_id).iter().enumerate() {
            self.app
                .sql(&format!(
                    "UPDATE conversions.items SET \"{db}\" = {v} WHERE _id = 'rec_{}'",
                    i + 1
                ))
                .await;
        }
    }

    async fn patch(&self, field_id: &str, query: &str, body: Value) -> (StatusCode, Value) {
        let res = self
            .app
            .call(
                Method::PATCH,
                &format!("/api/fields/{field_id}{query}"),
                Some(body),
                Some(&self.admin),
            )
            .await;
        (res.status, res.body)
    }

    async fn values(&self, field_id: &str) -> Vec<Option<String>> {
        let db = self.app.field_db_name(field_id).await;
        self.app
            .strings(&format!(
                "SELECT \"{db}\"::text FROM conversions.items ORDER BY _order"
            ))
            .await
    }

    /// Adds a field, fills rows 1.. with `fills` (SQL literals), and converts
    /// it with `patch`. Returns the dry-run count and the field ID.
    async fn convert(&self, body: Value, fills: &[&str], patch: Value) -> (Value, String) {
        let field = self.app.add_field(&self.admin, &self.items, body).await;
        let id = field["id"].as_str().unwrap().to_owned();
        let db = self.app.field_db_name(&id).await;
        for (i, v) in fills.iter().enumerate() {
            self.app
                .sql(&format!(
                    "UPDATE conversions.items SET \"{db}\" = {v} WHERE _id = 'rec_{}'",
                    i + 1
                ))
                .await;
        }
        let (status, preview) = self.patch(&id, "?dryRun=1", patch.clone()).await;
        assert_eq!(status, StatusCode::OK, "{preview}");
        let (status, res) = self.patch(&id, "", patch).await;
        assert_eq!(status, StatusCode::OK, "{res}");
        (preview["cleared"].clone(), id)
    }
}

#[sqlx::test]
async fn every_type_converts_to_every_other_and_the_dry_run_is_exact(pool: PgPool) {
    let fx = fixture(pool).await;
    for from in FROM {
        for to in TO {
            if from == to {
                continue;
            }
            let name = format!("{from} to {to}");
            let field = fx
                .app
                .add_field(&fx.admin, &fx.items, field_body(&name, from, &fx.clients))
                .await;
            let id = field["id"].as_str().unwrap().to_owned();
            let db = fx.app.field_db_name(&id).await;
            fx.fill(from, &db).await;
            let before = if from == "linkMany" {
                fx.ids(&format!("SELECT DISTINCT _from FROM conversions.\"{db}\""))
                    .await
            } else {
                fx.ids(&format!(
                    "SELECT _id FROM conversions.items WHERE NOT ({})",
                    empty_sql(from, &format!("\"{db}\""))
                ))
                .await
            };

            let (status, preview) = fx.patch(&id, "?dryRun=1", json!({ "type": to })).await;
            assert_eq!(status, StatusCode::OK, "{name}: {preview}");
            let (status, res) = fx.patch(&id, "", json!({ "type": to })).await;
            assert_eq!(status, StatusCode::OK, "{name}: {res}");
            assert_eq!(res["type"], to, "{name}");

            let column = fx.app.field_db_name(&id).await;
            let emptied = fx
                .ids(&format!(
                    "SELECT _id FROM conversions.items WHERE {}",
                    empty_sql(to, &format!("\"{column}\""))
                ))
                .await;
            let cleared = before.iter().filter(|r| emptied.contains(r)).count();
            assert_eq!(preview["cleared"], cleared, "{name}");

            let res = fx
                .app
                .call(
                    Method::DELETE,
                    &format!("/api/fields/{id}"),
                    None,
                    Some(&fx.admin),
                )
                .await;
            assert_eq!(res.status, StatusCode::NO_CONTENT, "{name}");
        }
    }
    // Nothing is left behind: no stray columns, staging columns or junction tables.
    assert_eq!(
        fx.ids("SELECT column_name::text FROM information_schema.columns
                WHERE table_schema = 'conversions' AND table_name = 'items' ORDER BY ordinal_position")
            .await,
        ["_id", "_order", "_created_at", "_created_by", "_created_token", "_updated_at", "name"]
    );
    assert_eq!(
        fx.ids("SELECT tablename::text FROM pg_tables WHERE schemaname = 'conversions' ORDER BY 1")
            .await,
        ["clients", "items"]
    );
}

#[sqlx::test]
async fn conversions_keep_what_they_can(pool: PgPool) {
    let fx = fixture(pool).await;
    let s = |v: &str| Some(v.to_owned());

    let (cleared, id) = fx
        .convert(
            json!({ "name": "Amount", "type": "text" }),
            &["'1,200'", "'abc'", "' 12.5 '", "'-3'", "'1e3'"],
            json!({ "type": "number" }),
        )
        .await;
    assert_eq!(cleared, 1);
    assert_eq!(
        fx.values(&id).await,
        [s("1200"), None, s("12.5"), s("-3"), s("1000"), None]
    );

    let (cleared, id) = fx
        .convert(
            json!({ "name": "Due", "type": "text" }),
            &[
                "'2024-02-29'",
                "'2024-02-30'",
                "'soon'",
                "'2024-03-05T10:00:00Z'",
            ],
            json!({ "type": "date" }),
        )
        .await;
    assert_eq!(cleared, 2);
    assert_eq!(
        fx.values(&id).await,
        [s("2024-02-29"), None, None, s("2024-03-05"), None, None]
    );

    let (cleared, id) = fx
        .convert(
            json!({ "name": "Paid", "type": "text" }),
            &["'Yes'", "'no'", "'maybe'", "'1'", "'x'"],
            json!({ "type": "checkbox" }),
        )
        .await;
    assert_eq!(cleared, 2);
    assert_eq!(
        fx.values(&id).await,
        [
            s("true"),
            s("false"),
            s("false"),
            s("true"),
            s("true"),
            s("false")
        ]
    );

    let (cleared, id) = fx
        .convert(
            json!({ "name": "Stage", "type": "text" }),
            &["'b'", "' a '", "'b'", "''", "'c'"],
            json!({ "type": "singleSelect" }),
        )
        .await;
    assert_eq!(cleared, 0);
    assert_eq!(
        fx.values(&id).await,
        [s("b"), s("a"), s("b"), None, s("c"), None]
    );
    let field = fx
        .app
        .get(&format!("/api/tables/{}", fx.items), Some(&fx.admin))
        .await
        .body["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == id.as_str())
        .unwrap()
        .clone();
    let names: Vec<&str> = field["options"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["b", "a", "c"]);

    let (cleared, id) = fx
        .convert(
            json!({ "name": "Contact", "type": "text" }),
            &["'ada@example.com'", "' bob@example.com '", "'nope'"],
            json!({ "type": "email" }),
        )
        .await;
    assert_eq!(cleared, 1);
    assert_eq!(
        fx.values(&id).await[..3],
        [s("ada@example.com"), s("bob@example.com"), None]
    );

    let (cleared, id) = fx
        .convert(
            json!({ "name": "Flag", "type": "checkbox" }),
            &["true", "false"],
            json!({ "type": "text" }),
        )
        .await;
    assert_eq!(cleared, 0);
    assert_eq!(fx.values(&id).await[..2], [s("true"), s("false")]);

    let (cleared, id) = fx
        .convert(
            json!({ "name": "Price", "type": "number" }),
            &["12.50"],
            json!({ "type": "text" }),
        )
        .await;
    assert_eq!(cleared, 0);
    assert_eq!(fx.values(&id).await[0], s("12.5"));

    let admin = format!("'{}'", fx.admin_id);
    let (cleared, id) = fx
        .convert(
            json!({ "name": "Owner", "type": "user" }),
            &[&admin],
            json!({ "type": "text" }),
        )
        .await;
    assert_eq!(cleared, 0);
    assert_eq!(fx.values(&id).await[0], s("Ada Lovelace"));

    let (cleared, id) = fx
        .convert(
            json!({ "name": "Assignee", "type": "text" }),
            &["'ADA@example.com'", "'ada lovelace'", "'nobody'"],
            json!({ "type": "user" }),
        )
        .await;
    assert_eq!(cleared, 1);
    assert_eq!(
        fx.values(&id).await[..3],
        [s(&fx.admin_id), s(&fx.admin_id), None]
    );
}

#[sqlx::test]
async fn links_convert_to_titles_and_between_one_and_many(pool: PgPool) {
    let fx = fixture(pool).await;
    let s = |v: &str| Some(v.to_owned());
    let many = |name: &str| json!({ "name": name, "type": "link", "options": { "linkTableId": fx.clients } });
    let fill_junction = |db: String| {
        format!(
            "INSERT INTO conversions.\"{db}\" (_from, _to, _order) VALUES
         ('rec_1', 'rec_c1', 1), ('rec_1', 'rec_c2', 2), ('rec_2', 'rec_c2', 1)"
        )
    };

    // Many → text joins the titles in link order.
    let id = fx
        .app
        .add_field(&fx.admin, &fx.items, many("Clients"))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    fx.app
        .sql(&fill_junction(fx.app.field_db_name(&id).await))
        .await;
    let (status, res) = fx.patch(&id, "", json!({ "type": "text" })).await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(
        fx.values(&id).await[..3],
        [s("Acme, Globex"), s("Globex"), None]
    );

    // Many → one keeps the first link and reports records that lose some.
    let id = fx.app.add_field(&fx.admin, &fx.items, many("Client")).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    fx.app
        .sql(&fill_junction(fx.app.field_db_name(&id).await))
        .await;
    let one = json!({ "options": { "linkTableId": fx.clients, "single": true } });
    let (_, preview) = fx.patch(&id, "?dryRun=1", one.clone()).await;
    assert_eq!(preview["cleared"], 1);
    let (status, res) = fx.patch(&id, "", one).await;
    assert_eq!(status, StatusCode::OK, "{res}");
    assert_eq!(res["options"]["single"], true);
    assert_eq!(fx.app.field_db_name(&id).await, "client");
    assert_eq!(fx.values(&id).await[..3], [s("rec_c1"), s("rec_c2"), None]);

    // One → many moves the values into a junction table.
    let (status, res) = fx
        .patch(
            &id,
            "",
            json!({ "options": { "linkTableId": fx.clients, "single": false } }),
        )
        .await;
    assert_eq!(status, StatusCode::OK, "{res}");
    let junction = fx.app.field_db_name(&id).await;
    assert_eq!(junction, "items__client");
    assert_eq!(
        fx.app
            .strings(&format!(
                "SELECT _from || '>' || _to FROM conversions.\"{junction}\" ORDER BY 1"
            ))
            .await,
        [s("rec_1>rec_c1"), s("rec_2>rec_c2")]
    );
}

#[sqlx::test]
async fn unsupported_changes_are_refused(pool: PgPool) {
    let fx = fixture(pool).await;
    let text = fx
        .app
        .add_field(
            &fx.admin,
            &fx.items,
            json!({ "name": "Note", "type": "text" }),
        )
        .await;
    let (status, body) = fx
        .patch(
            text["id"].as_str().unwrap(),
            "",
            json!({ "type": "link", "options": { "linkTableId": fx.clients } }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["path"], "type");

    let link = fx
        .app
        .add_field(
            &fx.admin,
            &fx.items,
            json!({ "name": "Client", "type": "link", "options": { "linkTableId": fx.clients } }),
        )
        .await;
    let (status, body) = fx
        .patch(
            link["id"].as_str().unwrap(),
            "",
            json!({ "options": { "linkTableId": fx.items } }),
        )
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["path"], "options.linkTableId");

    let schema = fx
        .app
        .get(&format!("/api/tables/{}", fx.items), Some(&fx.admin))
        .await
        .body;
    let primary = schema["fields"][0]["id"].as_str().unwrap();
    let (status, body) = fx.patch(primary, "", json!({ "type": "checkbox" })).await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_eq!(body["error"]["path"], "type");
}
