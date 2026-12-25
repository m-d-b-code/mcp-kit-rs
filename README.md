# mcp-kit-rs

[![CI](https://github.com/m-d-b-code/mcp-kit-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/m-d-b-code/mcp-kit-rs/actions/workflows/ci.yml)

The shared foundation of Rust MCP servers that sit **behind a gateway**: everything around the
tools, so that a server only holds its own. Built on [rmcp](https://crates.io/crates/rmcp) and
[axum](https://crates.io/crates/axum). Its Node counterpart is
[mcp-kit](https://github.com/m-d-b-code/mcp-kit), with the same HTTP contract.

| Module   | What it does                                                                          |
| -------- | ------------------------------------------------------------------------------------- |
| `http`   | `/mcp` behind a shared secret, `/health` in the open, a clean stop on SIGTERM         |
| `config` | Settings read once at startup from `<PREFIX>_…`; the token never reaches a log         |
| `args`   | Tool arguments checked against their schema; a refusal is text the model can act on   |
| `log`    | One `[level] scope: message` line per event, on stderr                                |
| `run`    | The shell of `main`: one thread, exit code 2 on a bad configuration                   |
| `fetch`  | Optional: reads the pages of sites that turn plain HTTP clients away, without a browser |

## Install

```toml
[dependencies]
mcp-kit = { git = "https://github.com/m-d-b-code/mcp-kit-rs", tag = "v0.1.0", version = "0.1" }
```

The texts meant for the model and the listening line in the log are in French, like the servers it was
written for.

It is not on crates.io. With cargo-deny, add the repository to `allow-git`.

## Use

```rust
fn main() -> ExitCode {
    let env = |name: &str| std::env::var(name).ok();
    mcp_kit::log::init("hello", env("DEMO_LOG_LEVEL").as_deref());
    mcp_kit::run::run(Config::from_env(env), async |config: Config| {
        serve(&config.listen, MAX_BODY_BYTES, None, Tools::default).await
    })
}
```

[`examples/hello.rs`](examples/hello.rs) is the whole server, tool and settings included:

```sh
DEMO_MCP_TOKEN=$(openssl rand -hex 32) cargo run --example hello
```

Every server reads these variables, under its own prefix:

| Variable              | Role                                                      |
| --------------------- | --------------------------------------------------------- |
| `<PREFIX>_MCP_TOKEN`  | Secret expected in `x-mcp-token`, 32 characters or more, required |
| `<PREFIX>_MCP_HOST`   | Address to listen on, `0.0.0.0` by default                |
| `<PREFIX>_MCP_PORT`   | Port, the server's own default otherwise                  |

The kit speaks plain HTTP and checks no `Host` header: it is meant for a private network, with a
gateway in front that handles TLS and users. Do not expose it as it is.

## `fetch`

```rust
let site = Fetcher::new(Options::new(&["www.example.com"]))?;
let page = site.get("https://www.example.com/agenda").await?;
```

One `Fetcher` per site. It

- presents the TLS and HTTP/2 handshakes of Chrome or Firefox (through
  [wreq](https://crates.io/crates/wreq)) and keeps the site's cookies;
- waits a second between two requests, and tries again after a passing failure;
- never leaves the hosts it was given, redirects included;
- tells apart a page that is gone, an anti-robot page, a refusal and a site that is down.

It runs no JavaScript: a site that decides with a script needs a real browser. To know whether a site
answers from a given machine:

```sh
cargo run --release --features fetch --example get -- https://www.example.com/
```

<details>
<summary>Building it in an Alpine image</summary>

The feature compiles BoringSSL: a few more packages, and several minutes the first time. bindgen loads
libclang at run time, which a static C runtime forbids; the binary then needs two libraries.

```dockerfile
FROM rust:1.100.1-alpine AS build
RUN apk add --no-cache clang-dev cmake g++ git linux-headers make musl-dev perl
ENV RUSTFLAGS="-C target-feature=-crt-static"
# …
FROM alpine:3.25
RUN apk add --no-cache libgcc libstdc++
```

</details>

## Versions

Semantic versioning, one tag per version. While at `0.x`, a minor version may break. See the
[changelog](CHANGELOG.md).

## Contributing

Issues and pull requests are welcome. Run `git config core.hooksPath .githooks` once, then
`scripts/check.sh` runs what the CI does: formatting, Clippy, tests and cargo-deny. Commit subjects
follow [Conventional Commits](https://www.conventionalcommits.org/).

## License

[MIT](LICENSE)
