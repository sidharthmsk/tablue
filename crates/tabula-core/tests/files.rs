mod common;

use std::path::Path;

use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header},
};
use base64::Engine;
use common::{TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;
use tabula_core::{
    AppState, AuthMode,
    files::{Files, FilesConfig, Storage, StorageConfig, copy::copy_all},
};

fn app_with(pool: PgPool, storage: StorageConfig, max_mb: u64) -> TestApp {
    let files = Files::new(FilesConfig {
        storage,
        max_bytes: max_mb * 1024 * 1024,
    })
    .unwrap();
    let state = AppState::new(
        pool.clone(),
        AuthMode::Accounts {
            secure_cookies: false,
        },
        false,
    )
    .with_files(files);
    TestApp::with_state(pool, state)
}

fn local(dir: &Path) -> StorageConfig {
    StorageConfig::Local {
        dir: dir.to_owned(),
    }
}

async fn upload(
    app: &TestApp,
    cookie: Option<&str>,
    name: Option<&str>,
    content_type: &str,
    bytes: Vec<u8>,
) -> TestResponse {
    let mut req = Request::builder()
        .method(Method::POST)
        .uri("/api/files")
        .header(header::CONTENT_TYPE, content_type);
    if let Some(cookie) = cookie {
        req = req.header(header::COOKIE, cookie);
    }
    if let Some(name) = name {
        req = req.header("x-tabula-file-name", name);
    }
    app.send(req.body(Body::from(bytes)).unwrap()).await
}

async fn download(app: &TestApp, cookie: Option<&str>, path: &str) -> TestResponse {
    let mut req = Request::builder().uri(path);
    if let Some(cookie) = cookie {
        req = req.header(header::COOKIE, cookie);
    }
    app.send(req.body(Body::empty()).unwrap()).await
}

fn png() -> Vec<u8> {
    let mut b = b"\x89PNG\r\n\x1a\n".to_vec();
    b.extend((0..2000u32).map(|i| (i % 251) as u8));
    b
}

fn h<'a>(res: &'a TestResponse, name: &str) -> &'a str {
    res.headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
}

#[sqlx::test]
async fn uploads_need_a_session_a_name_and_fit_the_limit(pool: PgPool) {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(pool, local(dir.path()), 1);
    let admin = app.setup_admin().await;

    let res = upload(&app, None, Some("a.png"), "image/png", png()).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED, "{}", res.text);

    // Without the custom header the CSRF guard applies: only JSON may write.
    let res = upload(&app, Some(&admin), None, "image/png", png()).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    // The exemption is for this one route.
    let mut req = Request::builder()
        .method(Method::POST)
        .uri("/api/projects")
        .header(header::CONTENT_TYPE, "text/plain")
        .header(header::COOKIE, &admin)
        .header("x-tabula-file-name", "a.txt");
    req = req.header(header::CONTENT_LENGTH, "2");
    let res = app.send(req.body(Body::from("{}")).unwrap()).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);

    let res = upload(
        &app,
        Some(&admin),
        Some("big.bin"),
        "application/octet-stream",
        vec![0; 1024 * 1024 + 1],
    )
    .await;
    assert_eq!(res.status, StatusCode::PAYLOAD_TOO_LARGE, "{}", res.text);
    assert_eq!(
        app.strings("SELECT id FROM tabula.files").await,
        Vec::<Option<String>>::new()
    );
    // Nothing is left behind, not even the spooled part.
    let leftovers: Vec<_> = walk(dir.path());
    assert!(leftovers.is_empty(), "{leftovers:?}");
}

