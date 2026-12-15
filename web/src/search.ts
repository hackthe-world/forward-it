import { maxQuery, origin, pages } from "./documents";

export type Assets = { fetch(request: Request): Promise<Response> };
type Section = { heading: string; text: string; url: string };

const stopWords = new Set("a an and are at can do does for how i in is it my of on or the to what when where which with your".split(" "));
const words = (s: string) => s.toLowerCase().match(/[\p{L}\p{N}]+/gu) ?? [];

function rank({ heading, text, url }: Section, terms: Map<string, number>) {
  // Give matches across several terms more weight than a single heading hit.
  const plain = text.replace(/\[([^\]]+)\]\([^)]+\)/g, "$1").replace(/\s+/g, " ").replaceAll("`", "");
  const titleWords = new Set(words(heading));
  const bodyWords = words(plain);
  const body = plain.toLowerCase();
  let score = 0;
  let first = plain.length;
  for (const [term, weight] of terms) {
    const count = bodyWords.filter(word => word === term).length;
    if (count) first = Math.min(first, body.indexOf(term));
    if (titleWords.has(term) || count) score += 6 * weight;
    if (titleWords.has(term)) score += 3 * weight;
    score += Math.min(count, 3) * weight;
  }
  const offset = first === plain.length ? 0 : Math.max(0, first - 80);
  const excerpt = (offset ? "…" : "") + plain.slice(offset, offset + 320) + (plain.length > offset + 320 ? "…" : "");
  return { score, result: `## [${heading}](${url})\n\n${excerpt}` };
}

export async function search(assets: Assets, query: string) {
  if (query.length > maxQuery) throw new Error("Query too long");
  // Do not reflect arbitrary Markdown or send search terms to another origin.
  const keywords = [...new Set(words(query))];
  const terms = keywords.filter(term => !stopWords.has(term));
  const links = [...pages].map(([path, title]) => `- [${title}](${origin}${path}index.md)`).join("\n");
  if (!terms.length) return "# Search results for: Forward It\n\n" + links + "\n";
  const response = await assets.fetch(new Request(origin + "/search-index.json"));
  if (!response.ok) throw new Error("Search index unavailable");
  const sections = await response.json() as Section[];
  // Inverse document frequency keeps common words like 'forwarding' from
  // outranking the symptom or protocol the reader is searching for.
  const vocab = sections.map(s => new Set(words(s.heading + " " + s.text)));
  const weights = new Map(terms.map(term => {
    const frequency = vocab.filter(tokens => tokens.has(term)).length;
    return [term, Math.log(1 + sections.length / (1 + frequency))];
  }));
  const matches = sections.map(section => rank(section, weights)).filter(item => item.score)
    .sort((a, b) => b.score - a.score).slice(0, 5);
  return "# Search results for: " + keywords.join(" ") + "\n\n" +
    (matches.length ? matches.map(m => m.result).join("\n\n") : "No matches. Browse the documentation.\n\n" + links) + "\n";
}
