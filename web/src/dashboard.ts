type ClerkAppearance = {
  variables?: Record<string, string>;
  elements?: Record<string, Record<string, string>>;
};

type ClerkClient = {
  load(): Promise<void>;
  session: { getToken(): Promise<string | null> } | null;
  mountUserButton(element: HTMLElement, options?: { appearance?: ClerkAppearance }): void;
  mountSignIn(element: HTMLElement, options: {
    routing?: "hash" | "path" | "virtual";
    forceRedirectUrl?: string;
    signUpForceRedirectUrl?: string;
    appearance?: ClerkAppearance;
  }): void;
};

type Relay = { id: string; name: string; host: string; port: number };
type View = "overview" | "relays" | "downloads" | "guide";

const CLERK_PUBLISHABLE_KEY = "pk_test_YWJvdmUtZ2VsZGluZy05NzQ5LmNsZXJrLmFjY291bnRzLmRldiQ";
const CLERK_SCRIPT = "https://above-gelding-9749.clerk.accounts.dev/npm/@clerk/clerk-js@5.128.3/dist/clerk.browser.js";
const RELAYS_PATH = "/api/relays";
const VIEWS: readonly View[] = ["overview", "relays", "downloads", "guide"];

const clerkAppearance: ClerkAppearance = {
  variables: {
    colorPrimary: "#2f6b52",
    colorBackground: "#ffffff",
    colorText: "#17211c",
    colorTextSecondary: "#5b675f",
    colorInputBackground: "#f4f6f2",
    colorInputText: "#17211c",
    colorNeutral: "#17211c",
    colorDanger: "#a33a32",
    borderRadius: "0.5rem",
    fontFamily: '"Rethink Sans", system-ui, sans-serif',
  },
  elements: {
    card: { backgroundColor: "transparent", boxShadow: "none", padding: "0" },
    headerTitle: { color: "#17211c" },
    headerSubtitle: { color: "#5b675f" },
    dividerLine: { backgroundColor: "#d3dad3" },
    dividerText: { color: "#5b675f" },
    formFieldLabel: { color: "#35423a" },
    formFieldInput: { backgroundColor: "#f4f6f2", borderColor: "#b9c6bc", color: "#17211c" },
    formButtonPrimary: { backgroundColor: "#2f6b52", color: "#ffffff" },
    socialButtonsBlockButton: { borderColor: "#b9c6bc", color: "#17211c" },
    footerActionLink: { color: "#2f6b52" },
    userButtonPopoverCard: { backgroundColor: "#ffffff", border: "1px solid #d3dad3" },
    userButtonPopoverActionButtonText: { color: "#17211c" },
  },
};

const params = new URLSearchParams(location.search);
const requestedView = params.get("view");
const view: View = VIEWS.includes(requestedView as View) ? requestedView as View : "overview";
const openNewRelay = params.get("new") === "1";

function byId<T extends HTMLElement>(id: string): T {
  const element = document.getElementById(id);
  if (!element) throw new Error(`Dashboard is missing #${id}.`);
  return element as T;
}

