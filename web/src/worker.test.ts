import { Database } from "bun:sqlite";
import { expect, test } from "bun:test";
import { exportJWK, generateKeyPair, SignJWT } from "jose";
import worker from "./worker";

test("Clerk users can manage only their own saved relays", async () => {
  const issuer = "https://above-gelding-9749.clerk.accounts.dev";
  const origin = "https://dash.forward-it.hackthe.world";
  const { publicKey, privateKey } = await generateKeyPair("RS256");
  const key = await exportJWK(publicKey);
  const realFetch = globalThis.fetch;
  globalThis.fetch = (async (input: string | URL | Request) => {
    const url = typeof input === "object" && "url" in input ? input.url : String(input);
    if (url !== `${issuer}/.well-known/jwks.json`) throw new Error(`Unexpected URL ${url}`);
    return Response.json({ keys: [{ ...key, kid: "test", alg: "RS256" }] });
  }) as typeof fetch;
  const database = new Database(":memory:");
  try {
    database.exec(await Bun.file(new URL("../migrations/0001_relays.sql", import.meta.url)).text());
    const env = {
      ASSETS: { fetch: async () => new Response("test") },
      DB: {
        prepare(sql: string) {
          return {
            bind(...values: (string | number)[]) {
              const statement = database.query(sql);
              return {
                all: async () => ({ results: statement.all(...values) }),
                run: async () => ({ meta: { changes: statement.run(...values).changes } }),
              };
            },
          };
        },
      },
    };
    const sign = (user: string, party = origin) => new SignJWT({ sid: "test-session", azp: party })
      .setProtectedHeader({ alg: "RS256", kid: "test" })
      .setSubject(user)
      .setIssuer(issuer)
      .setIssuedAt()
      .setExpirationTime("5m")
      .sign(privateKey);
    const alice = await sign("alice");
    const bob = await sign("bob");
    const request = (path: string, token = "", init: RequestInit = {}) =>
      worker.fetch(new Request(`${origin}${path}`, {
        ...init,
        headers: { Authorization: `Bearer ${token}`, "Content-Type": "application/json" },
      }), env);

    expect((await request("/api/relays")).status).toBe(401);
    expect((await request("/api/relays", await sign("alice", "https://example.com"))).status).toBe(401);
    expect((await request("/api/relays", alice, {
      method: "POST", body: JSON.stringify({ name: "Home", host: "relay.example.com", port: 7000 }),
    })).status).toBe(201);

    const saved = await (await request("/api/relays", alice)).json();
    expect(saved.relays).toHaveLength(1);
    expect((await (await request("/api/relays", bob)).json()).relays).toEqual([]);
    const path = `/api/relays/${saved.relays[0].id}`;
    expect((await request(path, bob, { method: "DELETE" })).status).toBe(404);
    expect((await request(path, alice, { method: "DELETE" })).status).toBe(200);
  } finally {
    globalThis.fetch = realFetch;
    database.close();
  }
});
