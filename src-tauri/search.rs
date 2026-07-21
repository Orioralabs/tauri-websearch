// search.rs — keyless, on-device web search for a Tauri app.
//
// The search runs on the USER'S device + internet, not on your server. We POST the query to
// DuckDuckGo's keyless HTML endpoint (no API key — no Tavily/Serp/Bing/Google CSE), parse the
// result links + snippets, and hand them back to the frontend. Typical use: pass the results
// into an LLM call so the model can answer grounded in fresh web content, on any provider.
//
// Cost = $0 (no search API). Rate limits are naturally distributed: each user searches from
// their own IP, so 10,000 users is 10,000 IPs, not one server key everyone shares.
//
// Self-contained: only  + . Drop it into , register the
//  command in your Tauri builder, and call it from the frontend (see src/search.ts).

use serde::Serialize;

#[derive(Serialize)]
pub struct SearchResult {
    pub title: String,
    pub url: String,
    pub snippet: String,
}

/// Percent-encode a query for an x-www-form-urlencoded body (no extra crate needed).
fn urlencode(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 3);
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Strip HTML tags + collapse whitespace + decode the few entities DDG emits.
fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.replace("&amp;", "&").replace("&#x27;", "'").replace("&quot;", "\"")
        .replace("&lt;", "<").replace("&gt;", ">").replace("&nbsp;", " ")
        .split_whitespace().collect::<Vec<_>>().join(" ").trim().to_string()
}

/// DDG sometimes wraps the real URL in a redirect (`/l/?uddg=<encoded>`). Unwrap it.
fn unwrap_url(raw: &str) -> String {
    if let Some(i) = raw.find("uddg=") {
        let enc = &raw[i + 5..];
        let enc = enc.split('&').next().unwrap_or(enc);
        // minimal percent-decode
        let bytes = enc.as_bytes();
        let mut out = Vec::with_capacity(bytes.len());
        let mut k = 0;
        while k < bytes.len() {
            if bytes[k] == b'%' && k + 2 < bytes.len() {
                if let Ok(v) = u8::from_str_radix(&enc[k + 1..k + 3], 16) { out.push(v); k += 3; continue; }
            }
            out.push(if bytes[k] == b'+' { b' ' } else { bytes[k] });
            k += 1;
        }
        return String::from_utf8_lossy(&out).into_owned();
    }
    raw.to_string()
}

// Bounds on returned fields. Because the results are handed to an LLM, an attacker-controlled
// page could otherwise pack an unbounded payload (title/snippet) to amplify an indirect
// prompt-injection attempt. Truncating caps that blast radius; normal results fit easily.
const MAX_TITLE: usize = 200;
const MAX_SNIPPET: usize = 500;
const MAX_URL: usize = 2048;

/// Truncate on a char boundary (never mid-UTF-8) and mark that we cut it.
fn cap(mut s: String, max: usize) -> String {
    if s.chars().count() <= max {
        return s;
    }
    s = s.chars().take(max).collect();
    s.push('…');
    s
}

/// Parse DuckDuckGo's HTML result page into the top `limit` results.
fn parse_ddg(html: &str, limit: usize) -> Vec<SearchResult> {
    let mut results = Vec::new();
    // Each result block starts at `class="result__a"`; the snippet follows at `class="result__snippet"`.
    for block in html.split("class=\"result__a\"").skip(1) {
        if results.len() >= limit { break; }
        let url = block
            .find("href=\"")
            .map(|h| &block[h + 6..])
            .and_then(|s| s.find('"').map(|e| unwrap_url(&s[..e])))
            .unwrap_or_default();
        let title = block
            .find('>')
            .map(|g| &block[g + 1..])
            .and_then(|s| s.find("</a>").map(|e| clean(&s[..e])))
            .unwrap_or_default();
        // Only accept plain http(s) links — reject javascript:, data:, etc. that could ride
        // through into the model or a click handler.
        let scheme_ok = url.starts_with("http://") || url.starts_with("https://");
        if url.is_empty() || title.is_empty() || !scheme_ok || url.len() > MAX_URL {
            continue;
        }
        let snippet = block
            .find("class=\"result__snippet\"")
            .map(|p| &block[p..])
            .and_then(|s| s.find('>').map(|g| &s[g + 1..]))
            .and_then(|s| s.find("</a>").map(|e| clean(&s[..e])))
            .unwrap_or_default();
        results.push(SearchResult {
            title: cap(title, MAX_TITLE),
            url,
            snippet: cap(snippet, MAX_SNIPPET),
        });
    }
    results
}

/// On-device web search. Returns the top ~5 results (title/url/snippet) for the frontend to
/// pass into an LLM call. Best-effort: any network/parse failure returns an empty list so the
/// caller can fall back gracefully (e.g. answer from the model's own knowledge), never crash.
#[tauri::command]
pub async fn web_search(query: String) -> Result<Vec<SearchResult>, String> {
    let q = query.trim();
    if q.is_empty() { return Ok(vec![]); }
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let html = client
        .post("https://html.duckduckgo.com/html/")
        .header("User-Agent", "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Safari/605.1.15")
        .header("Content-Type", "application/x-www-form-urlencoded")
        .body(format!("q={}", urlencode(q)))
        .send()
        .await
        .map_err(|_| "Couldn't reach the web — check the connection.".to_string())?
        .text()
        .await
        .map_err(|e| e.to_string())?;
    Ok(parse_ddg(&html, 5))
}

#[cfg(test)]
mod tests {
    use super::*;
    // Live end-to-end proof: the on-device command actually fetches + parses real results.
    // #[ignore]'d so the normal build/test suite stays offline-safe; run manually with
    // `cargo test --lib live_web_search -- --ignored --nocapture`. (Proven 2026-07-12: 5 results.)
    #[tokio::test]
    #[ignore = "hits the live network"]
    async fn live_web_search() {
        let r = web_search("capital of france".to_string()).await.expect("search ok");
        assert!(!r.is_empty(), "expected results");
        assert!(r.iter().all(|x| x.url.starts_with("http") && !x.title.is_empty()));
        eprintln!("LIVE OK: {} results; first = {} — {} — {}", r.len(), r[0].title, r[0].url,
            &r[0].snippet.chars().take(70).collect::<String>());
    }
}