const ui = {
  signIn: byId<HTMLElement>("signin"),
  signinPanel: byId<HTMLElement>("signin-panel"),
  library: byId<HTMLElement>("relay-library"),
  message: byId<HTMLElement>("message"),
  summary: byId<HTMLElement>("relay-summary"),
  count: byId<HTMLElement>("overview-relays"),
  overviewPanel: byId<HTMLElement>("overview-relays-panel"),
  nextStep: byId<HTMLElement>("next-step"),
  nextTitle: byId<HTMLElement>("next-step-title"),
  nextText: byId<HTMLElement>("next-step-text"),
  nextAction: byId<HTMLAnchorElement>("next-step-action"),
  overviewList: byId<HTMLElement>("overview-list"),
  search: byId<HTMLInputElement>("search"),
  libraryTools: byId<HTMLElement>("library-tools"),
  list: byId<HTMLElement>("list"),
  empty: byId<HTMLElement>("empty"),
  newRelay: byId<HTMLButtonElement>("new-relay"),
  firstRelay: byId<HTMLButtonElement>("first-relay"),
  signInLink: byId<HTMLElement>("sign-in-link"),
  account: byId<HTMLElement>("account"),
  form: byId<HTMLFormElement>("edit-form"),
  saveButton: byId<HTMLButtonElement>("save-relay"),
  editDialog: byId<HTMLDialogElement>("edit-dialog"),
  editHeading: byId<HTMLElement>("edit-heading"),
  editError: byId<HTMLElement>("edit-error"),
  removeDialog: byId<HTMLDialogElement>("remove-dialog"),
  removeName: byId<HTMLElement>("remove-name"),
  removeError: byId<HTMLElement>("remove-error"),
  confirmRemove: byId<HTMLButtonElement>("confirm-remove"),
};

const state = {
  relays: [] as Relay[],
  filter: params.get("q") ?? "",
  editing: null as Relay | null,
  removing: null as Relay | null,
};

const auth = {
  client: null as ClerkClient | null,

  async load(): Promise<ClerkClient> {
    const script = document.createElement("script");
    script.src = CLERK_SCRIPT;
    script.crossOrigin = "anonymous";
    script.dataset.clerkPublishableKey = CLERK_PUBLISHABLE_KEY;
    await new Promise<void>((resolve, reject) => {
      script.addEventListener("load", () => resolve(), { once: true });
      script.addEventListener("error", () => reject(new Error("Could not reach Clerk sign-in.")), { once: true });
      document.head.append(script);
    });
    const client = (window as Window & { Clerk?: ClerkClient }).Clerk;
    if (!client) throw new Error("Could not load Clerk sign-in.");
    await client.load();
    this.client = client;
    return client;
  },

  async token(): Promise<string> {
    const token = await this.client?.session?.getToken();
    if (!token) throw new Error("Your session expired. Reload to sign in again.");
    return token;
  },
};

async function api<T>(path: string, options: RequestInit = {}): Promise<T> {
  const headers = new Headers(options.headers);
  headers.set("Authorization", `Bearer ${await auth.token()}`);
  if (options.body) headers.set("Content-Type", "application/json");
  const response = await fetch(path, { ...options, headers });
  const data = await response.json().catch(() => ({})) as { error?: string };
  if (!response.ok) throw new Error(data.error || "The relay request failed.");
  return data as T;
}

function errorMessage(error: unknown, fallback: string): string {
  return error instanceof Error && error.message ? error.message : fallback;
}

function setMessage(text: string, tone: "info" | "error" | "quiet" = "info") {
  ui.message.textContent = text;
  ui.message.classList.toggle("sr-only", tone === "quiet");
  if (text) ui.message.dataset.tone = tone;
  else delete ui.message.dataset.tone;
}

function setQueryParam(key: string, value: string) {
  const url = new URL(location.href);
  if (value) url.searchParams.set(key, value);
  else url.searchParams.delete(key);
  history.replaceState(null, "", url);
}

function endpoint(relay: Relay): string {
  return `${relay.host.includes(":") ? `[${relay.host}]` : relay.host}:${relay.port}`;
}

function countLabel(count: number): string {
  return count === 1 ? "1 saved relay" : `${count} saved relays`;
}

function visibleRelays(): Relay[] {
  const term = state.filter.trim().toLowerCase();
  if (!term) return state.relays;
  return state.relays.filter((relay) => `${relay.name} ${endpoint(relay)}`.toLowerCase().includes(term));
}

async function copyText(text: string) {
  if (!navigator.clipboard) throw new Error("Copy is not available in this browser. Select the address and copy it manually.");
  await navigator.clipboard.writeText(text);
}

