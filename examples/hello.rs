//! A whole server: one tool, its settings, its `main`.
//!
//! `DEMO_MCP_TOKEN=<32 characters or more> cargo run --example hello`
#![expect(clippy::unused_async_trait_impl, reason = "written by `tool_handler`")]

use std::process::ExitCode;

use garde::Validate;
use mcp_kit::args::{Args, Refused, absent_is_not_null, trimmed};
use mcp_kit::config::{ConfigError, Env, Listen};
use mcp_kit::http::{MAX_BODY_BYTES, serve};
use rmcp::handler::server::wrapper::Parameters;
use rmcp::{ServerHandler, tool, tool_handler, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

/// The bounds are checked before the tool runs, and written in the schema the model sees.
#[derive(Debug, Deserialize, JsonSchema, Validate)]
#[serde(deny_unknown_fields)]
#[schemars(transform = absent_is_not_null)]
struct HelloArgs {
    /// Who to greet.
    #[serde(deserialize_with = "trimmed")]
    #[garde(length(min = 1, max = 80))]
    name: String,
}

#[derive(Debug, Clone, Default)]
struct Tools;

#[tool_router]
impl Tools {
    #[tool(description = "Says hello.", annotations(read_only_hint = true))]
    fn hello(Parameters(args): Parameters<Args<HelloArgs>>) -> Result<String, String> {
        let args = args
            .parsed::<Refused>()
            .map_err(|refused| refused.to_string())?;
        Ok(format!("Hello {}!", args.name))
    }
}

#[tool_handler]
impl ServerHandler for Tools {}

#[derive(Debug)]
struct Config {
    listen: Listen,
}

impl Config {
    fn from_env(env: impl Fn(&str) -> Option<String>) -> Result<Self, ConfigError> {
        let env = Env::new("DEMO", &env);
        Ok(Self {
            listen: env.listen(8790)?,
        })
    }
}

fn main() -> ExitCode {
    let env = |name: &str| std::env::var(name).ok();
    mcp_kit::log::init("hello", env("DEMO_LOG_LEVEL").as_deref());
    mcp_kit::run::run(Config::from_env(env), async |config: Config| {
        serve(&config.listen, MAX_BODY_BYTES, None, Tools::default).await
    })
}
