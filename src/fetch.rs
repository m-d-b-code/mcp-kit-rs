//! Pages of sites that turn plain HTTP clients away, without a browser: the TLS and HTTP/2
//! handshakes are a browser's own, which is what most of these sites look at. A site that runs a
//! script to decide (GG.deals, La Centrale) still answers 403: that one needs a real browser.
//!
//! One `Fetcher` per site: it keeps the site's cookies and spaces its requests out.

use std::fmt;
use std::time::Duration;

use tokio::sync::Mutex;
use tokio::time::Instant;
use url::Url;
use wreq::redirect::Policy;

const MAX_REDIRECTS: usize = 10;

/// Titles of the pages served in place of the real one, lowercase. Matched from the start: an event
/// may well be called « L'instant ».
const CHALLENGE_TITLES: [&str; 4] = [
    "just a moment",
    "un instant",
    "vercel security checkpoint",
    "attention required! | cloudflare",
];

/// Whose handshake to present. A site can refuse one and take the other.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Browser {
    #[default]
    Chrome,
    Firefox,
}

#[derive(Debug, Clone)]
pub struct Options {
    pub browser: Browser,
    /// The only hosts asked, redirects included (`www.example.com`, exact).
    pub hosts: Vec<String>,
    pub accept_language: String,
    /// For one attempt, body included.
    pub timeout: Duration,
    /// Between the end of a request and the start of the next one.
    pub min_gap: Duration,
    pub attempts: u32,
    /// Before the second attempt; doubles each time.
    pub retry_wait: Duration,
}

impl Options {
    #[must_use]
    pub fn new(hosts: &[&str]) -> Self {
        Self {
            browser: Browser::default(),
            hosts: hosts.iter().map(|h| (*h).to_owned()).collect(),
            accept_language: "fr-FR,fr;q=0.9".to_owned(),
            timeout: Duration::from_secs(25),
            min_gap: Duration::from_secs(1),
            attempts: 3,
            retry_wait: Duration::from_secs(2),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FetchError {
    /// 404 or 410: the page is no longer there, trying again is pointless.
    Gone(String),
    /// The site answered, but not with the page.
    Status(u16, String),
    /// An anti-robot page in place of the real one.
    Challenge(String),
    /// Not one of the hosts this fetcher may ask.
    OffSite(String),
    /// No answer: name resolution, connection, timeout.
    Network(String),
}

impl FetchError {
    fn worth_retrying(&self) -> bool {
        match self {
            Self::Network(_) | Self::Challenge(_) => true,
            Self::Status(status, _) => *status == 429 || *status >= 500,
            Self::Gone(_) | Self::OffSite(_) => false,
        }
    }
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Gone(url) => write!(f, "Page introuvable : {url}"),
            Self::Status(status, url) => write!(f, "Le site a répondu {status} sur {url}."),
            Self::Challenge(url) => write!(
                f,
                "Le site a répondu par une vérification anti-robot au lieu de la page {url}."
            ),
            Self::OffSite(url) => write!(f, "Adresse hors des sites prévus : {url}"),
            Self::Network(why) => write!(f, "Le site n'a pas répondu : {why}"),
        }
    }
}

impl std::error::Error for FetchError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    /// After redirects.
    pub url: String,
    pub body: String,
}

pub struct Fetcher {
    client: wreq::Client,
    options: Options,
    /// When the last request ended; held during one, so that they queue.
    turn: Mutex<Option<Instant>>,
}

impl fmt::Debug for Fetcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Fetcher")
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

fn allowed(hosts: &[String], url: &str) -> bool {
    Url::parse(url).is_ok_and(|url| {
        matches!(url.scheme(), "http" | "https")
            && url
                .host_str()
                .is_some_and(|host| hosts.iter().any(|h| h == host))
    })
}

fn is_challenge(html: &str) -> bool {
    let Some((_, rest)) = html.split_once("<title") else {
        return false;
    };
    let Some((_, rest)) = rest.split_once('>') else {
        return false;
    };
    let title = rest
        .split('<')
        .next()
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    CHALLENGE_TITLES.iter().any(|t| title.starts_with(t))
}

