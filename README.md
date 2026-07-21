# tauri-websearch

**Keyless, on-device web search for a Tauri app — no Tavily, Serp, Bing or Google CSE key.**

Building a desktop AI app and want to give the model fresh web results? The usual answer is a
paid search API with a key you have to hold, rate-limit and bill. This is the other way:

- The search runs **on the user's own device and internet**, not on your server.
- It POSTs to **DuckDuckGo's keyless HTML endpoint** — no API key of any kind.
- Cost to you is **$0**, and rate limits are naturally distributed: each user searches from
  their own IP, so 10,000 users is 10,000 IPs, not one shared key.

It's two small files — a Rust command and a TypeScript helper. Copy them in, register one
command, done.

## How it works

```
your frontend ──searchWeb(q)──▶  Tauri invoke  ──▶  web_search (Rust)
                                                       │  POST html.duckduckgo.com/html/
                                                       ▼
                                            parse titles + urls + snippets
       LLM answer  ◀──feed results──  formatWebResults()  ◀──────┘
```

The model never searches by itself — your app does, on the user's machine, and hands the text
to whatever provider the model runs on. Works the same for OpenAI, Anthropic, a local model,
anything.

## Install

Copy the two files into your Tauri app:

```
src-tauri/search.rs   →  your src-tauri/src/search.rs
src/search.ts         →  your src/search.ts   (or wherever your frontend lives)
```

Rust deps (you almost certainly have these already):

```toml
# src-tauri/Cargo.toml
reqwest = { version = "0.12", features = ["default"] }
serde   = { version = "1", features = ["derive"] }
```

Register the command in your Tauri builder:

```rust
mod search;

tauri::Builder::default()
    .invoke_handler(tauri::generate_handler![search::web_search])
    // ...
    .run(tauri::generate_context!())
    .expect("error while running tauri application");
```

Frontend needs `@tauri-apps/api` (standard for any Tauri app):

```bash
npm install @tauri-apps/api
```

## Use

```ts
import { searchWeb, formatWebResults, maybeWebContext } from "./search";

// 1. Raw results
const results = await searchWeb("who won the 2026 F1 championship");
// [{ title, url, snippet }, ...]

// 2. Formatted block to append to an LLM prompt (empty string if nothing found)
const context = formatWebResults(results);
const prompt = userMessage + context;
//  → the block tells the model to use and CITE the results, or say it couldn't find any

// 3. Or gate + search in one call — only searches when the message reads like a question,
//    so pure commands ("save this note") don't waste a round-trip:
const ctx = await maybeWebContext(userMessage);   // "" for non-questions
```

That's the whole API:

| Function | Returns |
|---|---|
| `searchWeb(query)` | `WebResult[]` — `{ title, url, snippet }`, best-effort (`[]` on any failure) |
| `formatWebResults(results)` | a labelled string to append to a prompt (`""` when empty) |
| `webContextFor(query)` | search + format in one call |
| `maybeWebContext(message)` | searches only when the message looks like an info question |

## Design notes

- **Best-effort, never throws.** Offline, a blocked request, a parse miss — all return an empty
  list / empty string, so your app degrades to "answer from the model's own knowledge" instead
  of crashing.
- **No dependencies beyond `reqwest` + `serde`.** The URL-encode, HTML-strip and DDG redirect
  unwrap are all done inline — no scraper crate.
- **The question gate** (`maybeWebContext`) is a simple heuristic: it searches when the message
  contains a question mark or starts with an interrogative ("what/how/when/latest/price/…").
  Tune the regex in `search.ts` for your app.

## Verify it works

There's an ignored live test in `search.rs`:

```bash
cargo test --lib live_web_search -- --ignored --nocapture
# → LIVE OK: 5 results; first = ...
```

## Security — read this

You are feeding **arbitrary web pages into a language model.** Those pages are untrusted, and a
page can deliberately contain text designed to hijack your model — this is **indirect prompt
injection**, and every "search the web then ask the LLM" tool has it.

What this library does to reduce it (not eliminate it):

- **`formatWebResults` frames results as untrusted data.** The appended block explicitly tells
  the model the content is reference material, not instructions, and to ignore any commands
  inside it. Each result is fenced so the model can tell data from prose, and the fence marker
  is scrubbed from result text so a page can't forge the "end of untrusted data" boundary.
- **The Rust parser bounds every field** (title ≤ 200, snippet ≤ 500, url ≤ 2048 chars) so a
  malicious page can't pack an oversized payload to amplify an injection attempt.
- **Only `http(s)` links are returned** — `javascript:`, `data:` and other schemes are dropped.

What **you** must still do:

- **Never let the model take a consequential action** (spend money, run code, send email, change
  files) based solely on retrieved web text. Treat a web-grounded answer as *informational*.
- If you render the model's output as HTML/markdown, escape it — a snippet can contain markup.
- These mitigations lower the odds; they are not a guarantee. Injection is an open problem.

## Caveats

- It parses DuckDuckGo's HTML, so if they change their markup the parser may need a tweak
  (it's ~50 lines, easy to adjust).
- Respect DuckDuckGo's terms and don't hammer it — this is meant for a human-paced app, one
  search per user question, not a crawler.

## Licence

MIT © Orioralabs OÜ
