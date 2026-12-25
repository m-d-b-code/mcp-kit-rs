//! Lines on stderr as `[level] scope: message`, like the Node projects: stdout would be the protocol
//! channel if a stdio transport is ever added, and Docker adds the timestamp.

use std::fmt;

use tracing::{Event, Level, Subscriber};
use tracing_subscriber::filter::{LevelFilter, Targets};
use tracing_subscriber::fmt::{FmtContext, FormatEvent, FormatFields, format::Writer};
use tracing_subscriber::prelude::*;
use tracing_subscriber::registry::LookupSpan;

struct Line {
    /// `colis_mcp::`: what a scope loses.
    own: String,
}

impl<S, N> FormatEvent<S, N> for Line
where
    S: Subscriber + for<'a> LookupSpan<'a>,
    N: for<'a> FormatFields<'a> + 'static,
{
    fn format_event(
        &self,
        ctx: &FmtContext<'_, S, N>,
        mut writer: Writer<'_>,
        event: &Event<'_>,
    ) -> fmt::Result {
        let meta = event.metadata();
        let level = match *meta.level() {
            Level::ERROR => "error",
            Level::WARN => "warn",
            Level::INFO => "info",
            Level::DEBUG | Level::TRACE => "debug",
        };
        // The server's own modules and the kit's log under their short name; a dependency keeps its full path.
        let scope = meta
            .target()
            .strip_prefix(self.own.as_str())
            .or_else(|| meta.target().strip_prefix("mcp_kit::"))
            .unwrap_or(meta.target());
        write!(writer, "[{level}] {scope}: ")?;
        ctx.field_format().format_fields(writer.by_ref(), event)?;
        writeln!(writer)
    }
}

/// `debug`, `info`, `warn` or `error`; anything else means `info`.
#[must_use]
pub fn level(raw: Option<&str>) -> Level {
    match raw.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("debug") => Level::DEBUG,
        Some("warn") => Level::WARN,
        Some("error") => Level::ERROR,
        _ => Level::INFO,
    }
}

/// What reaches stderr: the crate at `level`; rmcp, which logs every stateless request at info,
/// only at warn unless debugging.
fn filter(level: Level) -> Targets {
    let level = LevelFilter::from_level(level);
    let sdk = if level == LevelFilter::DEBUG {
        level
    } else {
        level.min(LevelFilter::WARN)
    };
    Targets::new().with_default(level).with_target("rmcp", sdk)
}

/// `own` is the server's crate name, as `env!("CARGO_CRATE_NAME")` gives it in its library.
pub fn init(own: &str, raw_level: Option<&str>) {
    let layer = tracing_subscriber::fmt::layer()
        .with_writer(std::io::stderr)
        .with_ansi(false)
        .event_format(Line {
            own: format!("{own}::"),
        })
        .with_filter(filter(level(raw_level)));
    tracing_subscriber::registry().with(layer).init();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_unknown_level_means_info() {
        assert_eq!(level(Some("WARN")), Level::WARN);
        assert_eq!(level(Some("verbose")), Level::INFO);
        assert_eq!(level(None), Level::INFO);
    }

    #[test]
    fn keeps_the_sdk_quiet_unless_debugging() {
        let quiet = filter(Level::INFO);
        assert!(quiet.would_enable("starter_mcp::http", &Level::INFO));
        assert!(!quiet.would_enable("rmcp::service", &Level::INFO));
        assert!(quiet.would_enable("rmcp::service", &Level::WARN));
        assert!(filter(Level::DEBUG).would_enable("rmcp::service", &Level::DEBUG));
        assert!(!filter(Level::ERROR).would_enable("rmcp::service", &Level::WARN));
    }
}
