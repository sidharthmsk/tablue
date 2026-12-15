#![allow(dead_code)]

use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::ConnectInfo,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, PgPool};
use tabula_core::{AppState, AuthMode, Events, OidcConfig};
use tower::ServiceExt;

pub struct TestApp {
    pub router: Router,
    pub pool: PgPool,
    /// The router's event hub, to wait for the listener or publish directly.
    pub hub: Arc<Events>,
}

pub struct TestResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Value,
    pub text: String,
    pub bytes: Vec<u8>,
}

impl TestResponse {
    /// The `tabula_session=…` pair from Set-Cookie, ready to send back as a Cookie header.
    pub fn session_cookie(&self) -> Option<String> {
        self.set_cookie()
            .map(|c| c.split(';').next().unwrap().to_owned())
    }

    pub fn set_cookie(&self) -> Option<&str> {
        self.headers
            .get_all(header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .find(|c| c.starts_with("tabula_session="))
    }

    pub fn code(&self) -> &str {
        self.body["error"]["code"].as_str().unwrap_or("")
    }
}

impl TestApp {
    pub const ADMIN_EMAIL: &'static str = "ada@example.com";
    pub const ADMIN_PASSWORD: &'static str = "correct horse";

    /// Creates the first admin through the API and returns their session cookie.
    pub async fn setup_admin(&self) -> String {
        let res = self
            .call(
                Method::POST,
                "/api/setup",
                Some(json!({ "name": "Ada Lovelace", "email": Self::ADMIN_EMAIL, "password": Self::ADMIN_PASSWORD })),
                None,
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        res.session_cookie().unwrap()
    }

    pub async fn login(&self, email: &str, password: &str) -> TestResponse {
        self.call(
            Method::POST,
            "/api/auth/login",
            Some(json!({ "email": email, "password": password })),
            None,
        )
        .await
    }

    pub fn new(pool: PgPool) -> Self {
        Self::with_auth(
            pool,
            AuthMode::Accounts {
                secure_cookies: false,
            },
        )
    }

    pub fn with_auth(pool: PgPool, auth: AuthMode) -> Self {
        Self::with_state(pool.clone(), AppState::new(pool, auth, false))
    }

    pub fn with_oidc(pool: PgPool, oidc: OidcConfig) -> Self {
        let auth = AuthMode::Accounts {
            secure_cookies: false,
        };
        let state = AppState::new(pool.clone(), auth, false).with_oidc(Some(oidc));
        Self::with_state(pool, state)
    }

    pub fn with_state(pool: PgPool, state: AppState) -> Self {
        let hub = state.events.clone();
        let router = tabula_core::router(state);
        Self { router, pool, hub }
    }

    pub async fn send(&self, mut req: Request<Body>) -> TestResponse {
        req.extensions_mut()
            .insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
        let res = self.router.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        TestResponse {
            status,
            headers,
            body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            text: String::from_utf8_lossy(&bytes).into_owned(),
            bytes: bytes.to_vec(),
        }
    }

    /// Sends a request the way the SPA does: always `Content-Type: application/json`.
    pub async fn call(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        cookie: Option<&str>,
    ) -> TestResponse {
        self.call_with(method, path, body, cookie, &[]).await
    }

    /// [`Self::call`] with extra headers, such as `X-Tabula-Client`.
    pub async fn call_with(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
        cookie: Option<&str>,
        headers: &[(&str, &str)],
    ) -> TestResponse {
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header(header::CONTENT_TYPE, "application/json");
        if let Some(cookie) = cookie {
            req = req.header(header::COOKIE, cookie);
        }
        for (name, value) in headers {
            req = req.header(*name, *value);
        }
        let body = body.map_or_else(Body::empty, |v| Body::from(v.to_string()));
        self.send(req.body(body).unwrap()).await
    }

    pub async fn get(&self, path: &str, cookie: Option<&str>) -> TestResponse {
        self.call(Method::GET, path, None, cookie).await
    }
}

pub const MEMBER_PASSWORD: &str = "member password";

/// "/invite/abc" → "abc"
pub fn token_of(link: &str) -> &str {
    link.strip_prefix("/invite/")
        .expect("invite links start with /invite/")
}

impl TestApp {
    /// Invites `email` as a member, accepts the invite, and returns the new
    /// user's ID and session cookie.
    pub async fn invite_member(&self, admin: &str, email: &str) -> (String, String) {
        let res = self
            .call(
                Method::POST,
                "/api/invites",
                Some(json!({ "email": email, "role": "member" })),
                Some(admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        let link = res.body["link"].as_str().unwrap().to_owned();
        let res = self
            .call(
                Method::POST,
                &format!("/api/invites/{}", token_of(&link)),
                Some(json!({ "name": "Grace Hopper", "password": MEMBER_PASSWORD })),
                None,
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        (
            res.body["id"].as_str().unwrap().to_owned(),
            res.session_cookie().unwrap(),
        )
    }

    pub async fn create_project(&self, cookie: &str, name: &str) -> Value {
        let res = self
            .call(
                Method::POST,
                "/api/projects",
                Some(json!({ "name": name })),
                Some(cookie),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        res.body
    }

    /// Creates a table and returns its `TableSchema`. Deletes the three
    /// starter records, so tests insert exactly the rows they check.
    pub async fn create_table(&self, cookie: &str, project_id: &str, name: &str) -> Value {
        let schema = self
            .create_table_with_starter_rows(cookie, project_id, name)
            .await;
        let q = self
            .qualified(schema["table"]["id"].as_str().unwrap())
            .await;
        self.sql(&format!("DELETE FROM {q}")).await;
        schema
    }

    /// Creates a table, keeping the records it starts with.
    pub async fn create_table_with_starter_rows(
        &self,
        cookie: &str,
        project_id: &str,
        name: &str,
    ) -> Value {
        let res = self
            .call(
                Method::POST,
                &format!("/api/projects/{project_id}/tables"),
                Some(json!({ "name": name })),
                Some(cookie),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        res.body
    }

    /// Runs SQL straight against the database, the way psql would.
    pub async fn sql(&self, sql: &str) {
        sqlx::raw_sql(AssertSqlSafe(sql.to_owned()))
            .execute(&self.pool)
            .await
            .unwrap();
    }

    /// The first column of every row, as text. Cast in the query (`x::text`).
    pub async fn strings(&self, sql: &str) -> Vec<Option<String>> {
        sqlx::query_scalar(AssertSqlSafe(sql.to_owned()))
            .fetch_all(&self.pool)
            .await
            .unwrap()
    }

    /// Adds a field and returns it.
    pub async fn add_field(&self, cookie: &str, table_id: &str, body: Value) -> Value {
        let res = self
            .call(
                Method::POST,
                &format!("/api/tables/{table_id}/fields"),
                Some(body),
                Some(cookie),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        res.body
    }

    /// The field's column, or junction table for links to many records.
    pub async fn field_db_name(&self, field_id: &str) -> String {
        self.strings(&format!(
            "SELECT db_name FROM tabula.fields WHERE id = '{field_id}'"
        ))
        .await[0]
            .clone()
            .unwrap()
    }
}

impl TestApp {
    /// `schema.table` for a table, to insert rows the way psql would.
    pub async fn qualified(&self, table_id: &str) -> String {
        self.strings(&format!(
            "SELECT format('%I.%I', p.db_schema, t.db_name) FROM tabula.tables t
             JOIN tabula.projects p ON p.id = t.project_id WHERE t.id = '{table_id}'"
        ))
        .await[0]
            .clone()
            .unwrap()
    }

    pub async fn query(&self, cookie: &str, table_id: &str, body: Value) -> TestResponse {
        self.call(
            Method::POST,
            &format!("/api/tables/{table_id}/records/query"),
            Some(body),
            Some(cookie),
        )
        .await
    }

    pub async fn create_records(&self, cookie: &str, table_id: &str, body: Value) -> TestResponse {
        self.call(
            Method::POST,
            &format!("/api/tables/{table_id}/records"),
            Some(body),
            Some(cookie),
        )
        .await
    }

    pub async fn update_records(&self, cookie: &str, table_id: &str, body: Value) -> TestResponse {
        self.call(
            Method::PATCH,
            &format!("/api/tables/{table_id}/records"),
            Some(body),
            Some(cookie),
        )
        .await
    }

    pub async fn delete_records(&self, cookie: &str, table_id: &str, body: Value) -> TestResponse {
        self.call(
            Method::DELETE,
            &format!("/api/tables/{table_id}/records"),
            Some(body),
            Some(cookie),
        )
        .await
    }

    /// The record IDs a query returns, in order.
    pub async fn ids(&self, cookie: &str, table_id: &str, body: Value) -> Vec<String> {
        let res = self.query(cookie, table_id, body).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
        res.body["records"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_owned())
            .collect()
    }

    /// Studio ops with Clients and Invoices, and five invoices covering every
    /// field type, inserted the way psql would:
    ///
    /// | id    | name     | notes    | amount  | status  | issued     | done | owner  | client | contacts       | email   |
    /// |-------|----------|----------|---------|---------|------------|------|--------|--------|----------------|---------|
    /// | rec_1 | INV-1    | Rush job | 42000   | Paid    | 2025-09-01 | yes  | admin  | c1     | c2, c1         | a@x.com |
    /// | rec_2 | INV-2    |          | 18500.5 | Sent    | 2025-09-03 | no   | member | c2     |                |         |
    /// | rec_3 | inv-3    | ''       |         |         |            | no   |        |        |                | ''      |
    /// | rec_4 | 50% off_ | rush     | 38000   | Overdue | 2025-10-01 | yes  | admin  | c3     | c3             |         |
    /// | rec_5 |          |          | 0       | Draft   | 2025-09-01 | no   |        | c1     |                |         |
    ///
    /// Clients: rec_c1 "Kestrel Labs", rec_c2 "Monsoon Coffee", rec_c3 with no name.
    pub async fn invoices(&self) -> Invoices {
        let admin = self.setup_admin().await;
        let admin_id = self.get("/api/me", Some(&admin)).await.body["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let (member_id, member) = self.invite_member(&admin, "grace@example.com").await;
        let project = self.create_project(&admin, "Studio ops").await;
        let project = project["id"].as_str().unwrap();
        let clients = self.create_table(&admin, project, "Clients").await["table"]["id"]
            .as_str()
            .unwrap()
            .to_owned();
        let schema = self.create_table(&admin, project, "Invoices").await;
        let table = schema["table"]["id"].as_str().unwrap().to_owned();

        let mut fields = HashMap::from([(
            "name",
            schema["fields"][0]["id"].as_str().unwrap().to_owned(),
        )]);
        let choices =
            ["Draft", "Sent", "Paid", "Overdue"].map(|n| json!({ "name": n, "color": "blue" }));
        for (key, body) in [
            ("notes", json!({ "name": "Notes", "type": "longText" })),
            ("amount", json!({ "name": "Amount", "type": "currency" })),
            (
                "status",
                json!({ "name": "Status", "type": "singleSelect", "options": { "choices": choices } }),
            ),
            ("issued", json!({ "name": "Issued", "type": "date" })),
            ("done", json!({ "name": "Done", "type": "checkbox" })),
            ("owner", json!({ "name": "Owner", "type": "user" })),
            (
                "client",
                json!({ "name": "Client", "type": "link", "options": { "linkTableId": clients, "single": true } }),
            ),
            (
                "contacts",
                json!({ "name": "Contacts", "type": "link", "options": { "linkTableId": clients, "single": false } }),
            ),
            ("email", json!({ "name": "Email", "type": "email" })),
        ] {
            let field = self.add_field(&admin, &table, body).await;
            fields.insert(key, field["id"].as_str().unwrap().to_owned());
        }

        let c = self.qualified(&clients).await;
        let q = self.qualified(&table).await;
        let contacts = self.field_db_name(&fields["contacts"]).await;
        self.sql(&format!(
            "INSERT INTO {c} (_id, _order, name) VALUES
               ('rec_c1', 1, 'Kestrel Labs'), ('rec_c2', 2, 'Monsoon Coffee'), ('rec_c3', 3, NULL);
             INSERT INTO {q} (_id, _order, name, notes, amount, status, issued, done, owner, client, email) VALUES
               ('rec_1', 1, 'INV-1', 'Rush job', 42000, 'Paid', '2025-09-01', true, '{admin_id}', 'rec_c1', 'a@x.com'),
               ('rec_2', 2, 'INV-2', NULL, 18500.5, 'Sent', '2025-09-03', false, '{member_id}', 'rec_c2', NULL),
               ('rec_3', 3, 'inv-3', '', NULL, NULL, NULL, false, NULL, NULL, ''),
               ('rec_4', 4, '50% off_', 'rush', 38000, 'Overdue', '2025-10-01', true, '{admin_id}', 'rec_c3', NULL),
               ('rec_5', 5, NULL, NULL, 0, 'Draft', '2025-09-01', false, NULL, 'rec_c1', NULL);
             INSERT INTO studio_ops.{contacts} (_from, _to, _order) VALUES
               ('rec_1', 'rec_c2', 1), ('rec_1', 'rec_c1', 2), ('rec_4', 'rec_c3', 1);"
        ))
        .await;
        Invoices {
            admin,
            admin_id,
            member,
            member_id,
            table,
            clients,
            fields,
        }
    }
}

pub struct Invoices {
    pub admin: String,
    pub admin_id: String,
    pub member: String,
    pub member_id: String,
    pub table: String,
    pub clients: String,
    fields: HashMap<&'static str, String>,
}

impl Invoices {
    /// A field ID by its short name, such as "amount".
    pub fn f(&self, key: &str) -> &str {
        &self.fields[key]
    }
}

static FENCES: AtomicUsize = AtomicUsize::new(0);

fn is_fence(event: &Value) -> bool {
    event["kind"] == "schema"
        && event["table"]
            .as_str()
            .is_some_and(|t| t.starts_with("tbl_fence"))
}

impl TestApp {
    /// Opens `GET /api/events` once the listener is up, skipping everything
    /// sent before it opened.
    pub async fn events(&self, cookie: &str) -> EventStream {
        tokio::time::timeout(Duration::from_secs(5), self.hub.ready())
            .await
            .expect("the change listener didn't start");
        let req = Request::builder()
            .uri("/api/events")
            .header(header::COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        let res = self.router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(res.headers()[header::CONTENT_TYPE], "text/event-stream");
        assert_eq!(res.headers()["x-accel-buffering"], "no");
        let mut stream = EventStream {
            body: res.into_body(),
            buf: String::new(),
            pool: self.pool.clone(),
        };
        stream.settle().await;
        stream
    }
}

/// An open `GET /api/events`, read one message at a time. Fences are
/// marker events sent through Postgres: once a stream sees its own fence,
/// everything sent before it has arrived.
pub struct EventStream {
    body: Body,
    buf: String,
    pool: PgPool,
}

impl EventStream {
    /// The next event, with `ids` sorted so tests can compare them. Skips
    /// fences. Panics after 5 s.
    pub async fn next(&mut self) -> Value {
        loop {
            let event = self.raw_next().await;
            if !is_fence(&event) {
                return event;
            }
        }
    }

    async fn raw_next(&mut self) -> Value {
        loop {
            if let Some(end) = self.buf.find("\n\n") {
                let message: String = self.buf.drain(..end + 2).collect();
                // Anything without data is the heartbeat comment.
                if let Some(data) = message.lines().find_map(|l| l.strip_prefix("data: ")) {
                    let mut event: Value = serde_json::from_str(data).unwrap();
                    if let Some(ids) = event.get_mut("ids").and_then(Value::as_array_mut) {
                        ids.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
                    }
                    return event;
                }
                continue;
            }
            let frame = tokio::time::timeout(Duration::from_secs(5), self.body.frame())
                .await
                .expect("no event within 5 s")
                .expect("the stream ended")
                .unwrap();
            if let Ok(data) = frame.into_data() {
                self.buf.push_str(std::str::from_utf8(&data).unwrap());
            }
        }
    }

    async fn fence(&self) -> Value {
        let n = FENCES.fetch_add(1, Ordering::Relaxed);
        let event = json!({ "kind": "schema", "table": format!("tbl_fence{n}") });
        sqlx::query("SELECT pg_notify('tabula_changes', $1)")
            .bind(event.to_string())
            .execute(&self.pool)
            .await
            .unwrap();
        event
    }

    /// Skips everything sent before now.
    pub async fn settle(&mut self) {
        let fence = self.fence().await;
        while self.raw_next().await != fence {}
    }

    /// Asserts that nothing arrived since the last event read.
    pub async fn quiet(&mut self) {
        let fence = self.fence().await;
        loop {
            let event = self.raw_next().await;
            if event == fence {
                return;
            }
            assert!(is_fence(&event), "expected no more events, got {event}");
        }
    }
}
