# mcp-kit-rs

The shared foundation of Rust MCP servers that sit **behind a gateway**. Rust counterpart of
[mcp-kit](https://github.com/m-d-b-code/mcp-kit) (Node).

| Module   | What                                                                                        |
| -------- | ------------------------------------------------------------------------------------------- |
| `http`   | `/mcp` behind a shared secret (`x-mcp-token`), `/health`, clean stop on SIGTERM              |
| `config` | Settings read at startup from `<PREFIX>_…`; the token never reaches a log                    |
| `log`    | `[level] scope: message` lines on stderr                                                    |
| `args`   | Tool arguments checked whole; a refusal is text the model reads                             |
| `run`    | The shell of `main`: one thread, exit code 2 on a bad configuration                         |
| `fetch`  | Optional feature: pages of sites that turn plain HTTP clients away, without a browser       |

```toml
mcp-kit = { git = "https://github.com/m-d-b-code/mcp-kit-rs", tag = "v0.1.0", version = "0.1" }
```

```rust
fn main() -> std::process::ExitCode {
    let env = |name: &str| std::env::var(name).ok();
    mcp_kit::log::init("demo_mcp", env("DEMO_LOG_LEVEL").as_deref());
    mcp_kit::run::run(Config::from_env(env), async |config: Config| {
        mcp_kit::http::serve(&config.listen, mcp_kit::http::MAX_BODY_BYTES, None, Tools::default).await
    })
}
```

## `fetch`

```rust
let site = Fetcher::new(Options::new(&["www.example.com"]))?;
let page = site.get("https://www.example.com/agenda").await?;
```

One `Fetcher` per site: it presents a browser's TLS and HTTP/2 handshake, keeps the cookies, spaces
the requests out (one per second), tries again after a passing failure, and never leaves the hosts it
was given. It tells apart a page that is gone, an anti-robot page and a site that is down. It runs no
JavaScript: a site that decides with a script needs a real browser.

To know whether a site answers from a given machine:

```sh
cargo run --release --features fetch --example get -- https://www.example.com/
```

In an Alpine image, building this feature takes a few more packages, and turning off the static C
runtime: bindgen loads libclang at run time. The binary then needs two libraries.

```dockerfile
FROM rust:1.100.1-alpine AS build
RUN apk add --no-cache clang-dev cmake g++ git linux-headers make musl-dev perl
ENV RUSTFLAGS="-C target-feature=-crt-static"
# …
FROM alpine:3.25
RUN apk add --no-cache libgcc libstdc++
```

## License

[MIT](LICENSE)
