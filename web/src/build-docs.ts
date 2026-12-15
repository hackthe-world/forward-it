import { parseHTML } from "linkedom";
import { origin, site, pages, searchPath, searchTool, serverInfo, skillPath, maxQuery } from "./documents";

const write = (path: string, data: string | object) =>
  Bun.write("dist" + path, typeof data === "string" ? data : JSON.stringify(data, null, 2) + "\n");

const search = {
  endpoint: origin + searchPath + "?q={query}",
  instructions: searchTool.description,
  method: "GET",
  documentation: origin + "/agents.md",
};

// Extract only the authored content. Keep both manual setup tabs and commands,
// excluding the form, example windows, navigation and clipboard controls.
function markdown(html: string, page: string) {
  const main = parseHTML(html).document.querySelector("main")!;
  main.querySelectorAll("aside, button, svg, script, .ui, .frame, .d-dl-header, [role=img]").forEach(el => el.remove());
  main.querySelectorAll("a[href]").forEach(a => {
    const url = new URL(a.getAttribute("href")!, origin + page);
    a.textContent = "[" + a.textContent!.trim() + "](" + url.href + ")";
  });
  main.querySelectorAll("code").forEach(c => {
    if (!c.closest("pre")) c.textContent = "`" + c.textContent + "`";
  });
  main.querySelectorAll("small").forEach(s => s.before(" "));
  main.querySelectorAll(".d-n").forEach(n => n.after(". "));
  const lines: string[] = [];
  const blocks = "h1,h2,h3,h4,p,pre,summary,dt,dd,.facts li,.d-dl-row,.d-cmd-head,.d-share,a.btn,a.link,a.d-btn";
  for (const el of main.querySelectorAll(blocks)) {
    if (el.parentElement?.closest(blocks)) continue;
    const text = el.textContent!.trim().replace(/\s+/g, " ");
    if (!text) continue;
    if (el.matches("pre")) lines.push("```\n" + el.textContent!.trim() + "\n```");
    else if (el.matches("h1,h2,h3,h4")) {
      const level = Number(el.localName[1]) - Number(page === "/setup/" && el.matches("h3,h4"));
      lines.push("#".repeat(level) + " " + text);
    } else if (el.matches("summary,dt")) lines.push("### " + text);
    else if (el.matches(".d-dl-row")) {
      const [system, ...cells] = [...el.children].map(child => child.textContent!.trim());
      lines.push("## " + system, ...cells);
    } else if (el.matches("li")) lines.push("- " + text);
    else lines.push(text);
  }
  if (page === "/") {
    const version = lines.shift();
    lines[0] = "# Forward It — " + lines[0].slice(2);
    lines.splice(1, 0, version!);
  }
  if (page === "/setup/") {
    const lead = lines.findIndex(s => s.startsWith("Enter your relay"));
    lines[lead] = "These examples use relay.example.com, amd64 and TCP 25565. Substitute your own host, architecture, ports and protocols. The interactive guide can generate the commands for you.";
  }
  return lines.join("\n\n") + "\n";
}

