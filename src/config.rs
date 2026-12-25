//! Settings, read once at startup: a missing or malformed one stops the server with exit code 2
//! instead of failing at the first question. Each server keeps its own `Config`, read through `Env`.

use std::fmt;
use std::path::PathBuf;

pub const MIN_TOKEN_LENGTH: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConfigError(pub String);

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ConfigError {}

/// What the bridge dictates: where to listen, and the secret it presents in `x-mcp-token`.
#[derive(Clone)]
pub struct Listen {
    pub token: String,
    pub host: String,
    pub port: u16,
}

// Hand-written so that the token never reaches a log line.
impl fmt::Debug for Listen {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Listen")
            .field("token", &"[redacted]")
            .field("host", &self.host)
            .field("port", &self.port)
            .finish()
    }
}

/// The gateway's endpoint for the runs of a timer. `Debug` leaves the token out.
#[derive(Clone, PartialEq, Eq)]
pub struct JobsReport {
    /// Without a trailing slash.
    pub url: String,
    pub token: String,
}

impl fmt::Debug for JobsReport {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JobsReport")
            .field("url", &self.url)
            .field("token", &"[redacted]")
            .finish()
    }
}

/// The variables of one server, `<PREFIX>_…`. A blank one counts as absent: that is what an empty
/// line of a `.env` gives.
pub struct Env<'a> {
    prefix: &'a str,
    lookup: &'a dyn Fn(&str) -> Option<String>,
}

impl fmt::Debug for Env<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Env")
            .field("prefix", &self.prefix)
            .finish_non_exhaustive()
    }
}

impl<'a> Env<'a> {
    /// `lookup` is `|name| std::env::var(name).ok()` outside tests.
    #[must_use]
    pub fn new(prefix: &'a str, lookup: &'a dyn Fn(&str) -> Option<String>) -> Self {
        Self { prefix, lookup }
    }

    #[must_use]
    pub fn name(&self, suffix: &str) -> String {
        format!("{}_{suffix}", self.prefix)
    }

    /// A variable by its whole name, for the few that several servers share.
    #[must_use]
    pub fn shared(&self, name: &str) -> Option<String> {
        (self.lookup)(name)
            .map(|v| v.trim().to_owned())
            .filter(|v| !v.is_empty())
    }

    #[must_use]
    pub fn text(&self, suffix: &str) -> Option<String> {
        self.shared(&self.name(suffix))
    }

    pub fn integer(
        &self,
        suffix: &str,
        default: i64,
        min: i64,
        max: i64,
    ) -> Result<i64, ConfigError> {
        let Some(raw) = self.text(suffix) else {
            return Ok(default);
        };
        match raw.parse::<i64>() {
            Ok(n) if (min..=max).contains(&n) => Ok(n),
            _ => Err(ConfigError(format!(
                "invalid {}: {raw:?} (an integer from {min} to {max})",
                self.name(suffix)
            ))),
        }
    }

    /// `<PREFIX>_DATA_DIR`, the volume.
    #[must_use]
    pub fn data_dir(&self) -> PathBuf {
        self.text("DATA_DIR")
            .map_or_else(|| PathBuf::from("/data"), PathBuf::from)
    }

    /// `<PREFIX>_MCP_TOKEN` (required), `<PREFIX>_MCP_HOST`, `<PREFIX>_MCP_PORT`.
    pub fn listen(&self, default_port: u16) -> Result<Listen, ConfigError> {
        // No default and no tokenless mode: a missing guard would otherwise never be noticed.
        let name = self.name("MCP_TOKEN");
        let token = self
            .text("MCP_TOKEN")
            .ok_or_else(|| ConfigError(format!("{name} is missing from the environment.")))?;
        if token.chars().count() < MIN_TOKEN_LENGTH {
            return Err(ConfigError(format!(
                "{name} is shorter than {MIN_TOKEN_LENGTH} characters."
            )));
        }
        // Inside a container the loopback is reachable by nobody else.
        let host = self
            .text("MCP_HOST")
            .unwrap_or_else(|| "0.0.0.0".to_owned());
        let port = match self.text("MCP_PORT") {
            None => default_port,
            Some(raw) => raw
                .parse()
                .map_err(|_| ConfigError(format!("invalid {}: {raw:?}", self.name("MCP_PORT"))))?,
        };
        Ok(Listen { token, host, port })
    }

    /// `JOBS_REPORT_URL` and `JOBS_REPORT_TOKEN`, both or neither: without them nobody listens and
    /// nothing is sent.
    #[must_use]
    pub fn jobs_report(&self) -> Option<JobsReport> {
        match (
            self.shared("JOBS_REPORT_URL"),
            self.shared("JOBS_REPORT_TOKEN"),
        ) {
            (Some(url), Some(token)) => Some(JobsReport {
                url: url.trim_end_matches('/').to_owned(),
                token,
            }),
            (None, None) => None,
            _ => {
                tracing::warn!(target: "jobs", "JOBS_REPORT_URL and JOBS_REPORT_TOKEN go together: runs not reported");
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx";

    fn with<T>(vars: &[(&str, &str)], read: impl FnOnce(&Env<'_>) -> T) -> T {
        let lookup = |name: &str| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        };
        read(&Env::new("DEMO", &lookup))
    }

    #[test]
    fn refuses_to_listen_without_a_long_enough_token() {
        let why =
            |vars: &[(&str, &str)]| with(vars, |env| env.listen(8790).unwrap_err().to_string());
        assert!(why(&[]).contains("DEMO_MCP_TOKEN is missing"));
        assert!(why(&[("DEMO_MCP_TOKEN", "  ")]).contains("missing"));
        assert!(why(&[("DEMO_MCP_TOKEN", "court")]).contains("32"));
        assert!(
            why(&[("DEMO_MCP_TOKEN", TOKEN), ("DEMO_MCP_PORT", "70000")]).contains("DEMO_MCP_PORT")
        );
    }

    #[test]
    fn defaults_the_address_and_never_prints_the_token() {
        let listen = with(&[("DEMO_MCP_TOKEN", TOKEN)], |env| env.listen(8790)).unwrap();
        assert_eq!((listen.host.as_str(), listen.port), ("0.0.0.0", 8790));
        assert!(!format!("{listen:?}").contains(TOKEN));
    }

    #[test]
    fn bounds_an_integer_and_names_the_variable() {
        let read = |raw: &str| {
            with(&[("DEMO_EVERY", raw)], |env| {
                env.integer("EVERY", 15, 5, 60)
            })
        };
        assert_eq!((read(""), read("20")), (Ok(15), Ok(20)));
        assert!(read("2").unwrap_err().to_string().contains("DEMO_EVERY"));
        assert!(read("vingt").is_err());
    }

    fn jobs(vars: &[(&str, &str)]) -> Option<JobsReport> {
        let lookup = |name: &str| {
            vars.iter()
                .find(|(k, _)| *k == name)
                .map(|(_, v)| (*v).to_owned())
        };
        Env::new("DEMO", &lookup).jobs_report()
    }

    #[test]
    fn reports_jobs_only_with_both_variables() {
        let url = ("JOBS_REPORT_URL", "http://hub/ops/jobs/demo/");
        assert_eq!(jobs(&[url]), None);
        let jobs = with(&[url, ("JOBS_REPORT_TOKEN", "s3cret")], |env| {
            env.jobs_report()
        })
        .unwrap();
        assert_eq!(jobs.url, "http://hub/ops/jobs/demo");
        assert!(!format!("{jobs:?}").contains("s3cret"));
    }
}
