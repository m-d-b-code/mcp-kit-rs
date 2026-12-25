//! The fetcher against a site on the loopback.
#![cfg(feature = "fetch")]

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use axum::Router;
use axum::http::{HeaderMap, StatusCode};
use axum::response::Redirect;
use axum::routing::get;
use mcp_kit::fetch::{FetchError, Fetcher, Options};

async fn site() -> (String, Arc<AtomicU32>) {
    let hits = Arc::new(AtomicU32::new(0));
    let count = hits.clone();
    let app = Router::new()
        .route(
            "/flaky",
            get(move || {
                let n = count.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n == 0 {
                        (StatusCode::BAD_GATEWAY, "non")
                    } else {
                        (StatusCode::OK, "oui")
                    }
                }
            }),
        )
        .route(
            "/set",
            get(|| async { ([("set-cookie", "a=1; Path=/")], Redirect::to("/headers")) }),
        )
        .route(
            "/headers",
            get(|h: HeaderMap| async move {
                let of = |n: &str| {
                    h.get(n)
                        .and_then(|v| v.to_str().ok())
                        .unwrap_or("-")
                        .to_owned()
                };
                format!(
                    "{}|{}|{}|{}",
                    of("cookie"),
                    of("accept-language"),
                    of("accept-encoding"),
                    of("user-agent")
                )
            }),
        )
        .route(
            "/away",
            get(|| async { Redirect::to("http://elsewhere.test/") }),
        )
        .route(
            "/wall",
            get(|| async { (StatusCode::FORBIDDEN, "<title>Just a moment...</title>") }),
        )
        .route("/no", get(|| async { StatusCode::FORBIDDEN }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, hits)
}

fn fetcher() -> Fetcher {
    let mut options = Options::new(&["127.0.0.1"]);
    options.min_gap = Duration::from_millis(1);
    options.retry_wait = Duration::from_millis(1);
    Fetcher::new(options).unwrap()
}

#[tokio::test]
async fn tries_again_after_a_passing_failure() {
    let (base, hits) = site().await;
    let page = fetcher().get(&format!("{base}/flaky")).await.unwrap();
    assert_eq!(
        (page.body.as_str(), hits.load(Ordering::SeqCst)),
        ("oui", 2)
    );
}

#[tokio::test]
async fn follows_a_redirect_with_the_cookies_and_headers_of_a_browser() {
    let (base, _) = site().await;
    let page = fetcher().get(&format!("{base}/set")).await.unwrap();
    assert_eq!(page.url, format!("{base}/headers"));
    // The order of the compressions is a browser's: anti-robot services compare it.
    assert!(
        page.body
            .starts_with("a=1|fr-FR,fr;q=0.9|gzip, deflate, br, zstd|Mozilla/5.0"),
        "{}",
        page.body
    );
}

#[tokio::test]
async fn tells_the_failures_apart() {
    let (base, _) = site().await;
    let f = fetcher();
    let why = async |path: &str| f.get(&format!("{base}{path}")).await.unwrap_err();
    assert!(matches!(why("/missing").await, FetchError::Gone(_)));
    assert!(matches!(why("/no").await, FetchError::Status(403, _)));
    assert!(matches!(why("/wall").await, FetchError::Challenge(_)));
    assert_eq!(
        why("/away").await,
        FetchError::OffSite("http://elsewhere.test/".to_owned())
    );
    assert!(matches!(
        f.get("http://localhost/").await,
        Err(FetchError::OffSite(_))
    ));
}

#[tokio::test]
async fn spaces_the_requests_out_even_when_asked_at_once() {
    let (base, _) = site().await;
    let mut options = Options::new(&["127.0.0.1"]);
    options.min_gap = Duration::from_millis(80);
    let f = Fetcher::new(options).unwrap();
    let url = format!("{base}/headers");
    let start = std::time::Instant::now();
    let (a, b, c) = tokio::join!(f.get(&url), f.get(&url), f.get(&url));
    assert!(a.is_ok() && b.is_ok() && c.is_ok());
    assert!(start.elapsed() >= Duration::from_millis(160));
}