fn walk(dir: &Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = entry.path();
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

#[sqlx::test]
async fn files_round_trip_on_disk_with_safe_headers(pool: PgPool) {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(pool, local(dir.path()), 5);
    let admin = app.setup_admin().await;

    // The name is percent-encoded; paths in it are dropped.
    let res = upload(
        &app,
        Some(&admin),
        Some("C%3A%5Cphotos%5CR%C3%A9sum%C3%A9.png"),
        "application/octet-stream",
        png(),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.text);
    let id = res.body["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("fil_") && id.len() == 20, "{id}");
    assert_eq!(
        res.body,
        json!({ "id": id, "name": "Résumé.png", "size": png().len(), "type": "image/png", "textState": "pending" })
    );
    assert_eq!(
        std::fs::read(dir.path().join("files").join(&id)).unwrap(),
        png()
    );

    let res = download(&app, Some(&admin), &format!("/api/files/{id}")).await;
    assert_eq!(res.status, StatusCode::OK);
    assert_eq!(h(&res, "content-type"), "image/png");
    assert_eq!(h(&res, "content-length"), png().len().to_string());
    assert_eq!(
        h(&res, "content-disposition"),
        "inline; filename=\"R_sum_.png\"; filename*=UTF-8''R%C3%A9sum%C3%A9.png"
    );
    assert_eq!(h(&res, "x-content-type-options"), "nosniff");
    assert!(h(&res, "content-security-policy").starts_with("sandbox;"));

    let res = download(&app, Some(&admin), &format!("/api/files/{id}?download=1")).await;
    assert!(h(&res, "content-disposition").starts_with("attachment;"));

    // HTML is never shown inline.
    let res = upload(
        &app,
        Some(&admin),
        Some("page.html"),
        "text/html",
        b"<script>alert(1)</script>".to_vec(),
    )
    .await;
    let html = res.body["id"].as_str().unwrap().to_owned();
    let res = download(&app, Some(&admin), &format!("/api/files/{html}")).await;
    assert!(h(&res, "content-disposition").starts_with("attachment;"));
    assert!(h(&res, "content-security-policy").starts_with("sandbox;"));

    // Downloads need a session too.
    let res = download(&app, None, &format!("/api/files/{id}")).await;
    assert_eq!(res.status, StatusCode::UNAUTHORIZED);
    let res = download(&app, Some(&admin), "/api/files/fil_nope").await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn attachment_fields_hold_files(pool: PgPool) {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(pool, local(dir.path()), 5);
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Docs").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let table = app.create_table(&admin, &project, "Contracts").await["table"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let field = app
        .add_field(
            &admin,
            &table,
            json!({ "name": "Files", "type": "attachment" }),
        )
        .await;
    let f = field["id"].as_str().unwrap().to_owned();
    assert_eq!(field["type"], "attachment");

    let up = |name: &'static str| {
        let app = &app;
        let admin = admin.clone();
        async move {
            let res = upload(
                app,
                Some(&admin),
                Some(name),
                "text/plain",
                name.as_bytes().to_vec(),
            )
            .await;
            assert_eq!(res.status, StatusCode::CREATED, "{}", res.text);
            res.body
        }
    };
    let (a, b) = (up("alpha.txt").await, up("beta notes.txt").await);

    let res = app
        .create_records(
            &admin,
            &table,
            json!({ "records": [
            { "fields": { (&f): [b["id"], a["id"]] } },
            { "fields": {} },
        ] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let rec = res.body["records"][0]["id"].as_str().unwrap().to_owned();
    // Files come back with their details, in the order written.
    let files = res.body["records"][0]["fields"][&f].as_array().unwrap();
    assert_eq!(files.len(), 2);
    assert_eq!(files[0]["id"], b["id"]);
    assert_eq!(files[0]["name"], "beta notes.txt");
    assert_eq!(files[1]["id"], a["id"]);
    assert_eq!(files[1]["name"], "alpha.txt");
    assert!(files[0]["textState"].is_string());
    assert_eq!(res.body["records"][1]["fields"][&f], Value::Null);

    // A read value can be written back as is, and order changes stick.
    let res = app
        .update_records(
            &admin,
            &table,
            json!({ "records": [
            { "id": rec, "fields": { (&f): [a.clone(), b["id"]] } },
        ] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let files = res.body["records"][0]["fields"][&f].as_array().unwrap();
    assert_eq!(files[0]["id"], a["id"]);
    assert_eq!(files[1]["id"], b["id"]);

    for (value, message) in [
        (json!(["fil_missing"]), "That file doesn't exist"),
        (json!([a["id"], a["id"]]), "lists the same file twice"),
        (json!("alpha.txt"), "needs a list of file IDs"),
        (json!([1]), "needs a list of file IDs"),
    ] {
        let res = app
            .update_records(
                &admin,
                &table,
                json!({ "records": [{ "id": rec, "fields": { (&f): value } }] }),
            )
            .await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{value}");
        assert!(res.text.contains(message), "{value}: {}", res.text);
        assert_eq!(res.body["error"]["path"], format!("records[0].fields.{f}"));
    }

    // Empty filters, and search by file name.
    let ids = |r: TestResponse| -> Vec<String> {
        r.body["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_owned())
            .collect()
    };
    let filled = ids(app
        .query(
            &admin,
            &table,
            json!({ "where": { (&f): { "empty": false } } }),
        )
        .await);
    assert_eq!(filled, vec![rec.clone()]);
    let empty = ids(app
        .query(
            &admin,
            &table,
            json!({ "where": { (&f): { "empty": true } } }),
        )
        .await);
    assert_eq!(empty.len(), 1);
    assert_ne!(empty[0], rec);
    let found = ids(app
        .query(&admin, &table, json!({ "search": "beta NOTES" }))
        .await);
    assert_eq!(found, vec![rec.clone()]);

    // Clearing works with null and with an empty list.
    let res = app
        .update_records(
            &admin,
            &table,
            json!({ "records": [{ "id": rec, "fields": { (&f): [] } }] }),
        )
        .await;
    assert_eq!(res.body["records"][0]["fields"][&f], Value::Null);
    let empty = ids(app
        .query(
            &admin,
            &table,
            json!({ "where": { (&f): { "empty": true } } }),
        )
        .await);
    assert_eq!(empty.len(), 2);

    // Not sortable, no other filters, no conversions either way.
    let res = app
        .query(
            &admin,
            &table,
            json!({ "sort": [{ "field": f, "dir": "asc" }] }),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    let res = app
        .query(
            &admin,
            &table,
            json!({ "where": { (&f): { "contains": "a" } } }),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{f}"),
            Some(json!({ "type": "text" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    let text = app
        .add_field(&admin, &table, json!({ "name": "Notes", "type": "text" }))
        .await;
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", text["id"].as_str().unwrap()),
            Some(json!({ "type": "attachment" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
}

#[sqlx::test]
async fn uploaded_text_is_extracted_and_reindexes_referencing_records(pool: PgPool) {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(pool, local(dir.path()), 5);
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Docs").await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let schema = app.create_table(&admin, &project, "Documents").await;
    let table = schema["table"]["id"].as_str().unwrap().to_owned();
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
            &table,
            json!({ "name": "File", "type": "attachment" }),
        )
        .await;
    let field_id = field["id"].as_str().unwrap();

    let up = upload(
        &app,
        Some(&admin),
        Some("contract.bin"),
        "application/octet-stream",
        b"the sapphire comet clause applies\r\n".to_vec(),
    )
    .await;
    assert_eq!(up.status, StatusCode::CREATED, "{}", up.text);
    let file_id = up.body["id"].as_str().unwrap();
    let created = app
        .create_records(
            &admin,
            &table,
            json!({ "records": [{ "fields": {
                (primary): "Comet contract",
                (field_id): [file_id],
            } }] }),
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.text);
    let record_id = created.body["records"][0]["id"].as_str().unwrap();

    let qualified = app.qualified(&table).await;
    let before: f64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT extract(epoch FROM _updated_at)::float8 FROM {qualified} WHERE _id = $1"
    )))
    .bind(record_id)
    .fetch_one(&app.pool)
    .await
    .unwrap();

    // Force extraction after attachment so the test also proves the record is touched.
    app.sql(&format!(
        "UPDATE tabula.files SET content_type = 'text/plain', name = 'contract.txt', text_state = 'pending', text = NULL, text_claimed_at = NULL WHERE id = '{file_id}'"
    ))
    .await;

    let mut state = String::new();
    let mut after = before;
    for _ in 0..100 {
        state = sqlx::query_scalar("SELECT text_state FROM tabula.files WHERE id = $1")
            .bind(file_id)
            .fetch_one(&app.pool)
            .await
            .unwrap();
        after = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT extract(epoch FROM _updated_at)::float8 FROM {qualified} WHERE _id = $1"
        )))
        .bind(record_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
        if state == "done" && after > before {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(state, "done");
    assert_eq!(
        app.strings(&format!(
            "SELECT text FROM tabula.files WHERE id = '{file_id}'"
        ))
        .await,
        [Some("the sapphire comet clause applies".to_owned())]
    );
    assert!(after > before, "record was not touched after extraction");
    app.pool.close().await;
}

#[sqlx::test]
async fn skipped_files_touch_records_so_the_ui_updates(pool: PgPool) {
    let app = TestApp::new(pool);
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
        "INSERT INTO tabula.files (id, key, name, size, content_type, text_state)
         VALUES ('fil_skip', 'files/fil_skip', 'scan.bin', 1, 'application/octet-stream', 'pending')",
    )
    .await;
    let created = app
        .create_records(
            &admin,
            table,
            json!({ "records": [{ "fields": {
                (primary): "Scan",
                (field_id): ["fil_skip"],
            } }] }),
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.text);
    let record_id = created.body["records"][0]["id"].as_str().unwrap();
    let qualified = app.qualified(table).await;
    let before: f64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT extract(epoch FROM _updated_at)::float8 FROM {qualified} WHERE _id = $1"
    )))
    .bind(record_id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let mut state = String::new();
    let mut after = before;
    for _ in 0..100 {
        state = sqlx::query_scalar("SELECT text_state FROM tabula.files WHERE id = 'fil_skip'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
        after = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT extract(epoch FROM _updated_at)::float8 FROM {qualified} WHERE _id = $1"
        )))
        .bind(record_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
        if state == "skipped" && after > before {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(state, "skipped");
    assert!(
        after > before,
        "record was not touched after skipped extraction"
    );
    app.pool.close().await;
}

#[sqlx::test]
async fn failed_extraction_touches_records_so_the_ui_updates(pool: PgPool) {
    let app = TestApp::new(pool);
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
        "INSERT INTO tabula.files (id, key, name, size, content_type, text_state)
         VALUES ('fil_fail', 'files/fil_fail', 'missing.txt', 1, 'text/plain', 'pending')",
    )
    .await;
    let created = app
        .create_records(
            &admin,
            table,
            json!({ "records": [{ "fields": {
                (primary): "Missing file",
                (field_id): ["fil_fail"],
            } }] }),
        )
        .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.text);
    let record_id = created.body["records"][0]["id"].as_str().unwrap();
    let qualified = app.qualified(table).await;
    let before: f64 = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "SELECT extract(epoch FROM _updated_at)::float8 FROM {qualified} WHERE _id = $1"
    )))
    .bind(record_id)
    .fetch_one(&app.pool)
    .await
    .unwrap();
    let mut state = String::new();
    let mut after = before;
    for _ in 0..100 {
        state = sqlx::query_scalar("SELECT text_state FROM tabula.files WHERE id = 'fil_fail'")
            .fetch_one(&app.pool)
            .await
            .unwrap();
        after = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
            "SELECT extract(epoch FROM _updated_at)::float8 FROM {qualified} WHERE _id = $1"
        )))
        .bind(record_id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
        if state == "failed" && after > before {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert_eq!(state, "failed");
    assert!(
        after > before,
        "record was not touched after failed extraction"
    );
    app.pool.close().await;
}

#[sqlx::test]
async fn pdf_upload_gets_text_and_a_private_thumbnail(pool: PgPool) {
    if std::process::Command::new("pdftoppm")
        .arg("-v")
        .output()
        .is_err()
    {
        eprintln!("skipped: pdftoppm isn't installed");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(pool, local(dir.path()), 5);
    let admin = app.setup_admin().await;
    let pdf = base64::engine::general_purpose::STANDARD
        .decode("JVBERi0xLjQKMSAwIG9iago8PCAvVHlwZSAvQ2F0YWxvZyAvUGFnZXMgMiAwIFIgPj4KZW5kb2JqCjIgMCBvYmoKPDwgL1R5cGUgL1BhZ2VzIC9LaWRzIFszIDAgUl0gL0NvdW50IDEgPj4KZW5kb2JqCjMgMCBvYmoKPDwgL1R5cGUgL1BhZ2UgL1BhcmVudCAyIDAgUiAvTWVkaWFCb3ggWzAgMCA2MTIgNzkyXSAvUmVzb3VyY2VzIDw8IC9Gb250IDw8IC9GMSA0IDAgUiA+PiA+PiAvQ29udGVudHMgNSAwIFIgPj4KZW5kb2JqCjQgMCBvYmoKPDwgL1R5cGUgL0ZvbnQgL1N1YnR5cGUgL1R5cGUxIC9CYXNlRm9udCAvSGVsdmV0aWNhID4+CmVuZG9iago1IDAgb2JqCjw8IC9MZW5ndGggODEgPj4Kc3RyZWFtCkJUIC9GMSAxOCBUZiA3MiA3MjAgVGQgKFRoZSBjcmltc29uIG5lYnVsYSBjbGF1c2UgcmVxdWlyZXMgYW5udWFsIHJldmlldy4pIFRqIEVUCmVuZHN0cmVhbQplbmRvYmoKeHJlZgowIDYKMDAwMDAwMDAwMCA2NTUzNSBmIAowMDAwMDAwMDA5IDAwMDAwIG4gCjAwMDAwMDAwNTggMDAwMDAgbiAKMDAwMDAwMDExNSAwMDAwMCBuIAowMDAwMDAwMjQxIDAwMDAwIG4gCjAwMDAwMDAzMTAgMDAwMDAgbiAKdHJhaWxlcgo8PCAvU2l6ZSA2IC9Sb290IDEgMCBSID4+CnN0YXJ0eHJlZgo0NDEKJSVFT0YK")
        .unwrap();
    let up = upload(
        &app,
        Some(&admin),
        Some("sample.pdf"),
        "application/pdf",
        pdf,
    )
    .await;
    assert_eq!(up.status, StatusCode::CREATED, "{}", up.text);
    assert_eq!(up.body["textState"], "pending");
    assert!(up.body["thumbUrl"].is_null());
    let id = up.body["id"].as_str().unwrap();

    let mut state = String::new();
    let mut thumb: Option<String> = None;
    for _ in 0..150 {
        (state, thumb) = sqlx::query_as::<_, (String, Option<String>)>(
            "SELECT text_state, thumb_key FROM tabula.files WHERE id = $1",
        )
        .bind(id)
        .fetch_one(&app.pool)
        .await
        .unwrap();
        if state == "done" && thumb.is_some() {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert_eq!(state, "done");
    assert!(thumb.is_some());
    assert_eq!(
        app.strings(&format!("SELECT text FROM tabula.files WHERE id = '{id}'"))
            .await,
        [Some(
            "The crimson nebula clause requires annual review.".to_owned()
        )]
    );

    let anonymous = download(&app, None, &format!("/api/files/{id}/thumb")).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    let res = download(&app, Some(&admin), &format!("/api/files/{id}/thumb")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(h(&res, "content-type"), "image/png");
    assert!(res.bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
}

#[sqlx::test]
async fn text_preview_is_private_and_capped(pool: PgPool) {
    let dir = tempfile::tempdir().unwrap();
    let app = app_with(pool, local(dir.path()), 1);
    let admin = app.setup_admin().await;
    let text = "a".repeat(25_000);
    let up = upload(
        &app,
        Some(&admin),
        Some("notes.txt"),
        "text/plain",
        text.into_bytes(),
    )
    .await;
    assert_eq!(up.status, StatusCode::CREATED, "{}", up.text);
    let id = up.body["id"].as_str().unwrap();

    let anonymous = download(&app, None, &format!("/api/files/{id}/text")).await;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    let res = download(&app, Some(&admin), &format!("/api/files/{id}/text")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(h(&res, "content-type"), "text/plain; charset=utf-8");
    assert_eq!(res.text, "a".repeat(20_000));
}

#[sqlx::test]
async fn copy_files_copies_private_thumbnails(pool: PgPool) {
    let app = TestApp::new(pool);
    app.setup_admin().await;
    let source = tempfile::tempdir().unwrap();
    let target = tempfile::tempdir().unwrap();
    let key = "files/fil_pdf";
    let thumb = "files/fil_pdf.thumb.png";
    for (dir, path, bytes) in [
        (source.path(), key, b"%PDF-1.4 sample".as_slice()),
        (source.path(), thumb, png().as_slice()),
    ] {
        let file = dir.join(path);
        tokio::fs::create_dir_all(file.parent().unwrap())
            .await
            .unwrap();
        tokio::fs::write(file, bytes).await.unwrap();
    }
    app.sql(
        "INSERT INTO tabula.files (id, key, name, size, content_type, text_state, thumb_key)
         VALUES ('fil_pdf', 'files/fil_pdf', 'sample.pdf', 16, 'application/pdf', 'done', 'files/fil_pdf.thumb.png')",
    )
    .await;
    let from = Storage::new(local(source.path())).unwrap();
    let to = Storage::new(local(target.path())).unwrap();

    let report = copy_all(&app.pool, &from, &to).await.unwrap();
    assert_eq!((report.copied, report.skipped), (1, 0), "{report:?}");
    assert!(report.missing.is_empty(), "{report:?}");
    assert!(to.exists(key).await.unwrap());
    assert!(to.exists(thumb).await.unwrap());
    assert_eq!(
        tokio::fs::read(target.path().join(thumb)).await.unwrap(),
        png()
    );

    let report = copy_all(&app.pool, &from, &to).await.unwrap();
    assert_eq!((report.copied, report.skipped), (0, 1), "{report:?}");
}

/// Runs against a real S3-compatible server when `TABULA_TEST_S3_BUCKET`,
/// `TABULA_TEST_S3_ENDPOINT`, `TABULA_TEST_S3_ACCESS_KEY_ID` and
/// `TABULA_TEST_S3_SECRET_ACCESS_KEY` are set (and `TABULA_TEST_S3_PATH_STYLE`
/// for MinIO). The bucket is created if needed. See docs/storage/README.md.
#[sqlx::test]
async fn s3_storage_round_trips(pool: PgPool) {
    let var = |name: &str| std::env::var(format!("TABULA_TEST_{name}")).ok();
    if var("S3_BUCKET").is_none() {
        eprintln!("skipped: TABULA_TEST_S3_BUCKET isn't set");
        return;
    }
    let mut config = FilesConfig::from_env(var).unwrap();
    let StorageConfig::S3(s3) = &mut config.storage else {
        unreachable!()
    };
    s3.prefix = format!("test-{}/", std::process::id());
    create_bucket(s3).await;
    let s3_proxy = config.storage.clone();
    let StorageConfig::S3(mut presigned) = config.storage.clone() else {
        unreachable!()
    };
    presigned.presigned_downloads = true;

    let dir = tempfile::tempdir().unwrap();
    let app = app_with(pool.clone(), s3_proxy.clone(), 5);
    let admin = app.setup_admin().await;

    // Upload and stream back through the server.
    let res = upload(
        &app,
        Some(&admin),
        Some("report%20%E2%9C%93.pdf"),
        "application/pdf",
        png(),
    )
    .await;
    assert_eq!(res.status, StatusCode::CREATED, "{}", res.text);
    let id = res.body["id"].as_str().unwrap().to_owned();
    assert_eq!(res.body["name"], "report ✓.pdf");
    let res = download(&app, Some(&admin), &format!("/api/files/{id}")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(h(&res, "content-type"), "application/pdf");
    assert_eq!(h(&res, "content-length"), png().len().to_string());

    // Presigned: the server redirects, and the bucket serves the bytes with
    // the name and type the server chose.
    let app2 = app_with(pool.clone(), StorageConfig::S3(presigned), 5);
    let res = download(&app2, Some(&admin), &format!("/api/files/{id}?download=1")).await;
    assert_eq!(res.status, StatusCode::FOUND);
    assert_eq!(h(&res, "cache-control"), "no-store");
    let link = h(&res, "location").to_owned();
    let got = reqwest::get(&link).await.unwrap();
    assert_eq!(got.status(), 200, "{link}");
    assert_eq!(got.headers()["content-type"], "application/pdf");
    assert!(
        got.headers()["content-disposition"]
            .to_str()
            .unwrap()
            .starts_with("attachment;"),
        "{:?}",
        got.headers()
    );
    assert_eq!(got.bytes().await.unwrap().to_vec(), png());
    // A tampered link is refused by the bucket.
    let tampered = link.replace(&id, "fil_other");
    assert_eq!(reqwest::get(&tampered).await.unwrap().status(), 403);

    // copy-files: a file uploaded to disk is copied once; a second run skips.
    let disk = app_with(pool.clone(), local(dir.path()), 5);
    let res = upload(
        &disk,
        Some(&admin),
        Some("old.txt"),
        "text/plain",
        b"from before S3".to_vec(),
    )
    .await;
    let old = res.body["id"].as_str().unwrap().to_owned();
    let (from, to) = (
        Storage::new(local(dir.path())).unwrap(),
        Storage::new(s3_proxy.clone()).unwrap(),
    );
    let report = copy_all(&pool, &from, &to).await.unwrap();
    assert_eq!((report.copied, report.skipped), (1, 1), "{report:?}");
    let report = copy_all(&pool, &from, &to).await.unwrap();
    assert_eq!((report.copied, report.skipped), (0, 2), "{report:?}");
    let res = download(&app, Some(&admin), &format!("/api/files/{old}")).await;
    assert_eq!(res.text, "from before S3");
    let res = download(&app2, Some(&admin), &format!("/api/files/{old}/text")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.text, "from before S3",
        "text previews must not redirect to S3"
    );

    // Clean up the test's objects.
    for key in [format!("files/{id}"), format!("files/{old}")] {
        to.delete(&key).await.unwrap();
        assert!(!to.exists(&key).await.unwrap());
    }
}

async fn create_bucket(s3: &tabula_core::files::S3Config) {
    use rusty_s3::{Bucket, Credentials, S3Action, UrlStyle};
    let style = if s3.path_style {
        UrlStyle::Path
    } else {
        UrlStyle::VirtualHost
    };
    let bucket = Bucket::new(
        s3.endpoint_url().unwrap(),
        style,
        s3.bucket.clone(),
        s3.region.clone(),
    )
    .unwrap();
    let creds = Credentials::new(s3.access_key_id.clone(), s3.secret_access_key.clone());
    let url = bucket
        .create_bucket(&creds)
        .sign(std::time::Duration::from_secs(60));
    let res = reqwest::Client::new().put(url).send().await.unwrap();
    let status = res.status().as_u16();
    assert!(
        matches!(status, 200 | 409),
        "creating the bucket: {status} {}",
        res.text().await.unwrap_or_default()
    );
}
