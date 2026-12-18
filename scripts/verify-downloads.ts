import { readFileSync } from "node:fs";

const read = (path: string) => readFileSync(`${import.meta.dir}/../${path}`, "utf8");
const assets = new Set(read("packaging/release-assets.txt").trim().split("\n"));
const { version } = Bun.TOML.parse(read("desktop/Cargo.toml")).package as { version: string };
const releases = "https://github.com/hackthe-world/forward-it/releases";
const pinned = `${releases}/download/v${version}/`;
const latest = `${releases}/latest/download/`;
const notes = "packaging/release-notes.md";
const downloads = "web/public/download/index.html";

for (const file of [notes, "README.md", downloads, "web/public/setup/index.html", "web/public/help/index.html"]) {
  const missing = new Set(assets);
  for (const [index, line] of read(file).split("\n").entries()) {
    function fail(message: string) {
      console.error(`${file}:${index + 1}: ${message}\n${line}`);
      process.exitCode = 1;
    }

    // Include standalone filenames in commands as well as links.
    for (const [name] of line.matchAll(/\b(?:[\w-][\w.-]*\.(?:sh|exe|deb|tar\.gz|zip)\b|forward-it[-_][\w.-]+\.[a-z0-9]+|SHA256SUMS[\w.-]*)/gi)) {
      const asset = name.replace(/\.$/, "");
      if (asset.endsWith(".timer") || asset === "install-relay.sh" || asset === "package.sh") continue;
      if (!assets.has(asset)) fail(`Unknown release asset ${asset}`);
    }

    for (const [url] of line.matchAll(/https?:\/\/[^\s<>"'`)]+/g)) {
      if (url === releases + "/latest") continue;
      if (!url.includes("/releases/") && !/\/(forward-it[-_]|SHA256SUMS)/i.test(url)) continue;
      const name = url.split("/").pop()!;
      if (!assets.has(name) || (url !== pinned + name && url !== latest + name)) {
        fail(`Invalid release URL ${url}`);
      }
    }

    for (const [, label, url] of line.matchAll(/\[`([^`]+)`\]\(([^)]+)\)/g)) {
      if (file !== notes) continue;
      if (!assets.has(label) || url !== pinned + label) fail(`Invalid download for ${label}`);
      if (line.startsWith("|") || label === "SHA256SUMS") missing.delete(label);
    }
    for (const [, url, label] of line.matchAll(/<a [^>]*href="([^"]+)">(?:<code>)?([^<]+)/g)) {
      if (!assets.has(label)) continue;
      if (url !== latest + label && url !== pinned + label) fail(`Invalid download for ${label}`);
      missing.delete(label);
    }
  }
  if ((file === notes || file === downloads) && missing.size) {
    console.error(`${file}: missing download links for ${[...missing].join(", ")}`);
    process.exitCode = 1;
  }
}
