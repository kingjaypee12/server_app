import { defineStore } from "pinia";
import { markRaw, ref } from "vue";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { repositories } from "../services/repositories";
import { useNotifications } from "../composables/useNotifications";
import { toMessage } from "../services/tauri/commands";

export interface TerminalTab {
  key: number;
  title: string;
  /** The site this shell was opened for, if any. */
  domain?: string;
  /** The command typed in when the tab opened (a dev server), if any. */
  command?: string;
  /** Backend session id; set once the shell has started. */
  sessionId?: number;
  exited: boolean;
  /** xterm objects are big and mutable, so Vue must not wrap them in proxies. */
  term: Terminal;
  fit: FitAddon;
}

function themeFromCss() {
  const css = getComputedStyle(document.documentElement);
  const get = (name: string, fallback: string) => css.getPropertyValue(name).trim() || fallback;
  return {
    background: get("--color-app-bg", "#0b0d10"),
    foreground: get("--color-text-primary", "#e6e8eb"),
    cursor: get("--color-accent-lime", "#b6f24a"),
  };
}

/** Terminal tabs live in the store (not in the page) so shells keep running while you browse other pages. */
export const useTerminalsStore = defineStore("terminals", () => {
  const { notify } = useNotifications();
  const tabs = ref<TerminalTab[]>([]);
  const activeKey = ref<number | undefined>();
  let nextKey = 0;

  /** Open a shell (in the site's folder when `domain` is given), optionally typing `command` into it. */
  async function openTab(domain?: string, command?: string) {
    // One dev server per site: running it again just brings its tab forward.
    if (command) {
      const existing = tabs.value.find((t) => t.domain === domain && t.command === command && !t.exited);
      if (existing) {
        activeKey.value = existing.key;
        return;
      }
    }
    const term = new Terminal({
      fontFamily: "Cascadia Mono, Consolas, monospace",
      fontSize: 13,
      cursorBlink: true,
      scrollback: 5000,
      theme: themeFromCss(),
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    const key = ++nextKey;
    const title = command ? `${domain ?? "shell"} · dev` : (domain ?? "PowerShell");
    tabs.value.push({ key, title, domain, command, exited: false, term: markRaw(term), fit: markRaw(fit) });
    // Work with the reactive copy so `exited` / `sessionId` changes reach the UI.
    const reactiveTab = tabs.value[tabs.value.length - 1];
    activeKey.value = key;

    // The shell starts talking before the open call returns. Windows' console asks "where is the cursor?"
    // (ESC[6n) and waits for the answer, which xterm sends as input. So listen from the start and hold
    // that input until the session id is known; otherwise the shell waits forever and the tab stays blank.
    let id: number | undefined;
    let queued = "";
    let size: { cols: number; rows: number } | undefined;
    term.onData((data) => {
      if (reactiveTab.exited) return;
      if (id === undefined) queued += data;
      else void repositories.terminal.write(id, data);
    });
    term.onResize((s) => {
      if (reactiveTab.exited) return;
      if (id === undefined) size = s;
      else void repositories.terminal.resize(id, s.cols, s.rows).catch(() => {});
    });

    try {
      id = await repositories.terminal.open(domain, term.cols, term.rows, (e) => {
        if (e.kind === "data") term.write(e.text);
        else {
          reactiveTab.exited = true;
          term.write("\r\n\x1b[2m[process exited]\x1b[0m\r\n");
        }
      });
      reactiveTab.sessionId = id;
      if (queued) void repositories.terminal.write(id, queued);
      if (size) void repositories.terminal.resize(id, size.cols, size.rows).catch(() => {});
      // The shell holds typed input until it is ready, so the command runs as soon as the prompt appears.
      if (command) void repositories.terminal.write(id, `${command}\r`);
    } catch (e) {
      notify("error", `Could not start a terminal: ${toMessage(e)}`);
      removeTab(key);
    }
  }

  function removeTab(key: number) {
    const i = tabs.value.findIndex((t) => t.key === key);
    if (i < 0) return;
    const [tab] = tabs.value.splice(i, 1);
    if (tab.sessionId !== undefined) void repositories.terminal.close(tab.sessionId).catch(() => {});
    tab.term.dispose();
    if (activeKey.value === key) activeKey.value = tabs.value[Math.min(i, tabs.value.length - 1)]?.key;
  }

  return { tabs, activeKey, openTab, closeTab: removeTab };
});
