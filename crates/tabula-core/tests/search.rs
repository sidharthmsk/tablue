mod common;

use std::time::Duration;

use axum::http::{Method, StatusCode};
use common::TestApp;
use serde_json::{Value, json};
use sqlx::PgPool;

async fn search(app: &TestApp, cookie: &str, q: &str) -> Value {
    let res = app
        .call(
            Method::POST,
            "/api/search",
            Some(json!({ "q": q })),
            Some(cookie),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    res.body
}

fn titles(res: &Value) -> Vec<String> {
    let mut out: Vec<String> = res["records"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["title"].as_str().unwrap().to_owned())
        .collect();
    out.sort();
    out
}

/// Searches until the titles found are `want`; the indexer works in the background.
async fn eventually(app: &TestApp, cookie: &str, q: &str, want: &[&str]) -> Value {
    let mut last = Value::Null;
    for _ in 0..100 {
        last = search(app, cookie, q).await;
        if titles(&last) == want {
            return last;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    panic!("searching {q:?} found {:?}, not {want:?}", titles(&last));
}

async fn turn_on(app: &TestApp, cookie: &str) {
    let res = app
        .call(
            Method::PUT,
            "/api/search/settings",
            Some(json!({ "backend": "postgres" })),
            Some(cookie),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["backend"], "postgres");
}

#[sqlx::test]
async fn built_in_search_follows_edits_from_psql_and_links(pool: PgPool) {
    let app = TestApp::new(pool);
    app.hub.ready().await;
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

    // Records written before search was on are indexed when it's turned on.
    turn_on(&app, &admin).await;
    eventually(&app, &admin, "acme", &["Acme"]).await;
    // Close spellings match too.
    eventually(&app, &admin, "globx", &["Globex"]).await;

    // psql edits reach the index through the change feed.
    app.sql("UPDATE studio_ops.clients SET name = 'Initech' WHERE _id = 'rec_c2'")
        .await;
    eventually(&app, &admin, "initech", &["Initech"]).await;
    eventually(&app, &admin, "globex", &[]).await;

    // A record that links to Acme matches on the linked title, and follows a rename.
    let link = app
        .add_field(
            &admin,
            &invoices,
            json!({ "name": "Client", "type": "link", "options": { "linkTableId": clients, "single": true } }),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let column = app.field_db_name(&link).await;
    app.sql(&format!(
        "INSERT INTO studio_ops.invoices (_id, _order, name, \"{column}\") VALUES ('rec_i1', 1, 'INV-1', 'rec_c1')"
    ))
    .await;
    let res = eventually(&app, &admin, "acme", &["Acme", "INV-1"]).await;
    let invoice = res["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["title"] == "INV-1")
        .unwrap();
    assert_eq!(
        invoice["cells"],
        json!([{ "fieldId": link, "name": "Client", "text": "Acme" }])
    );
    app.sql("UPDATE studio_ops.clients SET name = 'Umbrella' WHERE _id = 'rec_c1'")
        .await;
    eventually(&app, &admin, "umbrella", &["INV-1", "Umbrella"]).await;

    app.sql("DELETE FROM studio_ops.invoices WHERE _id = 'rec_i1'")
        .await;
    eventually(&app, &admin, "umbrella", &["Umbrella"]).await;

    // Field names match as well.
    let res = search(&app, &admin, "clie").await;
    assert_eq!(res["fields"][0]["name"], "Client");
}

#[sqlx::test]
async fn search_is_off_until_an_admin_turns_it_on(pool: PgPool) {
    let app = TestApp::new(pool);
    app.hub.ready().await;
    let admin = app.setup_admin().await;
    let (_, member) = app.invite_member(&admin, "bea@example.com").await;

    let ws = app.get("/api/workspace", Some(&admin)).await;
    assert_eq!(ws.body["search"], "off");
    let res = app
        .call(
            Method::POST,
            "/api/search",
            Some(json!({ "q": "x" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::CONFLICT);
    assert_eq!(res.code(), "search_off");

    let res = app
        .call(
            Method::PUT,
            "/api/search/settings",
            Some(json!({ "backend": "postgres" })),
            Some(&member),
        )
        .await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);
    let res = app.get("/api/search/settings", Some(&member)).await;
    assert_eq!(res.status, StatusCode::FORBIDDEN);

    turn_on(&app, &admin).await;
    let ws = app.get("/api/workspace", Some(&member)).await;
    assert_eq!(ws.body["search"], "postgres");

    // Meilisearch needs a reachable server; nothing is saved when it isn't.
    let res = app
        .call(
            Method::PUT,
            "/api/search/settings",
            Some(json!({ "backend": "meilisearch", "meiliUrl": "http://127.0.0.1:9" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    assert_eq!(res.body["error"]["path"], "meiliUrl");
    let res = app.get("/api/search/settings", Some(&admin)).await;
    assert_eq!(res.body["backend"], "postgres");
    assert_eq!(res.body["meiliKeySet"], false);

    // Turning it off drops the built-in index.
    let project = app.create_project(&admin, "Studio ops").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.create_table(&admin, &project, "Clients").await;
    app.sql("INSERT INTO studio_ops.clients (_id, _order, name) VALUES ('rec_c1', 1, 'Acme')")
        .await;
    eventually(&app, &admin, "acme", &["Acme"]).await;
    let res = app
        .call(
            Method::PUT,
            "/api/search/settings",
            Some(json!({ "backend": "off" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        app.strings("SELECT count(*)::text FROM tabula.search_docs")
            .await,
        [Some("0".to_owned())]
    );
}

#[sqlx::test]
async fn built_in_search_finds_attachment_text(pool: PgPool) {
    let app = TestApp::new(pool);
    app.hub.ready().await;
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Docs").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let schema = app.create_table(&admin, &project, "Documents").await;
    let table = schema["table"]["id"].as_str().unwrap();
    let primary = schema["fields"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["primary"] == true)
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let field = app
        .add_field(
            &admin,
            table,
            json!({ "name": "File", "type": "attachment" }),
        )
        .await;
    let field_id = field["id"].as_str().unwrap();
    app.sql(
        "INSERT INTO tabula.files (id, key, name, size, content_type, text, text_state)
         VALUES ('fil_contract', 'files/fil_contract', 'contract.txt', 10, 'text/plain',
                 'the sapphire comet clause applies', 'done')",
    )
    .await;
    let created = app
        .create_records(
            &admin,
            table,
            json!({ "records": [{ "fields": {
                (primary): "Comet contract",
                (field_id): ["fil_contract"],
            } }] }),
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.text);

    turn_on(&app, &admin).await;
    let found = eventually(&app, &admin, "sapphire comet", &["Comet contract"]).await;
    let cells = found["records"][0]["cells"].as_array().unwrap();
    assert!(
        cells
            .iter()
            .all(|c| !c["text"].as_str().unwrap_or("").contains("sapphire")),
        "{cells:?}"
    );
}

#[sqlx::test]
async fn view_search_falls_back_when_meilisearch_is_unreachable(pool: PgPool) {
    let meili = tabula_core::Meili {
        url: "http://127.0.0.1:9".into(),
        key: None,
        index: "tabula".into(),
    };
    let state = tabula_core::AppState::new(
        pool.clone(),
        tabula_core::AuthMode::Accounts {
            secure_cookies: false,
        },
        false,
    )
    .with_meili(Some(meili));
    let app = TestApp::with_state(pool, state);
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Docs").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let table = app.create_table(&admin, &project, "Documents").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    app.sql(
        "INSERT INTO docs.documents (_id, _order, name) VALUES ('rec_comet', 1, 'Comet contract'), ('rec_other', 2, 'Phone bill')",
    )
    .await;
    app.sql("INSERT INTO tabula.settings (key, value) VALUES ('search', '{\"backend\":\"meilisearch\",\"meili\":null}') ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value").await;
    app.hub.publish(tabula_core::ChangeEvent::Workspace);
    for _ in 0..100 {
        if app.get("/api/workspace", Some(&admin)).await.body["search"] == "meilisearch" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }

    let res = app
        .query(&admin, &table, json!({ "search": "comet" }))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["total"], 1);
    assert_eq!(res.body["records"][0]["id"], "rec_comet");
    assert!(
        res.body["warning"]
            .as_str()
            .unwrap_or("")
            .contains("matching titles and file names only"),
        "{}",
        res.text
    );
}

#[sqlx::test]
async fn meilisearch_from_the_environment_is_shown_but_never_saved(pool: PgPool) {
    let auth = tabula_core::AuthMode::Accounts {
        secure_cookies: false,
    };
    let meili = tabula_core::Meili {
        url: "http://meili.internal:7700".into(),
        key: Some("env-key".into()),
        index: "tablue".into(),
    };
    let state = tabula_core::AppState::new(pool.clone(), auth, false).with_meili(Some(meili));
    let app = TestApp::with_state(pool, state);
    let admin = app.setup_admin().await;

    let res = app.get("/api/search/settings", Some(&admin)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["meiliFromEnv"], true);
    assert_eq!(res.body["meiliUrl"], "http://meili.internal:7700");
    assert_eq!(res.body["meiliIndex"], "tablue");
    assert_eq!(res.body["meiliKeySet"], true);

    // A connection sent anyway is ignored: the environment's stays, and nothing about it is stored.
    let res = app
        .call(
            Method::PUT,
            "/api/search/settings",
            Some(json!({ "backend": "off", "meiliUrl": "http://other:7700", "meiliKey": "typed-key" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["meiliUrl"], "http://meili.internal:7700");
    let saved: Value = sqlx::query_scalar("SELECT value FROM tabula.settings WHERE key = 'search'")
        .fetch_one(&app.pool)
        .await
        .unwrap();
    assert_eq!(saved["meili"], Value::Null, "{saved}");
}
