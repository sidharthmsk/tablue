mod common;

use axum::http::{Method, StatusCode};
use common::{TestApp, TestResponse};
use serde_json::{Value, json};
use sqlx::PgPool;

async fn invoices(app: &TestApp) -> (String, Value) {
    let admin = app.setup_admin().await;
    let project = app.create_project(&admin, "Studio ops").await;
    let schema = app
        .create_table(&admin, project["id"].as_str().unwrap(), "Invoices")
        .await;
    (admin, schema)
}

#[sqlx::test]
async fn a_table_keeps_at_least_one_view(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let grid = schema["views"][0]["id"].as_str().unwrap();

    let res = app
        .call(
            Method::DELETE,
            &format!("/api/views/{grid}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST);

    let res = app
        .call(
            Method::POST,
            &format!("/api/tables/{table}/views"),
            Some(json!({ "name": "Board", "type": "kanban" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["type"], "kanban");
    assert!(res.body["id"].as_str().unwrap().starts_with("viw_"));

    let res = app
        .call(
            Method::DELETE,
            &format!("/api/views/{grid}"),
            None,
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NO_CONTENT);
}

#[sqlx::test]
async fn view_configs_only_name_fields_of_their_table(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let grid = schema["views"][0]["id"].as_str().unwrap();
    let name = schema["fields"][0]["id"].as_str().unwrap();

    let res = app
        .call(
            Method::PATCH,
            &format!("/api/views/{grid}"),
            Some(json!({ "config": { "hidden": ["fld_nope00"] } })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);
    assert_eq!(res.code(), "field_not_found");
    assert_eq!(res.body["error"]["path"], "config.hidden[0]");

    let res = app
        .call(Method::PATCH, &format!("/api/views/{grid}"),
            Some(json!({ "name": "All invoices", "config": { "widths": { (name): 240 }, "rowHeight": "tall" } })), Some(&admin))
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["name"], "All invoices");
    assert_eq!(
        res.body["config"],
        json!({ "hidden": [], "widths": { (name): 240 }, "rowHeight": "tall",
                "filter": null, "sort": [], "group": null, "footer": {},
                "stack": null, "cardFields": [], "hiddenStacks": [], "automations": [],
                "unassigned": false, "cover": null, "dateField": null, "form": null })
    );
}

#[sqlx::test]
async fn deleting_a_field_removes_it_from_view_configs(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let grid = schema["views"][0]["id"].as_str().unwrap();
    let due = app
        .add_field(&admin, table, json!({ "name": "Due", "type": "date" }))
        .await;
    let due = due["id"].as_str().unwrap();
    app.call(
        Method::PATCH,
        &format!("/api/views/{grid}"),
        Some(json!({ "config": { "hidden": [due], "widths": { (due): 120 } } })),
        Some(&admin),
    )
    .await;

    app.call(
        Method::DELETE,
        &format!("/api/fields/{due}"),
        None,
        Some(&admin),
    )
    .await;
    let views = app
        .get(&format!("/api/tables/{table}"), Some(&admin))
        .await
        .body["views"]
        .clone();
    assert_eq!(
        views[0]["config"],
        json!({ "hidden": [], "widths": {}, "rowHeight": "short",
                "filter": null, "sort": [], "group": null, "footer": {},
                "stack": null, "cardFields": [], "hiddenStacks": [], "automations": [],
                "unassigned": false, "cover": null, "dateField": null, "form": null })
    );
}

#[sqlx::test]
async fn favorites_are_per_user_and_go_away_with_their_table(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let (_, member) = app.invite_member(&admin, "grace@example.com").await;
    let table = schema["table"]["id"].as_str().unwrap();

    for _ in 0..2 {
        let res = app
            .call(
                Method::PUT,
                &format!("/api/favorites/{table}"),
                None,
                Some(&admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::NO_CONTENT);
    }
    assert_eq!(
        app.get("/api/workspace", Some(&admin)).await.body["favorites"],
        json!([table])
    );
    assert_eq!(
        app.get("/api/workspace", Some(&member)).await.body["favorites"],
        json!([])
    );

    let res = app
        .call(Method::PUT, "/api/favorites/tbl_nope00", None, Some(&admin))
        .await;
    assert_eq!(res.status, StatusCode::NOT_FOUND);

    app.call(
        Method::DELETE,
        &format!("/api/tables/{table}"),
        None,
        Some(&admin),
    )
    .await;
    assert_eq!(
        app.get("/api/workspace", Some(&admin)).await.body["favorites"],
        json!([])
    );
}

async fn patch_config(app: &TestApp, admin: &str, view: &str, config: Value) -> TestResponse {
    app.call(
        Method::PATCH,
        &format!("/api/views/{view}"),
        Some(json!({ "config": config })),
        Some(admin),
    )
    .await
}

#[sqlx::test]
async fn view_filters_sorts_groups_and_totals_are_checked(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let grid = schema["views"][0]["id"].as_str().unwrap();
    let name = schema["fields"][0]["id"].as_str().unwrap();
    let amount = app
        .add_field(&admin, table, json!({ "name": "Amount", "type": "number" }))
        .await;
    let amount = amount["id"].as_str().unwrap();

    let res = patch_config(
        &app,
        &admin,
        grid,
        json!({ "filter": { (amount): { "contains": "1" } } }),
    )
    .await;
    assert_eq!(
        (res.status, res.code()),
        (StatusCode::BAD_REQUEST, "invalid_query")
    );
    assert_eq!(res.body["error"]["path"], format!("config.filter.{amount}"));

    let res = patch_config(&app, &admin, grid, json!({ "footer": { (name): "sum" } })).await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], format!("config.footer.{name}"));

    let res = patch_config(
        &app,
        &admin,
        grid,
        json!({ "sort": [{ "field": "fld_nope00", "dir": "asc" }] }),
    )
    .await;
    assert_eq!(
        (res.status, res.code()),
        (StatusCode::NOT_FOUND, "field_not_found")
    );
    assert_eq!(res.body["error"]["path"], "config.sort[0].field");

    let config = json!({
        "filter": { (amount): { "gt": 5 } },
        "sort": [{ "field": amount, "dir": "desc" }],
        "group": amount,
        "footer": { (amount): "sum" },
    });
    let res = patch_config(&app, &admin, grid, config).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["config"]["group"], amount);
    assert_eq!(res.body["config"]["footer"], json!({ (amount): "sum" }));
}

#[sqlx::test]
async fn retyping_or_deleting_a_field_cleans_view_settings(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let table = schema["table"]["id"].as_str().unwrap();
    let grid = schema["views"][0]["id"].as_str().unwrap();
    let name = schema["fields"][0]["id"].as_str().unwrap();
    let amount = app
        .add_field(&admin, table, json!({ "name": "Amount", "type": "number" }))
        .await;
    let amount = amount["id"].as_str().unwrap();
    let res = patch_config(
        &app,
        &admin,
        grid,
        json!({
            "filter": { "and": [{ (amount): { "gt": 5 } }, { (name): { "contains": "a" } }] },
            "sort": [{ "field": amount, "dir": "desc" }],
            "group": amount,
            "footer": { (amount): "sum" },
        }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let config = || async {
        app.get(&format!("/api/tables/{table}"), Some(&admin))
            .await
            .body["views"][0]["config"]
            .clone()
    };

    // As text, "gt" and "sum" no longer apply; sorting and grouping still do.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{amount}"),
            Some(json!({ "type": "text" })),
            Some(&admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let c = config().await;
    assert_eq!(
        c["filter"],
        json!({ "and": [{ (name): { "contains": "a" } }] })
    );
    assert_eq!(c["sort"], json!([{ "field": amount, "dir": "desc" }]));
    assert_eq!(c["group"], amount);
    assert_eq!(c["footer"], json!({}));

    app.call(
        Method::DELETE,
        &format!("/api/fields/{amount}"),
        None,
        Some(&admin),
    )
    .await;
    let c = config().await;
    assert_eq!(
        c["filter"],
        json!({ "and": [{ (name): { "contains": "a" } }] })
    );
    assert_eq!(c["sort"], json!([]));
    assert_eq!(c["group"], Value::Null);
}

async fn create_view(
    app: &TestApp,
    admin: &str,
    table: &str,
    name: &str,
    kind: &str,
) -> TestResponse {
    app.call(
        Method::POST,
        &format!("/api/tables/{table}/views"),
        Some(json!({ "name": name, "type": kind })),
        Some(admin),
    )
    .await
}

#[sqlx::test]
async fn kanban_views_start_stacked_by_the_first_single_select(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let res = create_view(&app, &inv.admin, &inv.table, "Board", "kanban").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["config"]["stack"], inv.f("status"));
    assert_eq!(
        res.body["config"]["cardFields"],
        json!([inv.f("notes"), inv.f("amount")])
    );
    assert_eq!(res.body["config"]["hiddenStacks"], json!([]));

    // Grid views keep empty kanban settings.
    let res = create_view(&app, &inv.admin, &inv.table, "Grid 2", "grid").await;
    assert_eq!(res.body["config"]["stack"], Value::Null);
    assert_eq!(res.body["config"]["cardFields"], json!([]));
}

#[sqlx::test]
async fn kanban_settings_are_checked_and_cleaned_up(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let board = create_view(&app, &inv.admin, &inv.table, "Board", "kanban")
        .await
        .body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let (status, amount, notes) = (inv.f("status"), inv.f("amount"), inv.f("notes"));

    let res = patch_config(&app, &inv.admin, &board, json!({ "stack": amount })).await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], "config.stack");
    let res = patch_config(&app, &inv.admin, &board, json!({ "stack": "fld_nope00" })).await;
    assert_eq!(res.code(), "field_not_found");
    let res = patch_config(
        &app,
        &inv.admin,
        &board,
        json!({ "cardFields": [notes, "fld_nope00"] }),
    )
    .await;
    assert_eq!(res.code(), "field_not_found");
    assert_eq!(res.body["error"]["path"], "config.cardFields[1]");
    let res = patch_config(
        &app,
        &inv.admin,
        &board,
        json!({ "cardFields": [notes, notes] }),
    )
    .await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], "config.cardFields[1]");
    // Unknown hidden stacks are fine: a deleted choice needs no cleanup.
    let res = patch_config(
        &app,
        &inv.admin,
        &board,
        json!({ "stack": status, "cardFields": [amount, notes], "hiddenStacks": ["cho_gone00"] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);

    let config = || async {
        let schema = app
            .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
            .await;
        schema.body["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == board.as_str())
            .unwrap()["config"]
            .clone()
    };

    // Retyped away from single select: the board stops stacking.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{status}"),
            Some(json!({ "type": "text" })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(config().await["stack"], Value::Null);

    let res = app
        .call(
            Method::DELETE,
            &format!("/api/fields/{amount}"),
            None,
            Some(&inv.admin),
        )
        .await;
    assert!(res.status.is_success(), "{}", res.text);
    let c = config().await;
    assert_eq!(c["cardFields"], json!([notes]));
    assert_eq!(c["hiddenStacks"], json!(["cho_gone00"]));
}

#[sqlx::test]
async fn gallery_and_calendar_views_start_with_sensible_settings(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let site = app
        .add_field(
            &inv.admin,
            &inv.table,
            json!({ "name": "Photo", "type": "url" }),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let res = create_view(&app, &inv.admin, &inv.table, "Cards", "gallery").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["type"], "gallery");
    assert_eq!(res.body["config"]["cover"], site.as_str());
    assert_eq!(
        res.body["config"]["cardFields"],
        json!([
            inv.f("notes"),
            inv.f("amount"),
            inv.f("status"),
            inv.f("issued")
        ])
    );

    let res = create_view(&app, &inv.admin, &inv.table, "Due", "calendar").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["type"], "calendar");
    assert_eq!(res.body["config"]["dateField"], inv.f("issued"));
    assert_eq!(res.body["config"]["form"], Value::Null);
}

#[sqlx::test]
async fn gallery_and_calendar_settings_are_checked_and_cleaned_up(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let site = app
        .add_field(
            &inv.admin,
            &inv.table,
            json!({ "name": "Photo", "type": "url" }),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let gallery = create_view(&app, &inv.admin, &inv.table, "Cards", "gallery")
        .await
        .body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let calendar = create_view(&app, &inv.admin, &inv.table, "Due", "calendar")
        .await
        .body["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let file = app
        .add_field(
            &inv.admin,
            &inv.table,
            json!({ "name": "Files", "type": "attachment" }),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let res = patch_config(&app, &inv.admin, &gallery, json!({ "cover": file })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["config"]["cover"], file);
    let res = patch_config(&app, &inv.admin, &gallery, json!({ "cover": site })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);

    let res = patch_config(
        &app,
        &inv.admin,
        &gallery,
        json!({ "cover": inv.f("notes") }),
    )
    .await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], "config.cover");
    let res = patch_config(
        &app,
        &inv.admin,
        &calendar,
        json!({ "dateField": inv.f("amount") }),
    )
    .await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], "config.dateField");
    let res = patch_config(
        &app,
        &inv.admin,
        &calendar,
        json!({ "dateField": inv.f("issued") }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);

    let config = |id: String| {
        let app = &app;
        let inv = &inv;
        async move {
            let schema = app
                .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
                .await;
            schema.body["views"]
                .as_array()
                .unwrap()
                .iter()
                .find(|v| v["id"] == id.as_str())
                .unwrap()["config"]
                .clone()
        }
    };

    // Retyped away: the cover and the calendar's date field go.
    for (field, to) in [(site.as_str(), "text"), (inv.f("issued"), "text")] {
        let res = app
            .call(
                Method::PATCH,
                &format!("/api/fields/{field}"),
                Some(json!({ "type": to })),
                Some(&inv.admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    }
    assert_eq!(config(gallery.clone()).await["cover"], Value::Null);
    assert_eq!(config(calendar.clone()).await["dateField"], Value::Null);
}

#[sqlx::test]
async fn a_list_view_puts_the_first_three_other_fields_on_its_rows(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let res = create_view(&app, &inv.admin, &inv.table, "List", "list").await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["type"], "list");
    assert_eq!(
        res.body["config"]["cardFields"],
        json!([inv.f("notes"), inv.f("amount"), inv.f("status")])
    );
}

/// The todo and notes view types became app templates (#138).
#[sqlx::test]
async fn the_removed_view_types_are_refused(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    for kind in ["todo", "notes"] {
        let res = app
            .call(
                Method::POST,
                &format!("/api/tables/{}/views", inv.table),
                Some(json!({ "name": "Old", "type": kind })),
                Some(&inv.admin),
            )
            .await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{kind}: {}", res.text);
    }
}

#[sqlx::test]
async fn automations_tick_a_checkbox_and_clean_it_up(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let board = create_view(&app, &inv.admin, &inv.table, "Board", "kanban").await;
    let board = board.body["id"].as_str().unwrap().to_owned();
    let rule = json!([{ "column": "cho_gone00", "tick": inv.f("done") }]);

    // The tick has to be a checkbox.
    let res = patch_config(
        &app,
        &inv.admin,
        &board,
        json!({ "stack": inv.f("status"), "automations": [{ "column": "cho_gone00", "tick": inv.f("notes") }] }),
    )
    .await;
    assert_eq!(res.code(), "invalid_value");
    assert_eq!(res.body["error"]["path"], "config.automations[0].tick");

    let res = patch_config(
        &app,
        &inv.admin,
        &board,
        json!({ "stack": inv.f("status"), "automations": rule }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["config"]["automations"], rule);

    let config = || async {
        let schema = app
            .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
            .await;
        schema.body["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == board.as_str())
            .unwrap()["config"]
            .clone()
    };

    // Retyped away from checkbox: the rule that ticks it goes.
    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", inv.f("done")),
            Some(json!({ "type": "text" })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(config().await["automations"], json!([]));
}

#[sqlx::test]
async fn a_board_that_stops_stacking_drops_its_automations(pool: PgPool) {
    let app = TestApp::new(pool);
    let inv = app.invoices().await;
    let board = create_view(&app, &inv.admin, &inv.table, "Board", "kanban").await;
    let board = board.body["id"].as_str().unwrap().to_owned();
    let res = patch_config(
        &app,
        &inv.admin,
        &board,
        json!({ "stack": inv.f("status"), "automations": [{ "column": "cho_gone00", "tick": inv.f("done") }] }),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);

    let res = app
        .call(
            Method::PATCH,
            &format!("/api/fields/{}", inv.f("status")),
            Some(json!({ "type": "text" })),
            Some(&inv.admin),
        )
        .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    let schema = app
        .get(&format!("/api/tables/{}", inv.table), Some(&inv.admin))
        .await;
    let config = &schema.body["views"]
        .as_array()
        .unwrap()
        .iter()
        .find(|v| v["id"] == board.as_str())
        .unwrap()["config"];
    assert_eq!(config["stack"], Value::Null);
    assert_eq!(config["automations"], json!([]));
}

#[sqlx::test]
async fn a_view_keeps_sets_and_removes_a_glyph_icon(pool: PgPool) {
    let app = TestApp::new(pool);
    let (admin, schema) = invoices(&app).await;
    let grid = schema["views"][0]["id"].as_str().unwrap();
    assert_eq!(schema["views"][0]["icon"], Value::Null);
    let patch = |body: Value| {
        let (app, admin) = (&app, &admin);
        async move {
            app.call(
                Method::PATCH,
                &format!("/api/views/{grid}"),
                Some(body),
                Some(admin),
            )
            .await
        }
    };
    let summary_icon = || async {
        let ws = app.get("/api/workspace", Some(&admin)).await;
        ws.body["views"]
            .as_array()
            .unwrap()
            .iter()
            .find(|v| v["id"] == grid)
            .unwrap()["icon"]
            .clone()
    };

    let res = patch(json!({ "icon": { "kind": "glyph", "bits": "111000111" } })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(
        res.body["icon"],
        json!({ "kind": "glyph", "bits": "111000111" })
    );
    assert_eq!(
        summary_icon().await,
        json!({ "kind": "glyph", "bits": "111000111" })
    );

    let res = patch(json!({ "name": "Everything" })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["icon"]["bits"], "111000111");

    let res = patch(json!({ "icon": { "kind": "emoji", "value": "💰" } })).await;
    assert_eq!(res.status, StatusCode::BAD_REQUEST, "{}", res.text);
    assert_eq!(res.body["error"]["path"], "icon");

    let res = patch(json!({ "icon": null })).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.text);
    assert_eq!(res.body["icon"], Value::Null);
    assert_eq!(summary_icon().await, Value::Null);
}
