import { maxQuery, searchPath, searchTool } from "./documents";

type ModelContext = {
  registerTool(tool: object): void | Promise<void>;
};
const context = (document as Document & { modelContext?: ModelContext }).modelContext ??
  (navigator as Navigator & { modelContext?: ModelContext }).modelContext;

// This tool has the lifetime of the document and never reads the setup form.
if (context?.registerTool) {
  await context.registerTool({
    ...searchTool,
    inputSchema: {
      type: "object",
      properties: { query: { type: "string", minLength: 1, maxLength: maxQuery } },
      required: ["query"],
      additionalProperties: false,
    },
    annotations: { readOnlyHint: true },
    async execute({ query }: { query: string }) {
      if (typeof query !== "string" || !query.trim() || query.length > maxQuery) throw new Error("Invalid query");
      const response = await fetch(searchPath + "?" + new URLSearchParams({ q: query }), { credentials: "omit" });
      if (!response.ok) throw new Error("Documentation search failed");
      return { content: [{ type: "text", text: await response.text() }] };
    },
  });
}
