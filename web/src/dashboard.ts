type ClerkClient = {
  load(): Promise<void>;
  session: { getToken(): Promise<string | null> } | null;
  mountUserButton(element: HTMLElement): void;
  mountSignIn(element: HTMLElement, options: Record<string, string>): void;
};

type Relay = { id: string; name: string; host: string; port: number };

const publicKey = "pk_test_YWJvdmUtZ2VsZGluZy05NzQ5LmNsZXJrLmFjY291bnRzLmRldiQ";
const query = new URLSearchParams(location.search);
const requestedView = query.get("view") ?? "overview";
const view = ["overview", "relays", "downloads", "guide"].includes(requestedView) ? requestedView : "overview";
for (const section of document.querySelectorAll<HTMLElement>("[data-view]")) {
  section.hidden = section.dataset.view !== view;
}
document.querySelector(`[data-nav="${view}"]`)?.setAttribute("aria-current", "page");

const signin = document.querySelector<HTMLElement>("#signin")!;
const library = document.querySelector<HTMLElement>("#relay-library")!;
const message = document.querySelector<HTMLElement>("#message")!;
const summary = document.querySelector<HTMLElement>("#relay-summary")!;
const search = document.querySelector<HTMLInputElement>("#search")!;
const form = document.querySelector<HTMLFormElement>("#edit-form")!;
const editDialog = document.querySelector<HTMLDialogElement>("#edit-dialog")!;
const removeDialog = document.querySelector<HTMLDialogElement>("#remove-dialog")!;
const editError = document.querySelector<HTMLElement>("#edit-error")!;
const removeError = document.querySelector<HTMLElement>("#remove-error")!;
const countLabel = document.querySelector<HTMLElement>("#overview-relays")!;
let clerk: ClerkClient | undefined;
let saved: Relay[] = [];
let editing: Relay | undefined;
let removing: Relay | undefined;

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

async function api<T>(path: string, options: RequestInit = {}): Promise<T> {
  const token = await clerk?.session?.getToken();
  if (!token) throw new Error("Your session expired. Reload to sign in again.");
  const headers = new Headers(options.headers);
  headers.set("Authorization", `Bearer ${token}`);
  if (options.body) headers.set("Content-Type", "application/json");
  const res = await fetch(path, { ...options, headers });
  const data = await res.json();
  if (!res.ok) throw new Error(data.error || "The relay request failed.");
  return data;
}

function action(label: string, run: () => void | Promise<void>) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "button secondary";
  button.textContent = label;
  button.addEventListener("click", async () => {
    message.textContent = "";
    try { await run(); } catch (error) { message.textContent = (error as Error).message; }
  });
  return button;
}

function endpoint(relay: Relay) {
  return `${relay.host.includes(":") ? `[${relay.host}]` : relay.host}:${relay.port}`;
}

function row(relay: Relay) {
  const article = document.createElement("article");
  article.className = "saved-relay";
  const details = document.createElement("div");
  const name = document.createElement("h2");
  name.textContent = relay.name;
  const address = document.createElement("p");
  address.textContent = endpoint(relay);
  address.className = "relay-address";
  details.append(name, address);
  const actions = document.createElement("div");
  actions.className = "actions";
  actions.append(
    action("Copy address", async () => {
      await navigator.clipboard.writeText(endpoint(relay));
      message.textContent = `Copied ${endpoint(relay)}.`;
    }),
    action("Edit", () => openEditor(relay)),
    action("Remove", () => {
      removing = relay;
      removeError.textContent = "";
      document.querySelector("#remove-name")!.textContent = `${relay.name} will be removed from this library.`;
      removeDialog.showModal();
    }),
  );
  article.append(details, actions);
  return article;
}

function render() {
  const count = saved.length;
  const all = count === 1 ? "1 saved relay" : `${count} saved relays`;
  countLabel.textContent = all;
  const term = search.value.trim().toLowerCase();
  const visible = saved.filter((relay) => `${relay.name} ${endpoint(relay)}`.toLowerCase().includes(term));
  document.querySelector("#list")!.replaceChildren(...visible.map(row));
  document.querySelector<HTMLElement>("#empty")!.hidden = count > 0;
  summary.textContent = count === 0 ? "" : term ? `${visible.length} of ${all}` : all;
  if (count > 0 && !visible.length) {
    const note = document.createElement("p");
    note.className = "small muted";
    note.textContent = "No saved relays match your search.";
    document.querySelector("#list")!.append(note);
  }
}

