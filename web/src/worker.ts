import { discovery, maxQuery, origin, pages, searchPath, site } from "./documents";
import { mcp } from "./mcp";
import { type Assets, search } from "./search";

type Env = { ASSETS: Assets };
const siteHosts = new Set([site, "forwardit.hackthe.world", "localhost", "127.0.0.1"]);
// The cloud dashboard is retired. Its hostnames send people to the matching page of the site.
const retiredDashboards = new Set(["dash.forward-it.hackthe.world", "dash.forwardit.hackthe.world"]);
const dashboardViews: Record<string, string> = { guide: "/setup/", downloads: "/download/" };
const files = new Set(["/home.css", "/docs.css", "/palette.css", "/site.js", "/webmcp.js", "/legacy.js", "/js-class.js", "/favicon.svg", "/share.jpg"]);
// The page kit (assets/) and the self-hosted faces (fonts/): plain file names only, no dot segments.
const kitFile = /^\/(?:assets|fonts)\/(?:[\w-]+\/)*[\w-]+\.(?:css|js|json|svg|woff2|txt)$/;

const securityHeaders = {
  "X-Content-Type-Options": "nosniff",
  "X-Frame-Options": "DENY",
  "Referrer-Policy": "strict-origin-when-cross-origin",
  "Content-Security-Policy": [
    "default-src 'self'",
    // the two inline lines in the home page's head: the hero entrance and the moment guard
    "script-src 'self' 'sha256-tLacyvDXM7iOBdrKicHZHGDOpIjXw5dTwO25l/lTFaI=' 'sha256-1bYHHe3SE5ji7T/2HhIPPaOd3hoICy83QpaTDL+iRYk='",
    "style-src 'self' 'unsafe-inline'",
    "img-src 'self' data: blob:",
    "font-src 'self'",
    "connect-src 'self'",
    "base-uri 'none'",
    "form-action 'none'",
    "frame-ancestors 'none'",
  ].join("; "),
};

const markdownPaths = new Map([...pages.keys()].map(path => [path + "index.md", path]));

function prefersMarkdown(accept: string) {
  const weights = new Map<string, number>();
  for (const range of accept.toLowerCase().split(",")) {
    const [type, ...params] = range.trim().split(/\s*;\s*/);
    const q = params.find(p => p.startsWith("q="))?.slice(2) ?? "1";
    const value = Number(q);
    if (value >= 0 && value <= 1) weights.set(type, value);
  }
  const md = weights.get("text/markdown") ?? 0;
  const html = weights.get("text/html") ?? weights.get("text/*") ?? weights.get("*/*") ?? 0;
  return md > 0 && md >= html;
}

async function route(request: Request, env: Env): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname;
  if (retiredDashboards.has(url.hostname)) {
    const target = dashboardViews[url.searchParams.get("view") ?? ""] ?? "/";
    return Response.redirect(origin + target, 301);
  }
  if (!siteHosts.has(url.hostname)) return new Response("Not found.", { status: 404 });
  if (path === "/mcp") return mcp(request, env.ASSETS);
  if (request.method !== "GET" && request.method !== "HEAD") {
    return new Response("Method not allowed.", { status: 405, headers: { Allow: "GET, HEAD" } });
  }
  if (path === "/health") return Response.json({ ok: true });
  if (path === searchPath) {
    const query = url.searchParams.get("q") ?? "";
    if (query.length > maxQuery) return new Response("Query too long.", { status: 400 });
    return new Response(await search(env.ASSETS, query), { headers: {
      "Content-Type": "text/markdown; charset=utf-8", "Cache-Control": "no-store",
      "Access-Control-Allow-Origin": "*", "X-Robots-Tag": "noindex",
    } });
  }
  if (pages.has(path + "/")) return Response.redirect(url.origin + path + "/" + url.search, 301);
  const page = pages.has(path) ? path : markdownPaths.get(path);
  if (pages.has(path)) {
    url.pathname += prefersMarkdown(request.headers.get("Accept") ?? "") ? "index.md" : "index.html";
  } else if (!page && !discovery.has(path) && !files.has(path) && !kitFile.test(path)) {
    return new Response("Not found.", { status: 404 });
  }
  const response = await env.ASSETS.fetch(new Request(url, request));
  const headers = new Headers(response.headers);
  const type = markdownPaths.has(url.pathname) ? "text/markdown" : discovery.get(path);
  if (type) {
    headers.set("Content-Type", type + "; charset=utf-8");
    headers.set("Access-Control-Allow-Origin", "*");
  }
  if (page) {
    const md = page + "index.md";
    if (pages.has(path)) headers.append("Vary", "Accept");
    headers.set("Link", [
      `<${origin}${page}>; rel="canonical"`,
      `<${origin}${md}>; rel="alternate"; type="text/markdown"`,
      '</llms.txt>; rel="describedby"', '</.well-known/api-catalog>; rel="api-catalog"',
      '</.well-known/ai-catalog.json>; rel="ai-catalog"', '</agents.md>; rel="service-doc"',
    ].join(", "));
    if (type) headers.set("Content-Location", md);
  }
  return new Response(response.body, { status: response.status, headers });
}

export default {
  async fetch(request: Request, env: Env) {
    const response = await route(request, env);
    const headers = new Headers(response.headers);
    for (const [name, value] of Object.entries(securityHeaders)) headers.set(name, value);
    return new Response(request.method === "HEAD" ? null : response.body, { status: response.status, headers });
  },
};
