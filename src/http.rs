//! `/health` without a token, `/mcp` behind `x-mcp-token`, nothing else. `/health` says nothing
//! about the project's upstreams: their outage must not get a healthy server restarted.

use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use rmcp::ServerHandler;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use serde_json::json;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::config::Listen;

/// What both ends of the bridge agree on, as in `@m-d-b-code/mcp-kit/protocol`.
pub const TOKEN_HEADER: &str = "x-mcp-token";
pub const MCP_PATH: &str = "/mcp";
pub const HEALTH_PATH: &str = "/health";

/// Enough for any tool that takes no document as argument.
pub const MAX_BODY_BYTES: usize = 64 * 1024;

fn digest(secret: &str) -> [u8; 32] {
    Sha256::digest(secret.as_bytes()).into()
}

// Constant time on fixed-length digests: `==` leaks the length of the matching prefix.
fn same_secret(presented: &str, expected: &[u8; 32]) -> bool {
    !presented.is_empty() && bool::from(digest(presented).ct_eq(expected))
}

fn refusal(status: StatusCode, error: &str) -> Response {
    (status, Json(json!({ "error": error }))).into_response()
}

async fn require_token(
    State(expected): State<Arc<[u8; 32]>>,
    request: Request,
    next: Next,
) -> Response {
    let presented = request
        .headers()
        .get(TOKEN_HEADER)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    if !same_secret(presented, &expected) {
        return refusal(
            StatusCode::UNAUTHORIZED,
            "Missing or invalid authentication header.",
        );
    }
    next.run(request).await
}

/// The whole HTTP surface; `shutdown` also ends the MCP requests in flight. `tools` is called for
/// each request: hand it a cheap clone of the server's state.
pub fn router<S, F>(
    token: &str,
    max_body_bytes: usize,
    shutdown: CancellationToken,
    tools: F,
) -> Router
where
    S: ServerHandler + Send + 'static,
    F: Fn() -> S + Send + Sync + 'static,
{
    let config = StreamableHttpServerConfig::default()
        // Stateless and JSON, like the Node kit: a 2025-era client gets one exchange per request.
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_sse_keep_alive(None)
        // The bridge reaches us as `<name>-mcp:<port>` on a Docker network; the token is the guard,
        // and no browser is ever pointed here.
        .disable_allowed_hosts()
        .with_max_request_body_bytes(max_body_bytes)
        .with_cancellation_token(shutdown);
    let mcp = StreamableHttpService::new(
        move || Ok(tools()),
        Arc::new(LocalSessionManager::default()),
        config,
    );

    let protected =
        Router::new()
            .route_service(MCP_PATH, mcp)
            .route_layer(middleware::from_fn_with_state(
                Arc::new(digest(token)),
                require_token,
            ));

    Router::new()
        .route(
            HEALTH_PATH,
            get(|| async { Json(json!({ "status": "ok" })) }),
        )
        .merge(protected)
        .fallback(|| async { refusal(StatusCode::NOT_FOUND, "Unknown path.") })
}

/// Listens, and closes cleanly on SIGINT / SIGTERM (`docker stop`).
/// `about` ends the startup line with what the logs should tell of the settings.
pub async fn serve<S, F>(
    listen: &Listen,
    max_body_bytes: usize,
    about: Option<&str>,
    tools: F,
) -> std::io::Result<()>
where
    S: ServerHandler + Send + 'static,
    F: Fn() -> S + Send + Sync + 'static,
{
    let listener = TcpListener::bind((listen.host.as_str(), listen.port)).await?;
    let shutdown = CancellationToken::new();
    let app = router(&listen.token, max_body_bytes, shutdown.clone(), tools);
    let about = about.map_or_default(|about| format!(" — {about}"));
    tracing::info!(
        "à l'écoute sur {}:{}{MCP_PATH}{about}",
        listen.host,
        listen.port
    );
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            stop_signal().await;
            shutdown.cancel();
        })
        .await
}

async fn stop_signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let (Ok(mut term), Ok(mut int)) = (
        signal(SignalKind::terminate()),
        signal(SignalKind::interrupt()),
    ) else {
        tracing::error!("signal handlers unavailable, stopping");
        return;
    };
    tokio::select! {
        _ = term.recv() => {},
        _ = int.recv() => {},
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_secrets_whole() {
        let expected = digest("a-secret");
        assert!(same_secret("a-secret", &expected));
        assert!(!same_secret("a-secre", &expected));
        assert!(!same_secret("", &digest("")));
    }
}
