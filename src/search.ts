// search.ts — the frontend half of keyless, on-device web search for a Tauri app.
// Calls the Rust `web_search` command (which browses the user's device + internet via
// DuckDuckGo, keyless), then formats the results so you can append them to an LLM call —
// the model reads them and answers grounded, on any provider. No search API key; cost = $0;
// rate limits are distributed across each user's own device/IP.

import { invoke } from "@tauri-apps/api/core";

export interface WebResult {
  title: string;
  url: string;
  snippet: string;
}

/** Run an on-device web search. Best-effort: any failure (offline, web target, parse) → []. */
export async function searchWeb(query: string): Promise<WebResult[]> {
  const q = query.trim();
  if (!q) return [];
  try {
    return await invoke<WebResult[]>("web_search", { query: q });
  } catch {
    return [];
  }
}

/** Format results as a labeled block to append to an LLM message/question. Empty when no
 *  results, so the caller can fall back to "answering from my own knowledge". */
export function formatWebResults(results: WebResult[]): string {
  if (!results.length) return "";
  const lines = results
    .map((r, i) => `${i + 1}. ${r.title} — ${r.snippet} (source: ${r.url})`)
    .join("\n");
  return (
    "\n\n[Live web search results retrieved just now on the user's device — use and CITE the" +
    " relevant ones (name the source URL) in your answer; if none are relevant, say so and" +
    " answer from your own knowledge, flagged as such]:\n" +
    lines
  );
}

/** Convenience: search + format in one call. Returns "" when nothing was retrieved. */
export async function webContextFor(query: string): Promise<string> {
  return formatWebResults(await searchWeb(query));
}

// A message worth searching for = an information question, not a command/log ("log my walk").
// Keeps the ~1s search off pure-CRUD turns. Errs toward searching when a question mark is present.
const QUESTION_RE =
  /\?|^\s*(who|what|whats|what's|when|where|why|how|which|whose|is|are|was|were|does|do|did|can|could|should|would|will|has|have|tell me|explain|define|describe|list|compare|find|look up|search|latest|current|recent|news|today|price|cost)\b/i;

/** Gate + search: run an on-device web search ONLY when the message reads like an info question,
 *  and return the formatted block to append to a chat `context`. "" otherwise (or on failure). */
export async function maybeWebContext(message: string): Promise<string> {
  const m = message.trim();
  if (m.length < 4 || !QUESTION_RE.test(m)) return "";
  return webContextFor(m);
}
