//! The server's browser, for a shipped skill whose file names `websites`.
//! The server opens a socket for the run and says where in
//! `VIRTUES_BROWSER_SOCKET` (`virtues::chromium::run_socket`); without it,
//! the skill has no browser.

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;

/// What a request from the browser answered.
#[derive(Debug)]
pub struct Fetched {
    pub status: u16,
    /// The site answered with a redirect, which the browser does not follow.
    pub redirected: bool,
    pub body: String,
    /// Where the tab was when it asked: a site that ended the session often
    /// sends its tab to a login page.
    pub page_url: String,
}

/// The run's browser, when the server gave it one.
pub fn socket() -> Option<String> {
    std::env::var("VIRTUES_BROWSER_SOCKET").ok().filter(|s| !s.is_empty())
}

async fn ask(request: Value) -> Result<Value> {
    let path = socket().ok_or_else(|| anyhow!("this run has no browser"))?;
    let mut stream = UnixStream::connect(&path).await.context("could not reach the server's browser")?;
    let mut line = request.to_string().into_bytes();
    line.push(b'\n');
    stream.write_all(&line).await?;
    let mut answer = String::new();
    BufReader::new(stream).read_line(&mut answer).await?;
    let answer: Value = serde_json::from_str(&answer).context("the browser's answer was not JSON")?;
    match answer.get("error").and_then(Value::as_str) {
        Some(e) => Err(anyhow!("{e}")),
        None => Ok(answer["ok"].clone()),
    }
}

/// Put the run's stored sign-in into the browser for `page`'s website: each
/// cookie the browser lacks, or every one with `replace`. Returns how many
/// were set.
pub async fn seed(page: &str, replace: bool) -> Result<u64> {
    let out = ask(json!({ "op": "seed", "page": page, "replace": replace })).await?;
    Ok(out["set"].as_u64().unwrap_or(0))
}

/// GET `url` from a tab on `page`'s website, with that tab's cookies. A
/// header value may be `{cookie:NAME}`, filled from the cookies the browser
/// sends to `url` itself, or `{sessionStorage:KEY}`, filled from the page,
/// with `|fallback` for when there is none.
pub async fn fetch(page: &str, url: &str, headers: &[(&str, &str)]) -> Result<Fetched> {
    let headers: serde_json::Map<String, Value> =
        headers.iter().map(|(k, v)| (k.to_string(), Value::String(v.to_string()))).collect();
    let out = ask(json!({ "op": "fetch", "page": page, "url": url, "headers": headers })).await?;
    if out["truncated"] == true {
        return Err(anyhow!("the answer from {url} was too large to read"));
    }
    Ok(Fetched {
        status: out["status"].as_u64().unwrap_or(0) as u16,
        redirected: out["redirected"] == true,
        body: out["body"].as_str().unwrap_or_default().to_string(),
        page_url: out["page_url"].as_str().unwrap_or_default().to_string(),
    })
}

/// A response the page itself loaded while [`read`] read it.
#[derive(Debug)]
pub struct Loaded {
    pub url: String,
    pub status: u16,
    pub body: String,
}

/// What [`read`] saw.
#[derive(Debug)]
pub struct Read {
    /// Where the tab ended up: a site that ended the session sends it to a
    /// login page.
    pub page_url: String,
    pub responses: Vec<Loaded>,
}

/// Read `page` in the side tab for its website as a person does, or with
/// `more` read further down the page the tab is on, and keep the responses
/// the page itself loaded meanwhile whose address holds `capture`. The
/// site sees its own page asking, with its own headers; the skill sends no
/// request of its own.
pub async fn read(page: &str, capture: &str, more: bool) -> Result<Read> {
    let out = ask(json!({ "op": "read", "page": page, "capture": capture, "more": more })).await?;
    let mut responses = Vec::new();
    for r in out["responses"].as_array().into_iter().flatten() {
        let url = r["url"].as_str().unwrap_or_default().to_string();
        if r["truncated"] == true {
            return Err(anyhow!("the answer from {url} was too large to read"));
        }
        responses.push(Loaded {
            url,
            status: r["status"].as_u64().unwrap_or(0) as u16,
            body: r["body"].as_str().unwrap_or_default().to_string(),
        });
    }
    Ok(Read { page_url: out["page_url"].as_str().unwrap_or_default().to_string(), responses })
}
