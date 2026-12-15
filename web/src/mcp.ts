import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { WebStandardStreamableHTTPServerTransport } from "@modelcontextprotocol/sdk/server/webStandardStreamableHttp.js";
import { z } from "zod";
import { maxQuery, origin, pages, searchTool, serverInfo } from "./documents";
import { type Assets, search } from "./search";

export async function mcp(request: Request, assets: Assets) {
  const from = request.headers.get("Origin");
  if (from !== null && from !== new URL(request.url).origin) return new Response(null, { status: 403 });
  if (request.method !== "POST") return new Response(null, { status: 405, headers: { Allow: "POST" } });

  // No sessions, relay operations, arbitrary URLs or access to client settings.
  const server = new McpServer(serverInfo);
  server.registerTool(searchTool.name, {
    description: searchTool.description,
    inputSchema: { query: z.string().trim().min(1).max(maxQuery) },
    annotations: { readOnlyHint: true, openWorldHint: false },
  }, async ({ query }) => ({ content: [{ type: "text", text: await search(assets, query) }] }));
  for (const [path, title] of pages) {
    const uri = origin + path + "index.md";
    server.registerResource(title, uri, { mimeType: "text/markdown" }, async () => {
      const response = await assets.fetch(new Request(uri));
      if (!response.ok) throw new Error("Documentation unavailable");
      return { contents: [{ uri, mimeType: "text/markdown", text: await response.text() }] };
    });
  }
  const transport = new WebStandardStreamableHTTPServerTransport({
    sessionIdGenerator: undefined, enableJsonResponse: true, maxRequestBodySize: 16384,
  });
  await server.connect(transport);
  try {
    return await transport.handleRequest(request);
  } finally {
    await server.close();
  }
}