function action(
  label: string,
  run: () => void | Promise<void>,
  className = "button secondary",
  accessibleName?: string,
): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = className;
  button.textContent = label;
  if (accessibleName) button.setAttribute("aria-label", accessibleName);
  button.addEventListener("click", async () => {
    setMessage("");
    try {
      await run();
    } catch (error) {
      setMessage(errorMessage(error, "The relay action failed."), "error");
    }
  });
  return button;
}

function copyButton(relay: Relay, label = "Copy address", className = "button secondary compact"): HTMLButtonElement {
  const button = document.createElement("button");
  let reset: number | undefined;
  const address = endpoint(relay);
  button.type = "button";
  button.className = className;
  button.textContent = label;
  button.setAttribute("aria-label", `Copy ${address}`);
  button.addEventListener("click", async () => {
    setMessage("");
    try {
      await copyText(address);
      setMessage(`Copied ${address}.`, "quiet");
      window.clearTimeout(reset);
      button.textContent = "Copied";
      button.setAttribute("aria-label", `Copied ${address}`);
      reset = window.setTimeout(() => {
        button.textContent = label;
        button.setAttribute("aria-label", `Copy ${address}`);
      }, 1600);
    } catch (error) {
      setMessage(errorMessage(error, "The relay action failed."), "error");
      window.clearTimeout(reset);
      button.textContent = "Copy failed";
      button.setAttribute("aria-label", `Copy failed for ${address}`);
      reset = window.setTimeout(() => {
        button.textContent = label;
        button.setAttribute("aria-label", `Copy ${address}`);
      }, 1600);
    }
  });
  return button;
}

function relayRow(relay: Relay): HTMLElement {
  const article = document.createElement("article");
  article.className = "saved-relay";

  const details = document.createElement("div");
  const name = document.createElement("h2");
  name.textContent = relay.name;
  const address = document.createElement("p");
  address.className = "relay-address";
  address.textContent = endpoint(relay);
  details.append(name, address);

  const actions = document.createElement("div");
  actions.className = "actions";
  actions.append(
    copyButton(relay),
    action("Edit", () => openEditor(relay), "button quiet compact", `Edit ${relay.name}`),
    action("Remove", () => openRemoval(relay), "button quiet compact danger-text", `Remove ${relay.name}`),
  );

  article.append(details, actions);
  return article;
}

function overviewRow(relay: Relay): HTMLElement {
  const row = document.createElement("div");
  row.className = "overview-relay";
  const details = document.createElement("div");
  const name = document.createElement("span");
  name.className = "overview-relay-name";
  name.textContent = relay.name;
  const address = document.createElement("span");
  address.className = "overview-relay-address";
  address.textContent = endpoint(relay);
  details.append(name, address);
  row.append(details, copyButton(relay, "Copy", "button secondary compact"));
  return row;
}

function addOverviewNote(text: string) {
  const note = document.createElement("p");
  note.className = "small muted";
  note.textContent = text;
  ui.overviewList.append(note);
}

function setNextStep(title: string, text: string, href: string, label: string) {
  ui.nextTitle.textContent = title;
  ui.nextText.textContent = text;
  ui.nextAction.href = href;
  ui.nextAction.textContent = label;
}

function renderOverview() {
  ui.overviewList.replaceChildren();
  const signedIn = Boolean(auth.client?.session);

  if (!signedIn) {
    ui.overviewPanel.hidden = true;
    ui.nextStep.hidden = false;
    setNextStep(
      "Sign in to save your relays",
      "Your account keeps relay names and addresses available across devices. Pairing files stay in the desktop app.",
      "/?view=relays",
      "Sign in",
    );
    return;
  }

  const total = state.relays.length;
  ui.count.textContent = countLabel(total);
  if (total === 0) {
    ui.overviewPanel.hidden = true;
    ui.nextStep.hidden = false;
    setNextStep(
      "Add your first relay",
      "Save the hostname and tunnel port of the VPS you use. You can copy the address here whenever you need it.",
      "/?view=relays&new=1",
      "Add a relay",
    );
    return;
  }

  ui.nextStep.hidden = true;
  ui.overviewPanel.hidden = false;
  for (const relay of state.relays.slice(0, 3)) ui.overviewList.append(overviewRow(relay));
  if (total > 3) addOverviewNote(`And ${total - 3} more in saved relays.`);
}

