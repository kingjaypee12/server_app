import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { repositories } from "../services/repositories";
import type { AgentAction, AgentStep, ChatMessage } from "../services/repositories/types";
import { toMessage } from "../services/tauri/commands";
import router from "../router";
import { devCommandLine } from "../utils/devServer";
import { useAiStore } from "./ai";
import { useServicesStore } from "./services";
import { useSitesStore } from "./sites";
import { useTerminalsStore } from "./terminals";

const MODEL_KEY = "serverapp.diagnose.model";
/** Turns sent to the model. Small models lose track of long chats, and every answer re-reads the logs anyway. */
const RECENT_TURNS = 7;

/** A proposed fix and where it stands. Only `pending` ones can be applied. */
export type ProposedFix = AgentAction & {
  state: "pending" | "applying" | "done" | "failed" | "dismissed";
  /** What happened: the backup file's path, or why it failed. */
  message?: string;
};

export interface DiagnoseEntry {
  role: "user" | "assistant";
  content: string;
  /** Set on assistant replies that failed, so the UI can style them as errors. */
  error?: boolean;
  /** What the assistant looked at, shown under its answer so the user can check it. */
  steps?: AgentStep[];
  /** Fixes proposed with this answer, each waiting for the user's click. */
  actions?: ProposedFix[];
}

/**
 * The troubleshooting assistant: a side panel any page can open, pre-loaded with a question about
 * what the user is looking at. It can only read (see diagnostics.rs); it never changes anything.
 */
export const useDiagnoseStore = defineStore("diagnose", () => {
  const ai = useAiStore();
  const services = useServicesStore();
  const sites = useSitesStore();
  const terminals = useTerminalsStore();

  const open = ref(false);
  const chat = ref<DiagnoseEntry[]>([]);
  const thinking = ref(false);
  /** A reply arrived while the window was minimized. */
  const unread = ref(false);
  const model = ref(localStorage.getItem(MODEL_KEY) ?? "");
  watch(model, (m) => {
    try {
      localStorage.setItem(MODEL_KEY, m);
    } catch {
      /* ignore */
    }
  });

  const ollamaRunning = computed(() => services.byId("ollama")?.status === "running");

  // The model list comes from Ollama; keep the saved choice only if it still exists.
  watch(
    () => ai.models,
    (models) => {
      if (models.length && !models.some((m) => m.name === model.value)) model.value = models[0].name;
    },
    { immediate: true },
  );
  watch(ollamaRunning, (running) => { if (running) void ai.load(); }, { immediate: true });

  const ready = computed(() => ollamaRunning.value && ai.models.length > 0 && model.value !== "");

  /** Send `question` with the last few turns. Resolves once the reply has been added. */
  async function ask(question: string) {
    const text = question.trim();
    if (!text || !ready.value || thinking.value) return;
    chat.value.push({ role: "user", content: text });
    thinking.value = true;
    try {
      const recent: ChatMessage[] = chat.value
        .filter((m) => !m.error)
        .slice(-RECENT_TURNS)
        .map((m) => ({ role: m.role, content: m.content }));
      const r = await repositories.ai.diagnoseChat(model.value, recent);
      const actions = (r.actions ?? []).map((a): ProposedFix => ({ ...a, state: "pending" }));
      chat.value.push({ role: "assistant", content: r.content.trim() || "(the model sent an empty reply)", steps: r.steps, actions });
      if (!open.value) unread.value = true;
    } catch (e) {
      chat.value.push({ role: "assistant", content: toMessage(e), error: true });
      if (!open.value) unread.value = true;
    } finally {
      thinking.value = false;
    }
  }

  /** Short name of a fix for buttons and the follow-up message: "Start PHP 8.4", "Edit .env". */
  function fixTitle(a: AgentAction): string {
    if (a.kind === "start_dev_server") return `Run the dev server for ${a.domain}`;
    if (a.kind === "edit_file") return `Edit ${a.path.split(/[\\/]/).pop() ?? a.path}`;
    return `${a.kind === "start_service" ? "Start" : "Restart"} ${a.name}`;
  }

  /**
   * Carry out one proposed fix after the user clicked Apply. Services go through the services store (so the
   * rest of the app updates); file edits go to the backend, which checks them again and keeps a backup.
   * Once every fix of an answer is settled and at least one worked, the assistant is asked to check again.
   */
  async function apply(entry: DiagnoseEntry, fix: ProposedFix) {
    if (fix.state !== "pending") return;
    fix.state = "applying";
    try {
      if (fix.kind === "start_dev_server") {
        const site = sites.sites.find((x) => x.domain === fix.domain);
        if (!site?.rootPath) throw new Error(`${fix.domain} has no project folder to run its dev server in`);
        // The same thing the Run button on the Sites page does: a Terminal tab in the project folder.
        await terminals.openTab(site.domain, devCommandLine(site));
        void router.push("/terminal");
        fix.message = "Started in a Terminal tab.";
        fix.state = "done";
      } else if (fix.kind === "edit_file") {
        const backup = await repositories.ai.applyFileEdit(fix.path, fix.find, fix.replace);
        fix.message = backup;
        fix.state = "done";
      } else {
        const ok = fix.kind === "start_service" ? await services.start(fix.id) : await services.restart(fix.id);
        fix.state = ok ? "done" : "failed";
        if (!ok) fix.message = services.byId(fix.id)?.message ?? "It did not start. Open its logs on the Services page.";
      }
    } catch (e) {
      fix.state = "failed";
      fix.message = toMessage(e);
    }
    await recheckIfSettled(entry);
  }

  function dismiss(entry: DiagnoseEntry, fix: ProposedFix) {
    if (fix.state !== "pending") return;
    fix.state = "dismissed";
    void recheckIfSettled(entry);
  }

  async function recheckIfSettled(entry: DiagnoseEntry) {
    const fixes = entry.actions ?? [];
    if (fixes.some((f) => f.state === "pending" || f.state === "applying")) return;
    const done = fixes.filter((f) => f.state === "done");
    if (done.length === 0) return;
    // A dev server needs a few seconds to start listening before a check can see it.
    if (done.some((f) => f.kind === "start_dev_server")) await new Promise((r) => setTimeout(r, 6000));
    await ask(`I applied: ${done.map(fixTitle).join(", ")}. Check again whether the problem is fixed.`);
  }

  /** Open the panel and, when there is a question, ask it straight away. */
  function openWith(question?: string) {
    open.value = true;
    unread.value = false;
    if (question) void ask(question);
  }

  function toggle() {
    open.value = !open.value;
    if (open.value) unread.value = false;
  }

  function close() {
    open.value = false;
  }

  function clear() {
    if (!thinking.value) chat.value = [];
  }

  return { open, chat, thinking, unread, model, ready, ollamaRunning, ask, apply, dismiss, fixTitle, openWith, toggle, close, clear };
});
