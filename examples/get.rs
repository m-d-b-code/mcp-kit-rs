//! `cargo run --features fetch --example get -- [--firefox] <url>…`: does this site answer the
//! fetcher from here? To run on the server, whose address is not judged like a home one.
#![expect(clippy::print_stdout, reason = "a command-line tool")]

use std::time::Instant;

use mcp_kit::fetch::{Browser, Fetcher, Options};

#[tokio::main(flavor = "current_thread")]
async fn main() {
    let (flags, urls): (Vec<String>, Vec<String>) =
        std::env::args().skip(1).partition(|a| a.starts_with("--"));
    for url in urls {
        let host = url.split('/').nth(2).unwrap_or_default().to_owned();
        let mut options = Options::new(&[&host]);
        options.attempts = 1;
        if flags.iter().any(|f| f == "--firefox") {
            options.browser = Browser::Firefox;
        }
        let start = Instant::now();
        let outcome = match Fetcher::new(options) {
            Ok(fetcher) => fetcher.get(&url).await,
            Err(err) => Err(err),
        };
        let took = start.elapsed().as_millis();
        match outcome {
            Ok(page) => println!(
                "ok      {took} ms, {} octets : {}",
                page.body.len(),
                page.url
            ),
            Err(err) => println!("échec   {took} ms : {err}"),
        }
    }
}
