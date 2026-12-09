type Env = {
  ASSETS: { fetch(request: Request): Promise<Response> };
};

const site = "forward-it.hackthe.world";
const siteHosts = new Set([site, "forwardit.hackthe.world", "localhost", "127.0.0.1"]);
// The cloud dashboard is retired. Its hostnames send people to the matching page of the site.
const retiredDashboards = new Set(["dash.forward-it.hackthe.world", "dash.forwardit.hackthe.world"]);
const dashboardViews: Record<string, string> = { guide: "/setup/", downloads: "/download/" };
const pages = new Set(["/", "/setup/", "/download/", "/help/"]);
const files = new Set(["/home.css", "/docs.css", "/palette.css", "/site.js", "/legacy.js", "/js-class.js", "/favicon.svg", "/share.jpg"]);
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

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    if (retiredDashboards.has(url.hostname)) {
      const path = dashboardViews[url.searchParams.get("view") ?? ""] ?? "/";
      return Response.redirect(`https://${site}${path}`, 301);
    }
    if (!siteHosts.has(url.hostname)) return new Response("Not found.", { status: 404 });
    if (url.pathname === "/health") return Response.json({ ok: true });
    if (request.method !== "GET" && request.method !== "HEAD") {
      return new Response("Method not allowed.", { status: 405, headers: { Allow: "GET, HEAD" } });
    }
    if (pages.has(url.pathname + "/")) return Response.redirect(`${url.origin}${url.pathname}/${url.search}`, 301);
    if (pages.has(url.pathname)) url.pathname += "index.html";
    else if (!files.has(url.pathname) && !kitFile.test(url.pathname)) return new Response("Not found.", { status: 404 });

    const response = await env.ASSETS.fetch(new Request(url, request));
    const headers = new Headers(response.headers);
    for (const [name, value] of Object.entries(securityHeaders)) headers.set(name, value);
    return new Response(response.body, { status: response.status, headers });
  },
};
