//! cargo run -- check                     no key, nothing charged
//! cargo run -- search "EU AI Act guidance"
//! cargo run -- extract https://example.com/page
//! cargo run -- cse|bing|tavily|exa "best crm for startups"

use serde_json::Value;
use specstream::{Client, Result};
use std::collections::BTreeSet;

fn titles(reply: &Value, list: &str, title: &str, url: &str) {
    let items = list.split('.').fold(reply, |v, k| &v[k]);
    for (i, it) in items.as_array().into_iter().flatten().enumerate() {
        println!("{}. {}\n   {}", i + 1, it[title].as_str().unwrap_or(""), it[url].as_str().unwrap_or(""));
    }
}

fn run(c: &Client, cmd: &str, rest: &[String]) -> Result<()> {
    let q = rest.join(" ");
    match cmd {
        "check" => {
            let dialects = c.dialects()?;
            let names: BTreeSet<&str> = dialects.iter().map(|d| d.name.as_str()).collect();
            println!("API reachable: {} drop-in APIs on {} routes at {}", names.len(), dialects.len(), c.base_url);
            for d in dialects.iter().filter(|d| ["google", "bing", "tavily", "exa"].contains(&d.id.as_str())) {
                println!("  {:<32} replaces {}", d.name, d.replaces.as_deref().unwrap_or(""));
            }
            for l in c.find_lists("hospitals", 3)? {
                println!("  ready list: {:>9} rows  {}", l.rows, l.page);
            }
            if c.api_key.is_none() {
                println!("SPECSTREAM_API_KEY is not set: search, extract and the drop-in routes need it (Agents & API at https://specstream.ai/workspace)");
            }
        }
        "search" => {
            for (i, s) in c.web_search(&q, 10)?.sources.iter().enumerate() {
                println!("{}. {}\n   {}", i + 1, s.title, s.url);
            }
        }
        "extract" => {
            let urls: Vec<&str> = rest.iter().map(String::as_str).collect();
            for p in c.extract(&urls)? {
                println!("# {} ({}, {})\n{}\n", p.title, p.url, p.status, p.text.chars().take(600).collect::<String>());
            }
        }
        "cse" => titles(&c.google_cse(&q, 10)?, "items", "title", "link"),
        "bing" => titles(&c.bing(&q, 10)?, "webPages.value", "name", "url"),
        "tavily" => titles(&c.tavily(&q, 5)?, "results", "title", "url"),
        "exa" => titles(&c.exa(&q, 10)?, "results", "title", "url"),
        other => {
            eprintln!("unknown command {other:?}: check | search <q> | extract <url>... | cse | bing | tavily | exa <q>");
            std::process::exit(2);
        }
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (cmd, rest) = args.split_first().map(|(c, r)| (c.as_str(), r)).unwrap_or(("check", &[]));
    if let Err(e) = run(&Client::from_env(), cmd, rest) {
        eprintln!("{e}");
        std::process::exit(1);
    }
}
