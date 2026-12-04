import { createRemoteJWKSet, jwtVerify } from "jose";

type Env = {
  ASSETS: { fetch(request: Request): Promise<Response> };
  DB: {
    prepare(sql: string): {
      bind(...values: (string | number)[]): {
        all(): Promise<{ results: unknown[] }>;
        run(): Promise<{ meta: { changes: number } }>;
      };
    };
  };
};

const dashboard = "dash.forward-it.hackthe.world";
const marketing = "forward-it.hackthe.world";
const legacyMarketing = "forwardit.hackthe.world";
const legacyDashboard = "dash.forwardit.hackthe.world";
const issuer = "https://above-gelding-9749.clerk.accounts.dev";
const jwks = createRemoteJWKSet(new URL("/.well-known/jwks.json", issuer));
const marketingAssets = new Set(["/style.css", "/home-lab.webp", "/rethink-sans.woff2", "/rethink-sans-OFL.txt", "/example.js", "/remote-client.webp", "/vps-relay.webp", "/local-service.webp"]);

function reply(body: unknown, status = 200) {
  return Response.json(body, { status, headers: { "Cache-Control": "no-store" } });
}

function validHost(input: string) {
  if (input.length === 0 || input.length > 253) return false;
  if (input.includes(":")) {
    if (!/^[0-9a-f:.]+$/i.test(input)) return false;
    try {
      return new URL(`http://[${input}]/`).hostname.startsWith("[");
    } catch {
      return false;
    }
  }
  return input.split(".").every((label) => /^[a-z\d](?:[a-z\d-]{0,61}[a-z\d])?$/i.test(label));
}

async function subject(request: Request, origin: string) {
  const token = request.headers.get("Authorization");
  if (!token?.startsWith("Bearer ") || token.length > 8192) return null;
  try {
    const { payload } = await jwtVerify(token.slice(7), jwks, {
      issuer,
      algorithms: ["RS256"],
      requiredClaims: ["sub", "exp", "iat", "azp"],
    });
    return payload.azp === origin && typeof payload.sid === "string" ? payload.sub : null;
  } catch {
    return null;
  }
}

async function relayDetails(request: Request) {
  if (!request.headers.get("Content-Type")?.toLowerCase().startsWith("application/json")) {
    return reply({ error: "Use a JSON request." }, 415);
  }
  const reader = request.body?.getReader();
  if (!reader) return reply({ error: "Enter relay details." }, 400);
  let size = 0;
  let content = "";
  const decoder = new TextDecoder();
  while (true) {
    const part = await reader.read();
    if (part.done) break;
    size += part.value.length;
    if (size > 2048) {
      await reader.cancel();
      return reply({ error: "Relay details are too large." }, 413);
    }
    content += decoder.decode(part.value, { stream: true });
  }
  let body: { name?: unknown; host?: unknown; port?: unknown };
  try { body = JSON.parse(content + decoder.decode()) ?? {}; } catch {
    return reply({ error: "Enter valid relay details." }, 400);
  }
  const name = typeof body.name === "string" ? body.name.trim() : "";
  const host = typeof body.host === "string" ? body.host.trim().toLowerCase() : "";
  const port = typeof body.port === "number" ? body.port : 0;
  if (!name || name.length > 80 || !validHost(host) || !Number.isInteger(port) || port < 1024 || port > 65535) {
    return reply({ error: "Enter a name, a hostname or IP, and a port from 1024 to 65535." }, 400);
  }
  return { name, host, port };
}

async function relays(request: Request, url: URL, env: Env) {
  const owner = await subject(request, url.origin);
  if (!owner) return reply({ error: "Sign in to manage saved relays." }, 401);
  if (url.pathname === "/api/relays" && request.method === "GET") {
    const { results } = await env.DB.prepare(
      "SELECT id, name, host, port FROM relay WHERE owner = ? ORDER BY created_at DESC, id",
    ).bind(owner).all();
    return reply({ relays: results });
  }
  if (url.pathname === "/api/relays" && request.method === "POST") {
    const details = await relayDetails(request);
    if (details instanceof Response) return details;
    const result = await env.DB.prepare(
      "INSERT OR IGNORE INTO relay (id, owner, name, host, port, created_at) SELECT ?, ?, ?, ?, ?, ? WHERE (SELECT count(*) FROM relay WHERE owner = ?) < 100",
    ).bind(crypto.randomUUID(), owner, details.name, details.host, details.port, Date.now(), owner).run();
    return result.meta.changes === 1 ? reply({ saved: true }, 201) :
      reply({ error: "That endpoint is already saved or the account has reached 100 relays." }, 409);
  }
  const id = url.pathname.match(/^\/api\/relays\/([0-9a-f-]{36})$/i)?.[1];
  if (id && request.method === "PUT") {
    const details = await relayDetails(request);
    if (details instanceof Response) return details;
    const result = await env.DB.prepare(
      "UPDATE OR IGNORE relay SET name = ?, host = ?, port = ? WHERE id = ? AND owner = ?",
    ).bind(details.name, details.host, details.port, id, owner).run();
    if (result.meta.changes === 1) return reply({ saved: true });
    const { results } = await env.DB.prepare("SELECT id FROM relay WHERE id = ? AND owner = ?").bind(id, owner).all();
    return results.length ? reply({ error: "That endpoint is already saved." }, 409)
      : reply({ error: "Relay not found." }, 404);
  }
  if (id && request.method === "DELETE") {
    const result = await env.DB.prepare("DELETE FROM relay WHERE id = ? AND owner = ?").bind(id, owner).run();
    return result.meta.changes === 1 ? reply({ removed: true }) : reply({ error: "Relay not found." }, 404);
  }
  return reply({ error: "Not found." }, 404);
}

export default {
  async fetch(request: Request, env: Env): Promise<Response> {
    const url = new URL(request.url);
    const isDashboard = [dashboard, legacyDashboard, "localhost", "127.0.0.1"].includes(url.hostname);
    const isMarketing = url.hostname === marketing || url.hostname === legacyMarketing;
    if (!isMarketing && !isDashboard) return new Response("Not found.", { status: 404 });
    if (url.pathname === "/health") return reply({ ok: true });
    if (url.pathname.startsWith("/api/")) {
      if (!isDashboard) return reply({ error: "Not found." }, 404);
      try {
        return await relays(request, url, env);
      } catch (error) {
        console.error("Relay database request failed", error);
        return reply({ error: "Could not save or load relays." }, 500);
      }
    }
    if (url.pathname === "/") {
      url.pathname = isDashboard ? "/dashboard.html" : "/marketing.html";
    } else if (url.pathname.endsWith(".html") || (!isDashboard && !marketingAssets.has(url.pathname))) {
      return new Response("Not found.", { status: 404 });
    }
    const response = await env.ASSETS.fetch(new Request(url, request));
    const headers = new Headers(response.headers);
    headers.set("X-Content-Type-Options", "nosniff");
    headers.set("X-Frame-Options", "DENY");
    headers.set("Referrer-Policy", "strict-origin-when-cross-origin");
    return new Response(response.body, { status: response.status, headers });
  },
};
