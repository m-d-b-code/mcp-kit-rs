//! The HTTP contract the gateway relies on, over a server without a single tool.

use mcp_kit::http::{MAX_BODY_BYTES, router};
use rmcp::ServerHandler;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

const TOKEN: &str = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";

struct Bare;
impl ServerHandler for Bare {}

async fn listening(max_body_bytes: usize) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = router(TOKEN, max_body_bytes, CancellationToken::new(), || Bare);
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    base
}

async fn post(base: &str, token: Option<&str>, body: &Value) -> reqwest::Response {
    let mut request = reqwest::Client::new()
        .post(format!("{base}/mcp"))
        .header("accept", "application/json, text/event-stream")
        .header("mcp-protocol-version", "2026-07-28")
        .header("mcp-method", "server/discover")
        .json(body);
    if let Some(token) = token {
        request = request.header("x-mcp-token", token);
    }
    request.send().await.unwrap()
}

#[tokio::test]
async fn answers_the_healthcheck_without_a_token_and_nothing_else() {
    let base = listening(MAX_BODY_BYTES).await;
    let health = reqwest::get(format!("{base}/health")).await.unwrap();
    assert_eq!(health.status(), 200);
    assert_eq!(
        health.json::<Value>().await.unwrap(),
        json!({ "status": "ok" })
    );
    assert_eq!(post(&base, None, &json!({})).await.status(), 401);
    let wrong = format!("{TOKEN}y");
    assert_eq!(post(&base, Some(&wrong), &json!({})).await.status(), 401);
    let other = reqwest::get(format!("{base}/other")).await.unwrap();
    assert_eq!(other.status(), 404);
}

#[tokio::test]
async fn refuses_a_body_over_the_limit_the_server_chose() {
    let body = json!({ "padding": "x".repeat(MAX_BODY_BYTES) });
    let strict = listening(MAX_BODY_BYTES).await;
    assert_eq!(post(&strict, Some(TOKEN), &body).await.status(), 413);
    let wide = listening(8 * MAX_BODY_BYTES).await;
    assert_ne!(post(&wide, Some(TOKEN), &body).await.status(), 413);
}

#[tokio::test]
async fn speaks_the_2026_revision_without_a_session() {
    let base = listening(MAX_BODY_BYTES).await;
    let body = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "server/discover",
        "params": { "_meta": {
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientInfo": { "name": "tests", "version": "1.0.0" },
            "io.modelcontextprotocol/clientCapabilities": {}
        } }
    });
    let response = post(&base, Some(TOKEN), &body).await;
    assert_eq!(response.status(), 200);
    assert!(response.headers().get("mcp-session-id").is_none());
    let body: Value = response.json().await.unwrap();
    let versions = body["result"]["supportedVersions"].as_array().unwrap();
    assert!(versions.contains(&json!("2026-07-28")), "{body}");
}
