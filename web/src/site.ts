type Preset = "java" | "bedrock" | "ssh" | "web" | "custom";
type Config = {
  host: string;
  user: string;
  arch: "amd64" | "arm64";
  tunnel: string;
  range: string;
  preset: Preset;
  proto: "TCP" | "UDP";
  local: string;
  pub: string;
};

const PRESETS: Record<Exclude<Preset, "custom">, { label: string; name: string; proto: "TCP" | "UDP"; local: number; app: string }> = {
  java: { label: "Minecraft Java", name: "minecraft-java", proto: "TCP", local: 25565, app: "Minecraft Java · TCP 25565" },
  bedrock: { label: "Minecraft Bedrock", name: "minecraft-bedrock", proto: "UDP", local: 19132, app: "Minecraft Bedrock · UDP 19132" },
  ssh: { label: "SSH", name: "ssh", proto: "TCP", local: 22, app: "SSH · TCP 22" },
  web: { label: "a development server", name: "dev-web", proto: "TCP", local: 3000, app: "Development server · TCP 3000" },
};

const DEFAULTS: Config = {
  host: "relay.example.com",
  user: "root",
  arch: "amd64",
  tunnel: "7000",
  range: "20000-20100",
  preset: "java",
  proto: "TCP",
  local: "25565",
  pub: "20000",
};
const STORE = "forward-it-setup";

document.documentElement.classList.add("js");

const config: Config = { ...DEFAULTS, ...load() };

function load(): Partial<Config> {
  try {
    const saved = JSON.parse(localStorage.getItem(STORE) ?? "{}") as Partial<Config>;
    const clean: Partial<Config> = {};
    for (const key of Object.keys(DEFAULTS) as (keyof Config)[]) {
      if (typeof saved[key] === "string") (clean as Record<string, string>)[key] = saved[key] as string;
    }
    return clean;
  } catch {
    return {};
  }
}

function save() {
  try { localStorage.setItem(STORE, JSON.stringify(config)); } catch { /* storage unavailable */ }
}

const port = (value: string) => /^\d{1,5}$/.test(value) && +value >= 1 && +value <= 65535;
const host = (value: string) => /^[a-z0-9.-]{1,253}$/i.test(value) || /^[0-9a-f:.]{2,45}$/i.test(value) && value.includes(":");
const range = (value: string) => {
  const match = /^(\d{1,5})-(\d{1,5})$/.exec(value);
  return match && port(match[1]) && port(match[2]) && +match[1] <= +match[2] ? [+match[1], +match[2]] as const : null;
};

function valid(key: keyof Config, value: string): boolean {
  if (key === "host") return host(value);
  if (key === "user") return /^[a-z_][a-z0-9_.-]{0,31}$/i.test(value);
  if (key === "tunnel" || key === "local" || key === "pub") return port(value);
  if (key === "range") return range(value) !== null;
  return true;
}

function derived(): Record<string, string> {
  const h = config.host.includes(":") ? `[${config.host}]` : config.host;
  const preset = config.preset === "custom" ? null : PRESETS[config.preset];
  return {
    host: config.host,
    scphost: h,
    user: config.user,
    arch: config.arch,
    tunnel: config.tunnel,
    range: config.range,
    rangeufw: config.range.replace("-", ":"),
    proto: config.proto,
    protol: config.proto.toLowerCase(),
    local: config.local,
    pub: config.pub,
    addr: `${h}:${config.pub}`,
    svc: preset ? preset.label : "your service",
    name: preset ? preset.name : "my-service",
    presetlabel: preset ? preset.app : "nothing (fill in the fields yourself)",
  };
}

function render(changed?: Set<string>) {
  const values = derived();
  for (const node of document.querySelectorAll<HTMLElement>("[data-v]")) {
    const key = node.dataset.v ?? "";
    const next = values[key];
    if (next === undefined || node.textContent === next) continue;
    node.textContent = next;
    if (changed?.has(key)) {
      node.classList.remove("flash");
      void node.offsetWidth;
      node.classList.add("flash");
    }
  }
  for (const input of document.querySelectorAll<HTMLInputElement | HTMLSelectElement>("[data-bind]")) {
    const key = input.dataset.bind as keyof Config;
    if (document.activeElement !== input && input.value !== config[key]) input.value = config[key];
  }
  for (const radio of document.querySelectorAll<HTMLInputElement>('input[name="hero-preset"]')) {
    radio.checked = radio.value === config.preset;
  }
  const udp = config.proto === "UDP";
  for (const node of document.querySelectorAll<HTMLElement>("[data-tcp-only]")) node.hidden = udp;
  for (const node of document.querySelectorAll<HTMLElement>("[data-udp-only]")) node.hidden = !udp;

  const warn = document.getElementById("config-warn");
  const bounds = range(config.range);
  if (warn) {
    warn.textContent = bounds && port(config.pub) && (+config.pub < bounds[0] || +config.pub > bounds[1])
      ? `Public port ${config.pub} is outside ${config.range}. The relay will reject it.`
      : config.pub === config.tunnel ? "The public port can't be the tunnel port." : "";
  }
}

