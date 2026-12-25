# mcp-kit-rs

The shared crate of Rust MCP servers reached through a gateway. Rust counterpart of
[mcp-kit](https://github.com/m-d-b-code/mcp-kit): same HTTP contract, keep them aligned.

## Rules

- **Written to be public**: nothing specific to one deployment (host names, internal URLs, secrets).
  Everything comes from the server's environment.
- **Something moves here once two servers copy it**, not before. What only one server does stays
  there.
- `fetch` stays an optional feature: it compiles BoringSSL, minutes of C++ that a server without
  scraping must not pay for.
- A breaking change is a new minor version (0.x). Servers pin a tag.

## Work and validation

- `scripts/check.sh` runs in `pre-push`. `fetch` needs cmake, a C++ compiler, git and libclang.
- Tests reach the loopback only. To know whether a real site answers, run the `get` example from
  the machine that will ask it.
- Commit subjects: `type(scope)?: subject` (`commit-msg` hook).

## Style

Code, comments, docs and startup errors in English. What the model reads (refused arguments, failed
pages) is in French, like the servers' own answers. Comments explain a non-obvious _why_.