async function refresh() {
  const data = await api<{ relays: Relay[] }>("/api/relays");
  saved = data.relays;
  render();
}

function openEditor(relay?: Relay) {
  editing = relay;
  editError.textContent = "";
  form.reset();
  document.querySelector("#edit-heading")!.textContent = relay ? "Edit relay" : "Add a relay";
  if (relay) {
    for (const key of ["name", "host", "port"] as const) {
      (form.elements.namedItem(key) as HTMLInputElement).value = String(relay[key]);
    }
  }
  editDialog.showModal();
}

function busy(dialog: HTMLDialogElement, active: boolean) {
  dialog.setAttribute("aria-busy", String(active));
  for (const control of dialog.querySelectorAll<HTMLInputElement | HTMLButtonElement>("button, input")) {
    control.disabled = active;
  }
}

async function afterWrite(confirmation: string) {
  message.textContent = confirmation;
  try { await refresh(); } catch { message.textContent = `${confirmation} Reload to refresh the list.`; }
}

search.value = query.get("q") ?? "";
search.addEventListener("input", () => {
  if (search.value) query.set("q", search.value);
  else query.delete("q");
  const url = new URL(location.href);
  url.search = query.toString();
  history.replaceState(null, "", url);
  render();
});
document.querySelector("#new-relay")!.addEventListener("click", () => openEditor());
document.querySelector("#first-relay")!.addEventListener("click", () => openEditor());
for (const dialog of [editDialog, removeDialog]) {
  dialog.querySelector("[data-close]")!.addEventListener("click", () => dialog.close());
  dialog.addEventListener("cancel", (event) => {
    if (dialog.getAttribute("aria-busy") === "true") event.preventDefault();
  });
}

form.addEventListener("submit", async (event) => {
  event.preventDefault();
  const fields = new FormData(form);
  const button = form.querySelector<HTMLButtonElement>("[type=submit]")!;
  editError.textContent = "";
  busy(editDialog, true);
  button.textContent = "Saving…";
  try {
    await api(editing ? `/api/relays/${editing.id}` : "/api/relays", {
      method: editing ? "PUT" : "POST",
      body: JSON.stringify({
        name: fields.get("name"), host: fields.get("host"), port: Number(fields.get("port")),
      }),
    });
    await afterWrite("Relay saved.");
    editDialog.close();
    document.querySelector<HTMLButtonElement>("#new-relay")!.focus();
  } catch (error) {
    editError.textContent = (error as Error).message;
  } finally {
    busy(editDialog, false);
    button.textContent = "Save relay";
  }
});

const removeButton = document.querySelector<HTMLButtonElement>("#confirm-remove")!;
removeButton.addEventListener("click", async () => {
  if (!removing) return;
  busy(removeDialog, true);
  removeError.textContent = "";
  removeButton.textContent = "Removing…";
  try {
    await api(`/api/relays/${removing.id}`, { method: "DELETE" });
    await afterWrite("Relay removed.");
    removeDialog.close();
    document.querySelector<HTMLButtonElement>("#new-relay")!.focus();
  } catch (error) {
    removeError.textContent = (error as Error).message;
  } finally {
    busy(removeDialog, false);
    removeButton.textContent = "Remove relay";
  }
});

try {
  clerk = await loadClerk();
  signin.replaceChildren();
  if (clerk.session) {
    signin.hidden = true;
    library.hidden = false;
    document.querySelector<HTMLElement>("#sign-in-link")!.hidden = true;
    clerk.mountUserButton(document.querySelector<HTMLElement>("#account")!);
    if (view === "overview" || view === "relays") {
      summary.textContent = "Loading saved relays…";
      await refresh();
    }
  } else if (view === "relays") {
    const destination = "/?view=relays";
    clerk.mountSignIn(signin, { routing: "hash", forceRedirectUrl: destination, signUpForceRedirectUrl: destination });
  }
} catch (error) {
  const reason = (error as Error).message || "Could not load the account.";
  if (view === "relays") {
    signin.replaceChildren();
    summary.textContent = "";
    message.textContent = reason;
    if (!clerk?.session) {
      const retry = document.createElement("a");
      retry.className = "button secondary";
      retry.href = "/?view=relays";
      retry.textContent = "Retry sign-in";
      signin.append(retry);
    }
  } else if (view === "overview") {
    countLabel.textContent = reason;
  }
}
