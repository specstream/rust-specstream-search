//! SpecStream, the live web data engine, from Rust.
//!
//! One key answers SpecStream's own Search and Extract APIs and the drop-in routes that speak Google Custom
//! Search, Bing Web Search v7, Tavily and Exa in their own request and reply shapes.
//!
//! ```no_run
//! let c = specstream::Client::from_env();
//! let found = c.web_search("EU AI Act guidance", 10)?;
//! for s in &found.sources {
//!     println!("{} {}", s.title, s.url);
//! }
//! # Ok::<(), specstream::Error>(())
//! ```

use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use std::time::Duration;

/// SpecStream's API address. Every route below hangs off it.
pub const BASE_URL: &str = "https://api.specstream.ai";
const USER_AGENT: &str = "rust-specstream-search/0.1";

#[derive(Debug)]
pub enum Error {
    /// No SPECSTREAM_API_KEY: create one under Agents & API at https://specstream.ai/workspace
    NoKey,
    /// A reply outside 2xx, with the body in that route's own error shape.
    Api { status: u16, body: String },
    /// The request did not reach the API, or its reply was not the JSON expected.
    Transport(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::NoKey => write!(f, "set SPECSTREAM_API_KEY: create a key under Agents & API at https://specstream.ai/workspace"),
            Error::Api { status, body } => write!(f, "HTTP {status}: {}", body.chars().take(300).collect::<String>()),
            Error::Transport(e) => write!(f, "{e}"),
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// A field the API may send as null or leave out reads as its default ("" for text).
fn null_default<'de, D, T>(d: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// One result of the native Search API.
#[derive(Debug, Deserialize)]
pub struct Source {
    #[serde(default, deserialize_with = "null_default")]
    pub title: String,
    #[serde(default, deserialize_with = "null_default")]
    pub url: String,
    #[serde(default, deserialize_with = "null_default")]
    pub snippet: String,
    pub published: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SearchResult {
    #[serde(default, deserialize_with = "null_default")]
    pub sources: Vec<Source>,
}

/// One page read by the Extract API, its text as Markdown.
#[derive(Debug, Deserialize)]
pub struct Page {
    #[serde(default, deserialize_with = "null_default")]
    pub url: String,
    #[serde(default, deserialize_with = "null_default")]
    pub status: String,
    #[serde(default, deserialize_with = "null_default")]
    pub title: String,
    #[serde(default, deserialize_with = "null_default")]
    pub text: String,
}

/// One drop-in API SpecStream answers.
#[derive(Debug, Deserialize)]
pub struct Dialect {
    pub id: String,
    pub name: String,
    #[serde(default, deserialize_with = "null_default")]
    pub kind: String,
    /// The address it replaces; none for self-hosted ones such as SearXNG and Open WebUI.
    pub replaces: Option<String>,
}

/// One ready data list: its page on specstream.ai, title and row count.
#[derive(Debug, Deserialize)]
pub struct List {
    pub page: String,
    #[serde(default, deserialize_with = "null_default")]
    pub title: String,
    #[serde(default, deserialize_with = "null_default")]
    pub rows: u64,
}

pub struct Client {
    pub api_key: Option<String>,
    pub base_url: String,
    agent: ureq::Agent,
}

impl Client {
    pub fn new(api_key: Option<String>) -> Self {
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(90))
            .user_agent(USER_AGENT)
            .build();
        Client { api_key: api_key.filter(|k| !k.is_empty()), base_url: BASE_URL.to_string(), agent }
    }

    /// Reads SPECSTREAM_API_KEY.
    pub fn from_env() -> Self {
        Self::new(std::env::var("SPECSTREAM_API_KEY").ok())
    }

    fn key(&self) -> Result<&str> {
        self.api_key.as_deref().ok_or(Error::NoKey)
    }

    fn send(&self, request: ureq::Request, body: Option<Value>) -> Result<Value> {
        let request = request.set("Accept", "application/json");
        let reply = match body {
            Some(b) => request.send_json(b),
            None => request.call(),
        };
        match reply {
            Ok(r) => r.into_json::<Value>().map_err(|e| Error::Transport(e.to_string())),
            Err(ureq::Error::Status(status, r)) => Err(Error::Api { status, body: r.into_string().unwrap_or_default() }),
            Err(e) => Err(Error::Transport(e.to_string())),
        }
    }

    fn get(&self, path: &str) -> ureq::Request {
        self.agent.get(&format!("{}{}", self.base_url, path))
    }

    fn post(&self, path: &str) -> ureq::Request {
        self.agent.post(&format!("{}{}", self.base_url, path))
    }

    /// GET /v1/web-search on the fast tier: $1 per 1,000 searches.
    pub fn web_search(&self, q: &str, num: u32) -> Result<SearchResult> {
        let key = self.key()?;
        let req = self
            .get("/v1/web-search")
            .set("Authorization", &format!("Bearer {key}"))
            .query("q", q)
            .query("num", &num.to_string())
            .query("speed", "fast");
        let reply = self.send(req, None)?;
        serde_json::from_value(reply["data"].clone()).map_err(|e| Error::Transport(e.to_string()))
    }

    /// POST /v1/extract: the main text of 1 to 20 pages as Markdown, $0.80 per 1,000 pages.
    pub fn extract(&self, urls: &[&str]) -> Result<Vec<Page>> {
        let key = self.key()?;
        let urls: Vec<&str> = urls.iter().take(20).copied().collect();
        let req = self.post("/v1/extract").set("Authorization", &format!("Bearer {key}"));
        let reply = self.send(req, Some(json!({"urls": urls, "format": "markdown"})))?;
        serde_json::from_value(reply["data"]["results"].clone()).map_err(|e| Error::Transport(e.to_string()))
    }

    /// GET /customsearch/v1, the Google Custom Search JSON API request and reply (`items[]`).
    pub fn google_cse(&self, q: &str, num: u32) -> Result<Value> {
        let key = self.key()?;
        let req = self.get("/customsearch/v1").query("key", key).query("q", q).query("num", &num.to_string());
        self.send(req, None)
    }

    /// GET /v7.0/search, the Bing Web Search API v7 request and reply (`webPages.value[]`).
    pub fn bing(&self, q: &str, count: u32) -> Result<Value> {
        let key = self.key()?;
        let req = self
            .get("/v7.0/search")
            .set("Ocp-Apim-Subscription-Key", key)
            .query("q", q)
            .query("count", &count.to_string());
        self.send(req, None)
    }

    /// POST /tavily/search, the Tavily request and reply (`results[]`).
    pub fn tavily(&self, q: &str, max_results: u32) -> Result<Value> {
        let key = self.key()?;
        let req = self.post("/tavily/search").set("Authorization", &format!("Bearer {key}"));
        self.send(req, Some(json!({"query": q, "max_results": max_results})))
    }

    /// POST /exa/search, the Exa request and reply (`results[]`).
    pub fn exa(&self, q: &str, num_results: u32) -> Result<Value> {
        let key = self.key()?;
        let req = self.post("/exa/search").set("x-api-key", key);
        self.send(req, Some(json!({"query": q, "numResults": num_results})))
    }

    /// Every drop-in route, live. No key, nothing charged.
    pub fn dialects(&self) -> Result<Vec<Dialect>> {
        let reply = self.send(self.get("/v1/search-dialects"), None)?;
        serde_json::from_value(reply["data"]["dialects"].clone()).map_err(|e| Error::Transport(e.to_string()))
    }

    /// Ready data lists whose title matches q, largest first. No key, nothing charged.
    pub fn find_lists(&self, q: &str, limit: u32) -> Result<Vec<List>> {
        let req = self.get("/v1/data/lists/search").query("q", q).query("limit", &limit.to_string());
        let reply = self.send(req, None)?;
        serde_json::from_value(reply["lists"].clone()).map_err(|e| Error::Transport(e.to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_and_missing_fields_read_as_empty() {
        let page: Page = serde_json::from_value(json!({"url": "https://a.example", "status": null, "title": null})).unwrap();
        assert_eq!((page.status.as_str(), page.title.as_str(), page.text.as_str()), ("", "", ""));
        let found: SearchResult = serde_json::from_value(json!({"sources": [{"title": null, "url": "https://b.example", "published": null}]})).unwrap();
        assert_eq!(found.sources[0].title, "");
        assert!(found.sources[0].published.is_none());
    }
}