function renderRelays() {
  const total = state.relays.length;
  const all = countLabel(total);
  const visible = visibleRelays();
  ui.list.replaceChildren(...visible.map(relayRow));
  ui.libraryTools.hidden = total === 0;
  ui.empty.hidden = total > 0;
  ui.summary.textContent = total === 0 ? "" : state.filter.trim() ? `${visible.length} of ${all}` : all;
  if (total > 0 && visible.length === 0) {
    const note = document.createElement("p");
    note.className = "small muted";
    note.textContent = "No saved relays match your search.";
    ui.list.append(note);
  }
}

function render() {
  renderRelays();
  renderOverview();
}

async function refreshRelays() {
  const data = await api<{ relays: Relay[] }>(RELAYS_PATH);
  state.relays = data.relays;
  render();
}

function openEditor(relay: Relay | null = null) {
  state.editing = relay;
  ui.editError.textContent = "";
  ui.form.reset();
  ui.editHeading.textContent = relay ? "Edit relay" : "Add a relay";
  if (relay) {
    for (const key of ["name", "host", "port"] as const) {
      const field = ui.form.elements.namedItem(key) as HTMLInputElement | null;
      if (field) field.value = String(relay[key]);
    }
  }
  ui.editDialog.showModal();
}

function openRemoval(relay: Relay) {
  state.removing = relay;
  ui.removeError.textContent = "";
  ui.removeName.textContent = `${relay.name} will be removed from your saved relays.`;
  ui.removeDialog.showModal();
}

function setBusy(dialog: HTMLDialogElement, active: boolean) {
  dialog.setAttribute("aria-busy", String(active));
  for (const control of dialog.querySelectorAll<HTMLButtonElement | HTMLInputElement>("button, input")) {
    control.disabled = active;
  }
}

async function afterWrite(confirmation: string) {
  setMessage(confirmation);
  try {
    await refreshRelays();
  } catch {
    setMessage(`${confirmation} Reload to refresh the list.`, "error");
  }
}

function focusPrimaryAction() {
  (state.relays.length === 0 ? ui.firstRelay : ui.newRelay).focus();
}

function mountSignIn(clerk: ClerkClient) {
  const destination = new URL("/?view=relays", location.origin);
  if (state.filter) destination.searchParams.set("q", state.filter);
  if (openNewRelay) destination.searchParams.set("new", "1");
  clerk.mountSignIn(ui.signIn, {
    routing: "hash",
    forceRedirectUrl: destination.toString(),
    signUpForceRedirectUrl: destination.toString(),
    appearance: clerkAppearance,
  });
}

function showView() {
  for (const section of document.querySelectorAll<HTMLElement>("[data-view]")) {
    section.hidden = section.dataset.view !== view;
  }
  ui.signInLink.hidden = view === "relays";
  document.querySelector(`[data-nav="${view}"]`)?.setAttribute("aria-current", "page");
}

