type ClerkClient = {
  load(): Promise<void>;
  session: { getToken(): Promise<string | null> } | null;
  mountUserButton(element: HTMLElement): void;
  mountSignIn(element: HTMLElement, options: Record<string, string>): void;
};

const publicKey = "pk_test_YWJvdmUtZ2VsZGluZy05NzQ5LmNsZXJrLmFjY291bnRzLmRldiQ";
let clerk: ClerkClient;

async function loadClerk(): Promise<ClerkClient> {
  const script = document.createElement("script");
  script.src = "https://above-gelding-9749.clerk.accounts.dev/npm/@clerk/clerk-js@5.128.3/dist/clerk.browser.js";
  script.crossOrigin = "anonymous";
  script.dataset.clerkPublishableKey = publicKey;
  await new Promise<void>((resolve, reject) => {
    script.addEventListener("load", () => resolve(), { once: true });
    script.addEventListener("error", () => reject(new Error("Could not reach Clerk sign-in.")), { once: true });
    document.head.append(script);
  });
  const client = (window as Window & { Clerk?: ClerkClient }).Clerk;
  if (!client) throw new Error("Could not load Clerk sign-in.");
  await client.load();
  return client;
}

type Relay = { id: string; name: string; host: string; port: number };

const signin = document.querySelector<HTMLElement>("#signin")!;
const relays = document.querySelector<HTMLElement>("#relays")!;
const message = document.querySelector<HTMLElement>("#message")!;
const form = document.querySelector<HTMLFormElement>("#add")!;

async function api(path: string, options: RequestInit = {}) {
  const token = await clerk.session?.getToken();
  if (!token) throw new Error("Your session expired. Sign in again.");
  const res = await fetch(path, {
    ...options,
    headers: { "Authorization": `Bearer ${token}`, "Content-Type": "application/json", ...options.headers },
  });
  const data = await res.json();
  if (!res.ok) throw new Error(data.error || "The request failed.");
  return data;
}

function action(label: string, run: () => Promise<void>) {
  const button = document.createElement("button");
  button.className = "button secondary";
  button.textContent = label;
  button.addEventListener("click", async () => {
    button.disabled = true;
    message.textContent = "";
    try { await run(); } catch (error) { message.textContent = (error as Error).message; }
    finally { button.disabled = false; }
  });
  return button;
}

function row(relay: Relay) {
  const item = document.createElement("li");
  const name = document.createElement("strong");
  name.textContent = relay.name;
  const address = document.createElement("code");
  address.textContent = `${relay.host.includes(":") ? `[${relay.host}]` : relay.host}:${relay.port}`;
  item.append(name, address, action("Copy", async () => {
    await navigator.clipboard.writeText(address.textContent!);
    message.textContent = "Relay address copied.";
  }), action("Remove", async () => {
    await api(`/api/relays/${relay.id}`, { method: "DELETE" });
    await refresh();
  }));
  return item;
}

async function refresh() {
  const data = await api("/api/relays") as { relays: Relay[] };
  document.querySelector("#list")!.replaceChildren(...data.relays.map(row));
  document.querySelector<HTMLElement>("#empty")!.hidden = data.relays.length > 0;
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const button = form.querySelector<HTMLButtonElement>("button")!;
  button.disabled = true;
  message.textContent = "";
  const fields = new FormData(form);
  try {
    await api("/api/relays", { method: "POST", body: JSON.stringify({
      name: fields.get("name"), host: fields.get("host"), port: Number(fields.get("port")),
    }) });
    form.reset();
    await refresh();
  } catch (error) {
    message.textContent = (error as Error).message;
  } finally {
    button.disabled = false;
  }
});

try {
  clerk = await loadClerk();
  signin.replaceChildren();
  if (clerk.session) {
    signin.hidden = true;
    relays.hidden = false;
    clerk.mountUserButton(document.querySelector<HTMLElement>("#account")!);
    await refresh();
  } else {
    clerk.mountSignIn(signin, { routing: "hash", forceRedirectUrl: "/", signUpForceRedirectUrl: "/" });
  }
} catch (error) {
  signin.replaceChildren();
  message.textContent = (error as Error).message || "Could not load Clerk sign-in.";
}
