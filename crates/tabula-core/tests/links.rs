mod common;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::json;
use sqlx::PgPool;

struct Studio {
    app: TestApp,
    admin: String,
    project: String,
    clients: String,
    invoices: String,
}

/// Project "Studio ops" with tables Clients (rows rec_c1 "Acme", rec_c2 "Globex") and Invoices.
async fn studio(pool: PgPool) -> Studio {
    let app = TestApp::new(pool);
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Studio ops").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let clients = app.create_table(&admin, &project, "Clients").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let invoices = app.create_table(&admin, &project, "Invoices").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.sql("INSERT INTO studio_ops.clients (_id, _order, name) VALUES ('rec_c1', 1, 'Acme'), ('rec_c2', 2, 'Globex')").await;
    Studio {
        app,
        admin,
        project,
        clients,
        invoices,
    }
}

impl Studio {
    async fn link(&self, name: &str, single: bool) -> String {
        let field = self
            .app
            .add_field(
                &self.admin,
                &self.invoices,
                json!({ "name": name, "type": "link",
                "options": { "linkTableId": self.clients, "single": single } }),
            )
            .await;
        assert_eq!(
            field["options"],
            json!({ "linkTableId": self.clients, "single": single })
        );
        field["id"].as_str().unwrap().to_owned()
    }

    async fn relations(&self) -> Vec<String> {
        self.app
            .strings(
                "SELECT tablename::text FROM pg_tables WHERE schemaname = 'studio_ops' ORDER BY 1",
            )
            .await
            .into_iter()
            .flatten()
            .collect()
    }
}

#[sqlx::test]
async fn a_one_record_link_is_an_indexed_foreign_key(pool: PgPool) {
    let s = studio(pool.clone()).await;
    let id = s.link("Client", true).await;
    assert_eq!(s.app.field_db_name(&id).await, "client");

    let bad = sqlx::query(
        "INSERT INTO studio_ops.invoices (_id, _order, client) VALUES ('rec_1', 1, 'rec_nope')",
    )
    .execute(&pool)
    .await;
    assert!(bad.is_err());
    let indexes = s
        .app
        .strings("SELECT indexdef FROM pg_indexes WHERE schemaname = 'studio_ops' AND tablename = 'invoices'")
        .await;
    assert!(
        indexes.iter().flatten().any(|d| d.contains("(client)")),
        "{indexes:?}"
    );

    // Deleting the linked record empties the link.
    s.app
        .sql("INSERT INTO studio_ops.invoices (_id, _order, client) VALUES ('rec_1', 1, 'rec_c1')")
        .await;
    s.app
        .sql("DELETE FROM studio_ops.clients WHERE _id = 'rec_c1'")
        .await;
    assert_eq!(
        s.app
            .strings("SELECT client FROM studio_ops.invoices")
            .await,
        [None]
    );
}

#[sqlx::test]
async fn a_many_record_link_is_a_junction_table(pool: PgPool) {
    let s = studio(pool).await;
    let id = s.link("Clients", false).await;
    assert_eq!(s.app.field_db_name(&id).await, "invoices__clients");
    assert!(
        s.relations()
            .await
            .contains(&"invoices__clients".to_owned())
    );

    s.app
        .sql("INSERT INTO studio_ops.invoices (_id, _order) VALUES ('rec_1', 1)")
        .await;
    s.app.sql("INSERT INTO studio_ops.invoices__clients (_from, _to, _order) VALUES ('rec_1', 'rec_c1', 1), ('rec_1', 'rec_c2', 2)").await;
    s.app
        .sql("DELETE FROM studio_ops.clients WHERE _id = 'rec_c1'")
        .await;
    assert_eq!(
        s.app
            .strings("SELECT _to FROM studio_ops.invoices__clients")
            .await,
        [Some("rec_c2".to_owned())]
    );
    s.app.sql("DELETE FROM studio_ops.invoices").await;
    assert!(
        s.app
            .strings("SELECT _to FROM studio_ops.invoices__clients")
            .await
            .is_empty()
    );
}

#[sqlx::test]
async fn links_stay_inside_their_project(pool: PgPool) {
    let s = studio(pool).await;
    let other = s.app.create_project(&s.admin, "Elsewhere").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let far = s.app.create_table(&s.admin, &other, "Far").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for target in [far.as_str(), "tbl_nope00"] {
        let res = s
            .app
            .call(
                Method::POST,
                &format!("/api/tables/{}/fields", s.invoices),
                Some(
                    json!({ "name": "Link", "type": "link", "options": { "linkTableId": target } }),
                ),
                Some(&s.admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
        assert_eq!(res.body["error"]["path"], "options.linkTableId");
    }
}

#[sqlx::test]
async fn a_table_can_link_to_itself(pool: PgPool) {
    let s = studio(pool).await;
    let field = s
        .app
        .add_field(
            &s.admin,
            &s.invoices,
            json!({ "name": "Replaces", "type": "link",
            "options": { "linkTableId": s.invoices } }),
        )
        .await;
    assert_eq!(
        s.app.field_db_name(field["id"].as_str().unwrap()).await,
        "invoices__replaces"
    );
}

#[sqlx::test]
async fn deleting_a_table_deletes_links_to_it_and_its_junctions(pool: PgPool) {
    let s = studio(pool).await;
    s.link("Client", true).await;
    s.link("Clients", false).await;
    let res = s
        .app
        .call(
            Method::DELETE,
            &format!("/api/tables/{}", s.clients),
            None,
            Some(&s.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT, "{}", res.text);

    let fields = s
        .app
        .get(&format!("/api/tables/{}", s.invoices), Some(&s.admin))
        .await
        .body["fields"]
        .clone();
    assert_eq!(fields.as_array().unwrap().len(), 1, "{fields}");
    assert_eq!(s.relations().await, ["invoices"]);

    // And the other way round: deleting the table that owns a many-link drops its junction.
    let tasks = s.app.create_table(&s.admin, &s.project, "Tasks").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    s.app
        .add_field(
            &s.admin,
            &tasks,
            json!({ "name": "Invoices", "type": "link", "options": { "linkTableId": s.invoices } }),
        )
        .await;
    s.app
        .call(
            Method::DELETE,
            &format!("/api/tables/{tasks}"),
            None,
            Some(&s.admin),
        )
        .await;
    assert_eq!(s.relations().await, ["invoices"]);
}
