export const site = "forward-it.hackthe.world";
export const origin = "https://" + site;
export const pages = new Map([
  ["/", "Forward It overview"],
  ["/setup/", "Desktop, relay and headless setup"],
  ["/download/", "Downloads and SHA-256 verification"],
  ["/help/", "Troubleshooting and tunnel security"],
]);

export const searchPath = "/.well-known/search";
export const searchTool = {
  name: "search_forward_it_docs",
  description: "Search public Forward It documentation for setup, downloads or troubleshooting. Use keywords only. Never send private configuration or credentials.",
};
export const maxQuery = 160;
export const serverInfo = { name: "forward-it-docs", version: "1.0.0" };
export const skillPath = "/.well-known/agent-skills/forward-it-setup/SKILL.md";
export const discovery = new Map([
  ["/robots.txt", "text/plain"],
  ["/sitemap.xml", "application/xml"],
  ["/llms.txt", "text/plain"],
  ["/llms-full.txt", "text/plain"],
  ["/agents.md", "text/markdown"],
  ["/openapi.json", "application/json"],
  ["/.well-known/api-catalog", "application/linkset+json"],
  ["/.well-known/ai-catalog.json", "application/json"],
  ["/.well-known/mcp/server-card.json", "application/json"],
  ["/.well-known/agent-skills/index.json", "application/json"],
  [skillPath, "text/markdown"],
  ["/.well-known/poppy.json", "application/json"],
]);
