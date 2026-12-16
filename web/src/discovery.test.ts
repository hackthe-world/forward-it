import { beforeAll, expect, test } from "bun:test";
import { buildDocs } from "./build-docs";
import { discovery, maxQuery, origin, pages, searchPath, searchTool } from "./documents";
import worker from "./worker";

beforeAll(buildDocs);

const assets = {
  async fetch(request: Request) {
    const file = Bun.file("dist" + new URL(request.url).pathname);
    return await file.exists() ? new Response(file) : new Response(null, { status: 404 });
  },
};
const get = (path: string, init?: RequestInit) =>
  worker.fetch(new Request(new URL(path, origin), init), { ASSETS: assets });

test("every page has canonical HTML, a stable Markdown URL and a negotiable variant", async () => {
  const map = await (await get("/sitemap.xml")).text();
  const index = await (await get("/llms.txt")).text();
  const full = await (await get("/llms-full.txt")).text();
  expect(map.match(/<loc>/g)?.length).toBe(pages.size);
  for (const page of pages.keys()) {
    expect(map).toContain("<loc>" + origin + page + "</loc>");
    expect(index).toContain(origin + page + "index.md");
    const browser = await get(page);
    expect(browser.headers.get("Vary")).toContain("Accept");
    expect(browser.headers.get("Link")).toContain(page + "index.md");
    expect(await browser.text()).toContain('name="agent:endpoint"');
    const response = await get(page, { headers: { Accept: "text/markdown, text/html;q=0.4" } });
    expect(response.headers.get("Vary")).toContain("Accept");
    expect(response.headers.get("Content-Type")).toContain("text/markdown");
    const body = await response.text();
    expect(body).toEqual(await (await get(page + "index.md")).text());
    expect(body).toStartWith("---\nagent:");
    expect(full).toContain(body.split("\n---\n")[1].trim());
    expect(body).not.toMatch(/<script|data-v=|ui-win__/);
  }
  expect(full).toContain("sudo bash Forward-It-Linux.sh --headless");
  expect(full).toContain("sudo bash Forward-It-Relay.sh");
  expect(full).toContain("X25519MLKEM768");
  expect(full).toContain("Forward-It-Linux-amd64.deb");
  expect(full).toContain("Forward-It-Linux-arm64.deb");
  expect(full).not.toContain("Forward-It-Headless-Linux.sh");
  expect(full).not.toContain("Forward-It-Relay-Linux.sh");
  expect(full).not.toContain(".tar.gz");
  for (const accept of ["*/*", "text/html,text/markdown;q=0.1", "text/markdown;q=0", "text/markdownx"]) {
    expect(await (await get("/", { headers: { accept } })).text()).toContain("<!doctype html>");
  }
});

test("only public discovery files are served, with correct types, links and skill digest", async () => {
  for (const [path, type] of discovery) {
    const response = await get(path);
    expect(response.status).toBe(200);
    expect(response.headers.get("Content-Type")).toStartWith(type);
    if (type.includes("json")) expect(await response.json()).toBeObject();
    const head = await get(path, { method: "HEAD" });
    expect(head.status).toBe(200);
    expect(head.body).toBeNull();
  }
  const robots = await (await get("/robots.txt")).text();
  expect(robots).toContain("Sitemap: " + origin + "/sitemap.xml");
  expect(robots).toContain("OAI-SearchBot");
  const { skills } = await (await get("/.well-known/agent-skills/index.json")).json();
  const skill = await (await get(skills[0].url)).arrayBuffer();
  expect(skills[0].digest).toBe("sha256:" + new Bun.CryptoHasher("sha256").update(skill).digest("hex"));
  for (const path of ["/search-index.json", "/.well-known/secret", "/.well-known/openid-configuration", "/api/relays"]) {
    expect((await get(path)).status).toBe(404);
  }
});

test("bounded public search ranks matching sections without reflecting markup", async () => {
  const results = await (await get(searchPath + "?q=headless+home+server")).text();
  expect(results.split("\n")[2]).toContain("Headless home server client");
  expect(results).toContain(origin + "/setup/index.md");
  expect(await (await get(searchPath + "?q=%3Cscript%3E")).text()).not.toContain("<script>");
  expect((await get(searchPath + "?q=" + "a".repeat(maxQuery + 1))).status).toBe(400);
  expect((await get(searchPath, { method: "POST" })).status).toBe(405);
});

test("MCP advertises just public documentation and refuses foreign browser origins", async () => {
  const rpc = async (method: string, params = {}, from = origin) => get("/mcp", {
    method: "POST", headers: { Origin: from, "Content-Type": "application/json", Accept: "application/json, text/event-stream" },
    body: JSON.stringify({ jsonrpc: "2.0", id: 1, method, params }),
  });
  expect((await get("/mcp")).status).toBe(405);
  expect((await rpc("tools/list", {}, "https://another.example")).status).toBe(403);
  const init = await (await rpc("initialize", {
    protocolVersion: "2025-11-25", capabilities: {}, clientInfo: { name: "test", version: "1" },
  })).json();
  const card = await (await get("/.well-known/mcp/server-card.json")).json();
  expect(init.result.serverInfo).toEqual(card.serverInfo);
  const list = await (await rpc("tools/list")).json();
  expect(list.result.tools.map((t: any) => t.name)).toEqual([searchTool.name]);
  const call = await (await rpc("tools/call", { name: searchTool.name, arguments: { query: "IPv6" } })).json();
  expect(call.result.content[0].text).toContain("IPv6");
  const docs = await (await rpc("resources/list")).json();
  expect(docs.result.resources).toHaveLength(4);
  const uri = origin + "/setup/index.md";
  const page = await (await rpc("resources/read", { uri })).json();
  expect(page.result.contents[0].text).toContain("pairing.json");
  expect((await (await rpc("resources/read", { uri: origin + "/private" })).json()).error).toBeDefined();
});

test("natural-language searches lead to actionable documentation", async () => {
  for (const [query, expected] of [
    ["How do I test UDP?", "Test from outside"],
    ["How do I set up a relay?", "Set up Forward It"],
    ["Which builds support ARM64?", "ARM64"],
    ["How do I troubleshoot a forwarding error?", "Relay error"],
    ["How do I install Windows without admin?", "without admin rights"],
  ]) {
    const response = await get(searchPath + "?" + new URLSearchParams({ q: query }));
    expect((await response.text()).split("\n## ")[1]).toContain(expected);
  }
});