function applyPreset(name: Preset) {
  config.preset = name;
  if (name !== "custom") {
    config.proto = PRESETS[name].proto;
    config.local = String(PRESETS[name].local);
  }
}

function set(key: keyof Config, value: string) {
  const before = derived();
  if (key === "preset") applyPreset(value as Preset);
  else (config as Record<string, string>)[key] = value;
  if ((key === "local" || key === "proto") && config.preset !== "custom") {
    const preset = PRESETS[config.preset];
    if (String(preset.local) !== config.local || preset.proto !== config.proto) config.preset = "custom";
  }
  if (key === "range") {
    const bounds = range(value);
    if (bounds && (+config.pub < bounds[0] || +config.pub > bounds[1])) config.pub = String(bounds[0]);
  }
  const after = derived();
  render(new Set(Object.keys(after).filter((k) => after[k] !== before[k])));
  save();
}

for (const input of document.querySelectorAll<HTMLInputElement | HTMLSelectElement>("[data-bind]")) {
  const key = input.dataset.bind as keyof Config;
  input.addEventListener(input instanceof HTMLSelectElement ? "change" : "input", () => {
    const value = input.value.trim();
    const ok = valid(key, value);
    input.setAttribute("aria-invalid", String(!ok));
    if (ok) set(key, value);
  });
  input.addEventListener("blur", () => {
    input.removeAttribute("aria-invalid");
    input.value = config[key];
  });
}

for (const radio of document.querySelectorAll<HTMLInputElement>('input[name="hero-preset"]')) {
  radio.addEventListener("change", () => { if (radio.checked) set("preset", radio.value); });
}

// Tabs
for (const tabs of document.querySelectorAll<HTMLElement>("[data-tabs]")) {
  const buttons = [...tabs.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
  const select = (target: HTMLButtonElement, focus = false) => {
    for (const button of buttons) {
      const on = button === target;
      button.setAttribute("aria-selected", String(on));
      button.tabIndex = on ? 0 : -1;
      const panel = document.getElementById(button.getAttribute("aria-controls") ?? "");
      if (panel) panel.hidden = !on;
    }
    if (focus) target.focus();
  };
  const matchHash = (): HTMLButtonElement | undefined => {
    const hash = window.location.hash.slice(1).toLowerCase();
    if (!hash) return undefined;
    for (const button of buttons) {
      if (button.dataset.hash === hash || (hash === "relay" && button.dataset.hash === "server")) return button;
      const panel = document.getElementById(button.getAttribute("aria-controls") ?? "");
      if (panel && (panel.id.toLowerCase() === hash || panel.querySelector(`#${CSS.escape(hash)}`))) return button;
    }
    return undefined;
  };
  buttons.forEach((button, index) => {
    button.addEventListener("click", () => select(button));
    button.addEventListener("keydown", (event) => {
      const step = event.key === "ArrowRight" ? 1 : event.key === "ArrowLeft" ? -1 : 0;
      if (!step) return;
      event.preventDefault();
      select(buttons[(index + step + buttons.length) % buttons.length], true);
    });
  });
  window.addEventListener("hashchange", () => {
    const matched = matchHash();
    if (matched) select(matched);
  });
  select(matchHash() ?? buttons[0]);
}

// Copy buttons
async function copy(button: HTMLButtonElement, text: string) {
  const label = button.textContent;
  try {
    await navigator.clipboard.writeText(text);
    button.textContent = "Copied";
    button.classList.add("done");
  } catch {
    button.textContent = "Select and copy";
  }
  window.setTimeout(() => {
    button.textContent = label;
    button.classList.remove("done");
  }, 1500);
}

if (navigator.clipboard) {
  for (const button of document.querySelectorAll<HTMLButtonElement>("[data-copy]")) {
    const code = button.closest(".d-cmd")?.querySelector("pre");
    if (!code) continue;
    button.hidden = false;
    button.setAttribute("aria-label", `Copy: ${button.previousElementSibling?.textContent ?? "commands"}`);
    button.addEventListener("click", () => copy(button, (code.textContent ?? "").trim() + "\n"));
  }
  for (const button of document.querySelectorAll<HTMLButtonElement>("[data-copy-value]")) {
    button.hidden = false;
    button.setAttribute("aria-label", "Copy the address to share");
    button.addEventListener("click", () => copy(button, derived()[button.dataset.copyValue ?? ""] ?? ""));
  }
}

// Highlight the current step in the guide's table of contents
const links = new Map<string, HTMLAnchorElement>();
for (const link of document.querySelectorAll<HTMLAnchorElement>(".d-toc a")) links.set(link.hash.slice(1), link);
if ("IntersectionObserver" in window && links.size) {
  const observer = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      if (!entry.isIntersecting) continue;
      for (const [id, link] of links) link.toggleAttribute("aria-current", id === entry.target.id);
      links.get(entry.target.id)?.setAttribute("aria-current", "true");
    }
  }, { rootMargin: "-20% 0px -70% 0px" });
  for (const id of links.keys()) {
    const step = document.getElementById(id);
    if (step) observer.observe(step);
  }
}

render();