function wireEvents() {
  for (const button of document.querySelectorAll<HTMLButtonElement>("[data-copy-command]")) {
    const command = document.getElementById(button.dataset.copyCommand ?? "");
    if (!navigator.clipboard || !command) continue;
    button.hidden = false;
    let reset: number | undefined;
    button.addEventListener("click", async () => {
      try {
        await copyText(command.textContent ?? "");
        button.textContent = "Copied";
        setMessage("Commands copied.", "quiet");
      } catch {
        button.textContent = "Copy failed";
        setMessage("Copy failed. Select the commands and copy them manually.", "quiet");
      }
      window.clearTimeout(reset);
      reset = window.setTimeout(() => { button.textContent = "Copy commands"; }, 1600);
    });
  }

  ui.search.value = state.filter;
  ui.search.addEventListener("input", () => {
    state.filter = ui.search.value;
    setQueryParam("q", state.filter.trim() ? state.filter : "");
    render();
  });

  ui.newRelay.addEventListener("click", () => openEditor());
  ui.firstRelay.addEventListener("click", () => openEditor());

  for (const dialog of [ui.editDialog, ui.removeDialog]) {
    dialog.querySelector("[data-close]")?.addEventListener("click", () => dialog.close());
    dialog.addEventListener("cancel", (event) => {
      if (dialog.getAttribute("aria-busy") === "true") event.preventDefault();
    });
  }

  ui.form.addEventListener("submit", async (event) => {
    event.preventDefault();
    const fields = new FormData(ui.form);
    const editing = state.editing;
    ui.editError.textContent = "";
    setBusy(ui.editDialog, true);
    ui.saveButton.textContent = "Saving…";
    try {
      await api(editing ? `${RELAYS_PATH}/${editing.id}` : RELAYS_PATH, {
        method: editing ? "PUT" : "POST",
        body: JSON.stringify({
          name: fields.get("name"),
          host: fields.get("host"),
          port: Number(fields.get("port")),
        }),
      });
      await afterWrite("Relay saved.");
      ui.editDialog.close();
      focusPrimaryAction();
    } catch (error) {
      ui.editError.textContent = errorMessage(error, "Could not save the relay.");
    } finally {
      setBusy(ui.editDialog, false);
      ui.saveButton.textContent = "Save relay";
    }
  });

  ui.confirmRemove.addEventListener("click", async () => {
    if (!state.removing) return;
    const removing = state.removing;
    ui.removeError.textContent = "";
    setBusy(ui.removeDialog, true);
    ui.confirmRemove.textContent = "Removing…";
    try {
      await api(`${RELAYS_PATH}/${removing.id}`, { method: "DELETE" });
      await afterWrite("Relay removed.");
      ui.removeDialog.close();
      focusPrimaryAction();
    } catch (error) {
      ui.removeError.textContent = errorMessage(error, "Could not remove the relay.");
    } finally {
      setBusy(ui.removeDialog, false);
      ui.confirmRemove.textContent = "Remove relay";
    }
  });
}

async function boot() {
  try {
    const clerk = await auth.load();
    ui.signIn.replaceChildren();
    if (!clerk.session) {
      renderOverview();
      if (view === "relays") mountSignIn(clerk);
      if (view === "overview") ui.signInLink.hidden = true;
      return;
    }

    ui.signIn.hidden = true;
    ui.signinPanel.hidden = true;
    ui.library.hidden = false;
    ui.signInLink.hidden = true;
    ui.nextStep.hidden = true;
    ui.overviewPanel.hidden = false;
    clerk.mountUserButton(ui.account, { appearance: clerkAppearance });

    if (view === "overview" || view === "relays") {
      ui.count.textContent = "Loading saved relays…";
      ui.summary.textContent = "Loading saved relays…";
      await refreshRelays();
      if (view === "relays" && openNewRelay) {
        setQueryParam("new", "");
        openEditor();
      }
    }
  } catch (error) {
    const reason = errorMessage(error, "Could not load the account.");
    if (view === "relays") {
      ui.signIn.replaceChildren();
      ui.summary.textContent = "";
      setMessage(reason, "error");
      if (!auth.client?.session) {
        const retry = document.createElement("a");
        retry.className = "button secondary";
        retry.href = "/?view=relays";
        retry.textContent = "Retry sign-in";
        ui.signIn.append(retry);
      }
    } else if (view === "overview") {
      ui.count.textContent = reason;
      ui.nextStep.hidden = false;
      ui.overviewPanel.hidden = true;
      setNextStep("Relays are unavailable", reason, "/?view=overview", "Try again");
    }
  }
}

showView();
wireEvents();
await boot();