/// The whole chain: the outermost message alone does not say what failed.
fn chain(err: &dyn std::error::Error) -> String {
    let mut text = err.to_string();
    let mut source = err.source();
    while let Some(err) = source {
        text = format!("{text} : {err}");
        source = err.source();
    }
    text
}

impl Fetcher {
    pub fn new(options: Options) -> Result<Self, FetchError> {
        let emulation = match options.browser {
            Browser::Chrome => wreq_util::Emulation::Chrome149,
            Browser::Firefox => wreq_util::Emulation::Firefox151,
        };
        let hosts = options.hosts.clone();
        let client = wreq::Client::builder()
            .emulation(emulation)
            .cookie_store(true)
            .timeout(options.timeout)
            // A hop elsewhere is handed back as it is: `once` reports it.
            .redirect(Policy::custom(move |attempt| {
                if attempt.previous.len() <= MAX_REDIRECTS
                    && allowed(&hosts, &attempt.uri.to_string())
                {
                    attempt.follow()
                } else {
                    attempt.stop()
                }
            }))
            .build()
            .map_err(|err| FetchError::Network(chain(&err)))?;
        Ok(Self {
            client,
            options,
            turn: Mutex::new(None),
        })
    }

    pub async fn get(&self, url: &str) -> Result<Page, FetchError> {
        if !allowed(&self.options.hosts, url) {
            return Err(FetchError::OffSite(url.to_owned()));
        }
        let mut turn = self.turn.lock().await;
        let mut wait = self.options.retry_wait;
        let mut attempt = 1;
        loop {
            if let Some(ended) = *turn {
                tokio::time::sleep_until(ended + self.options.min_gap).await;
            }
            let result = self.once(url).await;
            *turn = Some(Instant::now());
            match result {
                Err(err) if err.worth_retrying() && attempt < self.options.attempts => {
                    tracing::debug!(target: "fetch", "attempt {attempt}: {err}");
                    tokio::time::sleep(wait).await;
                    wait *= 2;
                    attempt += 1;
                }
                result => return result,
            }
        }
    }

    async fn once(&self, url: &str) -> Result<Page, FetchError> {
        let network = |err: wreq::Error| FetchError::Network(chain(&err));
        let response = self
            .client
            .get(url)
            .header("accept-language", self.options.accept_language.as_str())
            .send()
            .await
            .map_err(network)?;
        let status = response.status();
        let url = response.uri().to_string();
        if matches!(status.as_u16(), 404 | 410) {
            return Err(FetchError::Gone(url));
        }
        if status.is_redirection() {
            let target = response
                .headers()
                .get("location")
                .and_then(|l| l.to_str().ok())
                .unwrap_or("?");
            return Err(FetchError::OffSite(target.to_owned()));
        }
        let body = response.text().await.map_err(network)?;
        // Before the status: these pages come with a 403, a 429 or a 503 as well as a 200.
        if is_challenge(&body) {
            return Err(FetchError::Challenge(url));
        }
        if !status.is_success() {
            return Err(FetchError::Status(status.as_u16(), url));
        }
        Ok(Page { url, body })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_a_challenge_from_a_page_that_mentions_one() {
        assert!(is_challenge("<html><title>Just a moment...</title>"));
        assert!(is_challenge("<title data-x> Un instant…</title>"));
        assert!(!is_challenge("<title>L'instant festival</title>"));
        assert!(!is_challenge("<p>just a moment</p>"));
    }

    #[test]
    fn asks_only_the_hosts_given() {
        let hosts = ["www.example.com".to_owned()];
        assert!(allowed(&hosts, "https://www.example.com/a"));
        assert!(!allowed(&hosts, "https://www.example.com.evil.test/"));
        assert!(!allowed(&hosts, "https://evil.test/@www.example.com"));
        assert!(!allowed(&hosts, "file://www.example.com/etc"));
    }
}
