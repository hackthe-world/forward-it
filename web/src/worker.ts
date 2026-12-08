type Env = {
  ASSETS: { fetch(request: Request): Promise<Response> };
};

const site = "forward-it.hackthe.world";
const siteHosts = new Set([site, "forwardit.hackthe.world", "localhost", "127.0.0.1"]);
// The cloud dashboard is retired. Its hostnames send people to the matching part of the site.
const retiredDashboards = new Set(["dash.forward-it.hackthe.world", "dash.forwardit.hackthe.world"]);
const dashboardViews: Record<string, string> = { guide: "#setup", downloads: "#downloads" };
const assets = new Set(["/style.css", "/site.js", "/favicon.svg", "/rethink-sans.woff2", "/rethink-sans-OFL.txt", "/jetbrains-mono.woff2", "/jetbrains-mono-OFL.txt"]);

const securityHeaders = {
  "X-Content-Type-Options": "nosniff",
  "X-Frame-Options": "DENY",
  "Referrer-Policy": "strict-origin-when-cross-origin",
  "Content-Security-Policy": "default-src 'self'; script-src 'self' 'sha256-qOhFsq0QMV2REqNwk5hGH5bZE9SkX6gt6yeyKdYPv+U='; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
};

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (retiredDashboards.has(url.hostname)) {
      const hash = dashboardViews[url.searchParams.get("view") ?? ""] ?? "";
      return Response.redirect(`https://${site}/${hash}`, 301);
    }
    if (!siteHosts.has(url.hostname)) return new Response("Not found.", { status: 404 });
    if (url.pathname === "/health") return Response.json({ ok: true });
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("Method not allowed.", { status: 405, headers: { Allow: "GET, HEAD" } });
    }
    if (url.pathname === "/") url.pathname = "/index.html";
    else if (!assets.has(url.pathname)) return new Response("Not found.", { status: 404 });

    const response = await env.ASSETS.fetch(new Request(url, request));
    const headers = new Headers(response.headers);
    for (const [name, value] of Object.entries(securityHeaders)) headers.set(name, value);
    return new Response(response.body, { status: response.status, headers });
  },
};
