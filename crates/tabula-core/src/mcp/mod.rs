//! The MCP server at `/mcp`, so AI agents can read and edit records.
//!
//! Streamable HTTP in its stateless form: every message is a POST that gets
//! one JSON response, with no session and no event stream. Agents sign in
//! with a personal access token (`Authorization: Bearer tab_…`) and can do
//! what the token's owner can do through the web API, minus what its scope
//! or `MCP_ALLOW_DELETE` holds back.

mod tools;

use axum::{
    Json,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::{
    auth::api_token::{self, TokenUser},
    state::AppState,
};

/// Newest first; a client asking for another version gets the newest.
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-11-25", "2025-06-18", "2025-03-26"];

const INSTRUCTIONS: &str = "Tablue is a database with a spreadsheet UI: projects hold tables, \
tables hold fields (columns) and rows (records). Start with list_tables, then get_table_schema \
for the fields of a table before querying or writing. Fields can be named by name or ID. \
To set up new data, create_project, create_table (with its fields) and create_fields build the schema; \
update_field changes a field after it exists (name, single select options, default, decimals, currency, type) \
and rename_table renames a table. delete_field and delete_table need the delete grant and MCP_ALLOW_DELETE. \
Apps are one TypeScript file each that runs in the workspace on granted tables. Start with list_apps \
or new_app_prompt and follow the prompt, run check_app before saving, and always pass base_version to \
update_app. Access can't be changed over MCP: suggest changes for a person to make in Edit app.";

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
const INVALID_PARAMS: i64 = -32602;

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn reply(status: StatusCode, body: Value) -> Response {
    (status, Json(body)).into_response()
}

fn unauthorized(message: &str) -> Response {
    let mut res = reply(
        StatusCode::UNAUTHORIZED,
        rpc_error(Value::Null, INVALID_REQUEST, message),
    );
    res.headers_mut()
        .insert(header::WWW_AUTHENTICATE, HeaderValue::from_static("Bearer"));
    res
}

pub async fn handle(State(state): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(secret) = api_token::bearer(&headers) else {
        return unauthorized(
            "Send a Tablue access token as Authorization: Bearer <token>. Make one in Settings.",
        );
    };
    let caller = match api_token::lookup(&state.pool, secret).await {
        Ok(Some(caller)) => caller,
        Ok(None) => return unauthorized("This access token is revoked or invalid."),
        Err(err) => {
            tracing::error!(error = %err, "looking up an access token failed");
            return reply(
                StatusCode::INTERNAL_SERVER_ERROR,
                rpc_error(Value::Null, -32603, "Something went wrong"),
            );
        }
    };
    if !state.mcp_limiter.try_acquire(&caller.token_id) {
        return reply(
            StatusCode::TOO_MANY_REQUESTS,
            rpc_error(
                Value::Null,
                INVALID_REQUEST,
                "Too many requests. Slow down and try again in a minute.",
            ),
        );
    }

    let Ok(msg) = serde_json::from_slice::<Value>(&body) else {
        return reply(
            StatusCode::BAD_REQUEST,
            rpc_error(Value::Null, PARSE_ERROR, "The body isn't JSON"),
        );
    };
    let Some(obj) = msg.as_object() else {
        return reply(
            StatusCode::BAD_REQUEST,
            rpc_error(
                Value::Null,
                INVALID_REQUEST,
                "Send one JSON-RPC message per request",
            ),
        );
    };
    // Notifications and responses need no answer.
    let (Some(id), Some(method)) = (obj.get("id"), obj.get("method").and_then(Value::as_str))
    else {
        return StatusCode::ACCEPTED.into_response();
    };
    let params = obj.get("params").cloned().unwrap_or(Value::Null);
    let result = match method {
        "initialize" => Ok(initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" | "tools/call" => match tools::Reach::load(&state, &caller).await {
            Ok(reach) if method == "tools/list" => {
                Ok(json!({ "tools": tools::list(&state, &caller, &reach) }))
            }
            Ok(reach) => call(&state, &caller, &reach, &params).await,
            Err(err) => {
                tracing::error!(error = %err.message, "loading a token's access failed");
                Err((-32603, "Something went wrong".to_owned()))
            }
        },
        _ => Err((METHOD_NOT_FOUND, format!("No method '{method}'"))),
    };
    let body = match result {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => rpc_error(id.clone(), code, &message),
    };
    reply(StatusCode::OK, body)
}

fn initialize(params: &Value) -> Value {
    let asked = params["protocolVersion"].as_str().unwrap_or_default();
    let version = PROTOCOL_VERSIONS
        .into_iter()
        .find(|v| *v == asked)
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": { "tools": { "listChanged": false } },
        "serverInfo": { "name": "tablue", "version": env!("CARGO_PKG_VERSION") },
        "instructions": INSTRUCTIONS,
    })
}

async fn call(
    state: &AppState,
    caller: &TokenUser,
    reach: &tools::Reach,
    params: &Value,
) -> Result<Value, (i64, String)> {
    let Some(name) = params["name"].as_str() else {
        return Err((INVALID_PARAMS, "Name the tool to call".to_owned()));
    };
    let args = match &params["arguments"] {
        Value::Null => json!({}),
        args => args.clone(),
    };
    let outcome = api_token::ACTING
        .scope(
            caller.token_id.clone(),
            tools::call(state, caller, reach, name, args),
        )
        .await
        .ok_or_else(|| (INVALID_PARAMS, format!("No tool '{name}'")))?;
    Ok(match outcome {
        Ok(value) => json!({ "content": [{ "type": "text", "text": value.to_string() }] }),
        Err(message) => {
            json!({ "content": [{ "type": "text", "text": message }], "isError": true })
        }
    })
}

/// GET would open an event stream, which a stateless server doesn't offer.
pub async fn method_not_allowed() -> Response {
    let mut res = StatusCode::METHOD_NOT_ALLOWED.into_response();
    res.headers_mut()
        .insert(header::ALLOW, HeaderValue::from_static("POST"));
    res
}
