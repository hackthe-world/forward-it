import { expect, test } from "bun:test";
import worker from "./worker";

const env = {
  ASSETS: { fetch: async (request: Request) => new Response(new URL(request.url).pathname) },
};
const get = (url: string, init?: RequestInit) => worker.fetch(new Request(url, init), env);

test("retired dashboard hostnames redirect to the matching page", async () => {
  for (const [from, to] of [
    ["https://dash.forward-it.hackthe.world/", "https://forward-it.hackthe.world/"],
    ["https://dash.forward-it.hackthe.world/?view=guide#add-forward", "https://forward-it.hackthe.world/setup/"],
    ["https://dash.forwardit.hackthe.world/?view=downloads", "https://forward-it.hackthe.world/download/"],
    ["https://dash.forward-it.hackthe.world/api/relays", "https://forward-it.hackthe.world/"],
  ]) {
    const response = await get(from);
    expect(response.status).toBe(301);
    expect(response.headers.get("Location")).toBe(to);
  }
});

test("the site serves its pages, the kit and its files only", async () => {
  const home = await get("https://forward-it.hackthe.world/");
  expect(await home.text()).toBe("/index.html");
  expect(home.headers.get("Content-Security-Policy")).toContain("frame-ancestors 'none'");
  for (const page of ["setup", "download", "help"]) {
    expect(await (await get(`https://forward-it.hackthe.world/${page}/`)).text()).toBe(`/${page}/index.html`);
    const bare = await get(`https://forward-it.hackthe.world/${page}?x=1`);
    expect(bare.status).toBe(301);
    expect(bare.headers.get("Location")).toBe(`https://forward-it.hackthe.world/${page}/?x=1`);
  }
  for (const path of ["/site.js", "/home.css", "/assets/system.js", "/assets/ui/window/fragment.css", "/fonts/outfit.woff2"]) {
    expect(await (await get(`https://forward-it.hackthe.world${path}`)).text()).toBe(path);
  }
  for (const path of ["/index.html", "/setup/index.html", "/dashboard.html", "/api/relays", "/wrangler.jsonc", "/assets/../wrangler.jsonc", "/assets/demo.html", "/fonts/"]) {
    expect((await get(`https://forward-it.hackthe.world${path}`)).status).toBe(404);
  }
  expect((await get("https://forward-it.hackthe.world/", { method: "POST" })).status).toBe(405);
  expect((await get("https://elsewhere.example/")).status).toBe(404);
});
