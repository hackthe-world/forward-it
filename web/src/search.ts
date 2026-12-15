import { maxQuery, origin, pages } from "./documents";

export type Assets = { fetch(request: Request): Promise<Response> };
type Section = { heading: string; text: string; url: string };

export async function search(assets: Assets, query: string) {
  if (query.length > maxQuery) throw new Error("Query too long");
  // Do not reflect arbitrary Markdown or send search terms to another origin.
  const terms = [...new Set(query.toLowerCase().match(/[\p{L}\p{N}]+/gu))];
  const links = [...pages].map(([path, title]) => `- [${title}](${origin}${path}index.md)`).join("\n");
  if (!terms.length) return "# Search results for: Forward It\n\n" + links + "\n";
  const response = await assets.fetch(new Request(origin + "/search-index.json"));
  if (!response.ok) throw new Error("Search index unavailable");
  const sections = await response.json() as Section[];
  const matches = sections.map(({ heading, text, url }) => {
    const title = heading.toLowerCase();
    const plain = text.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replace(/\s+/g, " ").replaceAll("`", "");
    const body = plain.toLowerCase();
    const score = terms.reduce((n, term) => n + (title.includes(term) ? 3 : body.includes(term) ? 1 : 0), 0);
    const start = Math.max(0, Math.min(...terms.map(t => body.indexOf(t)).filter(i => i >= 0), body.length) - 85);
    const offset = terms.some(t => title.includes(t)) ? 0 : start;
    const excerpt = (offset ? "…" : "") + plain.slice(offset, offset + 320) + (plain.length > offset + 320 ? "…" : "");
    return { score, result: `## [${heading}](${url})\n\n${excerpt}` };
  }).filter(item => item.score).sort((a, b) => b.score - a.score).slice(0, 5);
  return "# Search results for: " + terms.join(" ") + "\n\n" +
    (matches.length ? matches.map(m => m.result).join("\n\n") : "No matches. Browse the documentation.\n\n" + links) + "\n";
}
