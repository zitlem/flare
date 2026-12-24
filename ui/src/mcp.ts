// Carries out what an AI agent asks for, in this window, where the person can watch. The
// native side has already checked that AI control is on and that any file is allowed.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { t } from "./i18n.ts";
import { h } from "./dom";
import { AGENT_MENU, NOT_FOR_AGENTS } from "./mcp-menu.ts";

type Args = Record<string, any>;
export type Answer = { text: string; image?: string };

/** What the window lends to AI control. */
export type Window = {
  /** The tools, menu items and engine of the running app. */
  inspect: (image: boolean) => Promise<object>;
  command: (command: Args) => Promise<void>;
  pointer: (args: Args) => Promise<void>;
  menu: (id: string) => void;
  file: (args: Args) => Promise<string>;
  trace: (args: Args) => Promise<void>;
  summary: () => object;
};

const settle = () => new Promise((resolve) => setTimeout(resolve, 150));

/** Parts only the person may use, such as the switch for AI control. */
const OFF_LIMITS = "[data-no-agent]";

function scope(): ParentNode {
  const dialogs = document.querySelectorAll("dialog[open]");
  return dialogs.length ? dialogs[dialogs.length - 1] : document.querySelector(".popup") ?? document.body;
}

type Control = HTMLButtonElement | HTMLInputElement | HTMLSelectElement | HTMLTextAreaElement | HTMLElement;

function controls(): Control[] {
  const top = scope();
  if (top instanceof Element && top.closest(OFF_LIMITS)) return [];
  return [...top.querySelectorAll<HTMLElement>("button, input, select, textarea, summary")].filter(
    (e) => e.getClientRects().length > 0 && !e.closest(OFF_LIMITS) && !(e instanceof HTMLInputElement && e.type === "file"),
  );
}

export function nameOf(e: HTMLElement): string {
  const label = e.closest("label")?.querySelector("span")?.textContent ?? e.closest("label")?.textContent;
  return (e.getAttribute("aria-label") || label || e.title || e.getAttribute("placeholder") || e.textContent || e.dataset.command || e.id || "").trim().slice(0, 80);
}

function described(e: Control, ref: number) {
  const field = e instanceof HTMLInputElement || e instanceof HTMLSelectElement || e instanceof HTMLTextAreaElement;
  return {
    ref,
    label: nameOf(e),
    kind: e instanceof HTMLInputElement ? e.type : e.tagName.toLowerCase(),
    ...(field ? { value: e instanceof HTMLInputElement && e.type === "checkbox" ? e.checked : e.value } : {}),
    ...(e instanceof HTMLSelectElement ? { options: [...e.options].map((o) => o.value) } : {}),
    ...((e as HTMLButtonElement).disabled ? { disabled: true } : {}),
  };
}

function find(args: Args): Control {
  const found = controls()[Number(args.ref)];
  if (!found) throw new Error("there is no such control; list them again");
  if (args.label !== undefined && nameOf(found) !== args.label) {
    throw new Error(`control ${args.ref} is now “${nameOf(found)}”; list them again`);
  }
  return found;
}

async function ui(args: Args): Promise<string> {
  if (args.action === "list") return JSON.stringify(controls().map(described));
  const control = find(args);
  if (args.action === "click") {
    control.click();
  } else {
    if (control instanceof HTMLInputElement && control.type === "checkbox") {
      control.checked = args.value === true || args.value === "true";
    } else if (control instanceof HTMLInputElement || control instanceof HTMLSelectElement || control instanceof HTMLTextAreaElement) {
      control.value = String(args.value);
    } else {
      throw new Error("that control takes no value");
    }
    control.dispatchEvent(new Event("input", { bubbles: true }));
    control.dispatchEvent(new Event("change", { bubbles: true }));
  }
  await settle();
  return "done";
}

async function carryOut(app: Window, tool: string, args: Args): Promise<Answer> {
  const after = async () => {
    await settle();
    return { text: JSON.stringify(app.summary()) };
  };
  switch (tool) {
    case "inspect": {
      const { image, ...state } = (await app.inspect(args.image === true)) as { image?: string };
      return { text: JSON.stringify(state), image };
    }
    case "run_command":
      await app.command(args.command);
      return after();
    case "pointer":
      await app.pointer(args);
      return after();
    case "menu":
      if (!args.id) return { text: JSON.stringify({ items: AGENT_MENU, notForAgents: NOT_FOR_AGENTS }) };
      if (!AGENT_MENU.includes(args.id)) throw new Error(NOT_FOR_AGENTS[args.id] ?? "there is no such menu item");
      app.menu(args.id);
      return after();
    case "ui":
      return { text: await ui(args) };
    case "file":
      return { text: await app.file(args) };
    case "trace":
      await app.trace(args);
      return after();
    default:
      throw new Error(`there is no tool ${tool}`);
  }
}

let badge: HTMLElement | null = null;
let fading = 0;

/** A sign at the foot of the window while an agent is at work. */
function showConnected() {
  if (!badge) {
    badge = h("span", { id: "agent", textContent: t("AI connected") });
    document.querySelector("footer .spacer")?.after(badge);
  }
  badge.hidden = false;
  clearTimeout(fading);
  fading = window.setTimeout(() => (badge!.hidden = true), 60_000);
}

export function serveAgents(app: Window) {
  // One request at a time, in the order they came.
  let queue: Promise<unknown> = Promise.resolve();
  return listen<{ id: number; tool: string; args: Args | null }>("mcp", ({ payload: { id, tool, args } }) => {
    queue = queue.then(async () => {
      showConnected();
      let reply;
      try {
        reply = { ok: true, ...(await carryOut(app, tool, args ?? {})) };
      } catch (error) {
        reply = { ok: false, text: String(error) };
      }
      await invoke("mcp_reply", { id, reply });
    });
  });
}

/** The person's switch for AI control. Nothing in it can be reached by an agent. */
export async function aiControl() {
  type Shown = { enabled: boolean; folder: string | null; command: string };
  let now = await invoke<Shown>("mcp_settings");
  const state = h("p", { className: "message" });
  const command = h("textarea", { readOnly: true, rows: 8, className: "agent-command" });
  const toggle = h("button", { type: "button" });
  const folder = h("button", { type: "button", textContent: t("Choose folder…") });
  const dialog = h(
    "dialog",
    {},
    h(
      "form",
      { method: "dialog" },
      h("h3", {}, t("AI Control")),
      h("p", { className: "message" }, t("Let an AI agent draw in this window. It can open and save files only in the folder you choose.")),
      state,
      h("p", { className: "message" }, t("To connect your AI agent, add an MCP server with this setup:")),
      command,
      h("div", { className: "row end" }, folder, toggle, h("button", { className: "primary" }, t("Close"))),
    ),
  );
  dialog.dataset.noAgent = "";
  const show = () => {
    state.textContent = `${now.enabled ? t("AI control is on.") : t("AI control is off.")} ${t("Folder: {folder}", { folder: now.folder ?? t("none") })}`;
    toggle.textContent = now.enabled ? t("Turn off") : t("Turn on");
    command.value = now.command;
  };
  toggle.onclick = async () => {
    now = await invoke<Shown>("mcp_set_enabled", { on: !now.enabled });
    show();
  };
  folder.onclick = async () => {
    now = await invoke<Shown>("mcp_pick_folder");
    show();
  };
  show();
  dialog.addEventListener("close", () => dialog.remove());
  document.body.append(dialog);
  dialog.showModal();
}
