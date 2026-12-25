//! The shell of a server's `main`.

use std::future::Future;
use std::process::ExitCode;

use crate::config::ConfigError;

/// Runs `server` to its end on one thread: a request takes a millisecond of `SQLite` or waits on a
/// site, so a second worker would only add memory. A misconfigured container says why in one line
/// of `docker logs`, with code 2, not a backtrace.
pub fn run<C, F, E>(config: Result<C, ConfigError>, server: impl FnOnce(C) -> F) -> ExitCode
where
    F: Future<Output = Result<(), E>>,
    E: std::fmt::Display,
{
    let config = match config {
        Ok(config) => config,
        Err(err) => {
            tracing::error!(target: "http", "invalid configuration, server not started: {err}");
            return ExitCode::from(2);
        }
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            tracing::error!(target: "http", "tokio runtime: {err}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(async { server(config).await }) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            tracing::error!(target: "http", "server stopped: {err}");
            ExitCode::FAILURE
        }
    }
}