export async function buildDocs() {
  const docs = [];
  for (const [page, title] of pages) {
    const html = await Bun.file("public" + page + "index.html").text();
    const path = page + "index.md";
    const body = markdown(html, page);
    if (!body.startsWith("# ") || !html.includes('rel="canonical" href="' + origin + page + '"')) {
      throw new Error("Missing heading or canonical link for " + page);
    }
    docs.push({ page, title, body, path });
    const tags = Object.entries(search).map(([k,v]) => `<meta name="agent:${k}" content="${v}">`);
    tags.push(`<link rel="alternate" type="text/markdown" href="${path}">`,
      '<link rel="describedby" href="/llms.txt">', '<link rel="ai-catalog" href="/.well-known/ai-catalog.json">',
      '<link rel="api-catalog" href="/.well-known/api-catalog">', '<script type="module" src="/webmcp.js"></script>');
    await write(page + "index.html", html.replace("</head>", tags.join("\n") + "\n</head>"));
    const front = Object.entries(search).map(([k,v]) => "  " + k + ": " + JSON.stringify(v));
    await write(path, ["---", "agent:", ...front, "---", "", body].join("\n"));
  }
  await write("/sitemap.xml", `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9">
${docs.map(d => `  <url><loc>${origin}${d.page}</loc></url>`).join("\n")}
</urlset>
`);
  await write("/robots.txt", `User-agent: *
Allow: /
Disallow: /health
Content-Signal: search=yes, ai-input=yes, ai-train=no

User-agent: OAI-SearchBot
User-agent: Claude-SearchBot
User-agent: PerplexityBot
User-agent: ChatGPT-User
User-agent: Claude-User
Allow: /
Disallow: /health
Content-Signal: search=yes, ai-input=yes, ai-train=no

User-agent: GPTBot
User-agent: ClaudeBot
Disallow: /

Sitemap: ${origin}/sitemap.xml
Agentmap: ${origin}/.well-known/ai-catalog.json
`);
  await write("/llms.txt", `# Forward It

> Self-hosted TCP and UDP forwarding through your own dual-stack Linux VPS. Windows and Linux desktop clients and a headless Linux client. No hosted relay or account.

## Documentation

${docs.map(d => `- [${d.title}](${origin}${d.path})`).join("\n")}
- [All four pages in one file](${origin}/llms-full.txt)

## Agent tools

- [Search and read the docs](${origin}/agents.md)
- [Setup skill](${origin}${skillPath})
`);
  await write("/llms-full.txt", docs.map(d => d.body).join("\n"));
  await write("/search-index.json", docs.flatMap(d =>
    d.body.trim().split(/\n+(?=#{1,4} )/).map(section => {
      const [heading, ...lines] = section.split("\n");
      return { heading: heading.replace(/^#+ /, ""), text: lines.join("\n").trim(), url: origin + d.path };
    }).filter(section => section.text)
  ));
  await write("/agents.md", `# Forward It documentation tools

Read [the index](${origin}/llms.txt) or request any page with \`Accept: text/markdown\`.

Search via GET [${searchPath}?q=headless](${origin}${searchPath}?q=headless). URL-encode up to ${maxQuery} characters in q. Results contain matching section headings, excerpts and source links. An empty query lists the pages.

Connect a Streamable HTTP MCP client to ${origin}/mcp. Use \`${searchTool.name}\` with a query string, or list and read the four Markdown resources. Browsers supporting WebMCP expose the same search tool.

All documentation is public. No credentials are required. Only send public keywords. Keep pairing files, tokens and host details private. These tools cannot inspect or modify a relay.
`);
  const skill = await Bun.file("src/forward-it-setup.md").text();
  await write(skillPath, skill);
  await write("/.well-known/agent-skills/index.json", {
    $schema: "https://schemas.agentskills.io/discovery/0.2.0/schema.json",
    skills: [{ name: "forward-it-setup", type: "skill-md", description: skill.match(/^description: (.+)$/m)![1],
      url: origin + skillPath, digest: "sha256:" + new Bun.CryptoHasher("sha256").update(skill).digest("hex") }],
  });
  await write("/.well-known/mcp/server-card.json", {
    serverInfo, protocolVersion: "2025-11-25", capabilities: { tools: {}, resources: {} },
    transport: { type: "streamable-http", endpoint: origin + "/mcp" },
  });
  await write("/.well-known/api-catalog", { linkset: [{
    anchor: origin + searchPath,
    "service-desc": [{ href: origin + "/openapi.json", type: "application/json" }],
    "service-doc": [{ href: origin + "/agents.md", type: "text/markdown" }],
    status: [{ href: origin + "/health", type: "application/json" }],
  }] });
  await write("/openapi.json", {
    openapi: "3.1.0", info: { title: "Forward It documentation search", version: serverInfo.version },
    servers: [{ url: origin }], paths: { [searchPath]: { get: {
      operationId: searchTool.name, description: searchTool.description,
      parameters: [{ name: "q", in: "query", schema: { type: "string", maxLength: maxQuery } }],
      responses: { "200": { description: "Matching sections or the page index", content: { "text/markdown": { schema: { type: "string" } } } },
        "400": { description: "Query too long" } },
    } } },
  });
  const entry = (id: string, displayName: string, path: string, type: string, representativeQueries: string[]) =>
    ({ identifier: "urn:air:" + site + ":docs:" + id, displayName, type, url: origin + path, representativeQueries });
  await write("/.well-known/ai-catalog.json", {
    specVersion: "1.0", host: { displayName: "Forward It", identifier: origin },
    entries: [
      entry("setup", "Forward It setup", skillPath, "text/markdown", ["How do I set up a dual-stack relay?", "How do I pair a headless home server?"]),
      entry("search", "Search Forward It documentation", "/openapi.json", "application/json", ["Why is my forward still waiting?", "How do I test UDP?"]),
      entry("mcp", "Forward It documentation MCP", "/.well-known/mcp/server-card.json", "application/json", ["Read the installation guide", "Which builds support ARM64?"]),
    ],
  });
  await write("/.well-known/poppy.json", { protocol_version: "0.1", organization: { name: "Forward It", domain: site }, web: {} });
}

if (import.meta.main) await buildDocs();
