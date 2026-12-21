import { defineStore } from "pinia";
import { ref, watch } from "vue";
import { commands, toMessage } from "../services/tauri/commands";
import { useActivityStore } from "./activity";
import { DEFAULT_PROMPTS } from "./teamPrompts";

const KEY = "serverapp.agents";
const MAX_ROUNDS = 12;
const MAX_OUT = 6000;

export type Provider = "ollama" | "openrouter";
export interface ModelRef {
  provider: Provider;
  model: string;
}
export type Tool = "list_dir" | "read_file" | "write_file" | "run_cmd" | "http_probe";
export type AgentId = string;
export const ALL_TOOLS: { id: Tool; label: string; hint: string }[] = [
  { id: "list_dir", label: "List folders", hint: "See what files exist" },
  { id: "read_file", label: "Read files", hint: "Open files in the project" },
  { id: "write_file", label: "Write files", hint: "Create or change files (asks first)" },
  { id: "run_cmd", label: "Run commands", hint: "Run shell commands (always asks first)" },
  { id: "http_probe", label: "Probe localhost", hint: "GET requests to localhost and your sites" },
];
const BUILT_IN = ["lead", "frontend", "backend", "devops", "testing", "security"];

export interface AgentDef {
  id: AgentId;
  label: string;
  /** One-line summary the lead uses when planning. Fixed. */
  role: string;
  /** The editable prompt that tells the agent how to work. Starts as the standard prompt for the position. */
  prompt: string;
  primary: ModelRef;
  fallback: ModelRef;
  tools: Tool[];
  /** Created by the user (can be deleted and fully edited), as opposed to the six built-in positions. */
  custom?: boolean;
}

const LOCAL: ModelRef = { provider: "ollama", model: "qwen2.5-coder:7b" };
const CLOUD: ModelRef = { provider: "openrouter", model: "openrouter/free" };
const FILE_TOOLS: Tool[] = ["list_dir", "read_file", "write_file", "run_cmd"];

export const DEFAULT_AGENTS: AgentDef[] = [
  { id: "lead", prompt: DEFAULT_PROMPTS.lead, label: "Lead", role: "Project lead. Breaks a request into steps and assigns each to the right specialist.", primary: LOCAL, fallback: CLOUD, tools: [] },
  { id: "frontend", prompt: DEFAULT_PROMPTS.frontend, label: "Frontend", role: "Front-end developer: HTML, CSS, JavaScript/TypeScript, Vue/React, accessibility, responsive UI.", primary: LOCAL, fallback: CLOUD, tools: FILE_TOOLS },
  { id: "backend", prompt: DEFAULT_PROMPTS.backend, label: "Backend", role: "Back-end developer: APIs, databases, auth, PHP/Laravel, Node, Python, validation and error handling.", primary: LOCAL, fallback: CLOUD, tools: FILE_TOOLS },
  { id: "devops", prompt: DEFAULT_PROMPTS.devops, label: "DevOps", role: "DevOps engineer: Docker, Nginx, CI/CD (GitHub Actions), deployment scripts, environment config, backups.", primary: LOCAL, fallback: CLOUD, tools: FILE_TOOLS },
  { id: "testing", prompt: DEFAULT_PROMPTS.testing, label: "Testing", role: "QA engineer: writes and runs unit, integration and end-to-end tests, reports failures with root causes.", primary: LOCAL, fallback: CLOUD, tools: FILE_TOOLS },
  {
    id: "security",
    prompt: DEFAULT_PROMPTS.security,
    label: "Security",
    role: "Application security reviewer: audits code and config (OWASP Top 10, secrets, dependencies, headers) and probes ONLY localhost and the user's own sites. Reports findings with severity and fixes; does not modify code.",
    primary: { provider: "openrouter", model: "openrouter/free" },
    fallback: LOCAL,
    tools: ["list_dir", "read_file", "http_probe", "run_cmd"],
  },
];

const OLD_DEFAULTS = ["qwen/qwen-2.5-coder-32b-instruct", "deepseek/deepseek-chat"];

const TOOL_HELP: Record<Tool, string> = {
  list_dir: '{"action":"list_dir","path":"."}',
  read_file: '{"action":"read_file","path":"src/index.html"}',
  write_file: '{"action":"write_file","path":"src/index.html","content":"...full file..."}',
  run_cmd: '{"action":"run_cmd","command":"npm test"}',
  http_probe: '{"action":"http_probe","url":"http://localhost:8000/","method":"GET"}',
};

export interface LogEntry {
  id: number;
  kind: "plan" | "step" | "tool" | "result" | "summary" | "note" | "error";
  agent?: string;
  text: string;
}
export type Phase = "queued" | "working" | "waiting" | "done" | "error";
export interface AgentNote {
  phase: Phase;
  text: string;
  since: number;
}
export interface Approval {
  kind: "write_file" | "run_cmd";
  agent: string;
  detail: string;
}

/** Pull the first balanced {...} object out of a model reply (models often wrap JSON in prose or fences). */
export function extractJson(text: string): Record<string, unknown> | undefined {
  let start = text.indexOf("{");
  while (start !== -1) {
    let depth = 0;
    let inStr = false;
    for (let i = start; i < text.length; i++) {
      const c = text[i];
      if (inStr) {
        if (c === "\\") i++;
        else if (c === '"') inStr = false;
      } else if (c === '"') inStr = true;
      else if (c === "{") depth++;
      else if (c === "}" && --depth === 0) {
        try {
          const v = JSON.parse(text.slice(start, i + 1));
          if (v && typeof v === "object") return v as Record<string, unknown>;
        } catch {
          /* try the next brace */
        }
        break;
      }
    }
    start = text.indexOf("{", start + 1);
  }
  return undefined;
}

function load(): { agents: AgentDef[]; root: string; autoWrites: boolean } {
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    const agents = DEFAULT_AGENTS.map((d) => {
      const s = saved.models?.[d.id];
      const ok = (m: ModelRef | undefined): m is ModelRef =>
        !!m && (m.provider === "ollama" || m.provider === "openrouter") && /^[A-Za-z0-9._:/-]{1,128}$/.test(m.model ?? "");
      // Earlier versions defaulted OpenRouter to paid models; move those saved defaults to the free router.
      const fix = (m: ModelRef): ModelRef => (m.provider === "openrouter" && OLD_DEFAULTS.includes(m.model) ? { ...m, model: "openrouter/free" } : m);
      return { ...d, prompt: typeof s?.prompt === "string" && s.prompt.trim() ? s.prompt : d.prompt, primary: ok(s?.primary) ? fix(s.primary) : d.primary, fallback: ok(s?.fallback) ? fix(s.fallback) : d.fallback };
    });
    const okTool = (t: unknown): t is Tool => ALL_TOOLS.some((x) => x.id === t);
    const okModel = (m: ModelRef | undefined): m is ModelRef =>
      !!m && (m.provider === "ollama" || m.provider === "openrouter") && /^[A-Za-z0-9._:/-]{1,128}$/.test(m.model ?? "");
    for (const c of Array.isArray(saved.custom) ? saved.custom : []) {
      if (!c || typeof c.id !== "string" || !/^[a-z0-9-]{1,40}$/.test(c.id) || BUILT_IN.includes(c.id) || agents.some((a) => a.id === c.id)) continue;
      if (typeof c.label !== "string" || typeof c.prompt !== "string" || !okModel(c.primary) || !okModel(c.fallback)) continue;
      agents.push({ id: c.id, label: c.label.slice(0, 40), role: String(c.role ?? "").slice(0, 200), prompt: c.prompt, primary: c.primary, fallback: c.fallback, tools: (Array.isArray(c.tools) ? c.tools : []).filter(okTool), custom: true });
    }
    return { agents, root: typeof saved.root === "string" ? saved.root : "", autoWrites: saved.autoWrites === true };
  } catch {
    return { agents: DEFAULT_AGENTS.map((d) => ({ ...d })), root: "", autoWrites: false };
  }
}

export const useTeamStore = defineStore("team", () => {
  const initial = load();
  const agents = ref<AgentDef[]>(initial.agents);
  const root = ref(initial.root);
  const autoWrites = ref(initial.autoWrites);
  const keySet = ref(false);

  const log = ref<LogEntry[]>([]);
  const running = ref(false);
  const approval = ref<Approval | undefined>();
  /** What is happening right now, shown live on the page. */
  const status = ref<{ agent: string; text: string; since: number } | undefined>();
  /** What each agent is doing, by name, so its card can show it. Kept after the run to show how it ended. */
  const notes = ref<Record<string, AgentNote>>({});
  function note(agent: string, phase: Phase, text: string) {
    notes.value = { ...notes.value, [agent]: { phase, text, since: Date.now() } };
  }
  function setStatus(agent: string, text: string, phase: Phase = "working") {
    status.value = { agent, text, since: Date.now() };
    note(agent, phase, text);
  }
  let resolveApproval: ((ok: boolean) => void) | undefined;
  let cancelled = false;
  let nextId = 1;

  const activity = useActivityStore();

  watch(
    [agents, root, autoWrites],
    () => {
      try {
        const models = Object.fromEntries(agents.value.map((a) => [a.id, { primary: a.primary, fallback: a.fallback, prompt: a.prompt }]));
        const custom = agents.value.filter((a) => a.custom);
        localStorage.setItem(KEY, JSON.stringify({ models, custom, root: root.value, autoWrites: autoWrites.value }));
      } catch {
        /* a convenience only */
      }
    },
    { deep: true },
  );

  function add(kind: LogEntry["kind"], text: string, agent?: string) {
    log.value.push({ id: nextId++, kind, agent, text });
  }

  async function refreshKey() {
    try {
      keySet.value = await commands.teamKeyIsSet();
    } catch {
      keySet.value = false;
    }
  }
  async function setKey(key: string): Promise<string | undefined> {
    try {
      await commands.teamSetKey(key);
      await refreshKey();
      return undefined;
    } catch (e) {
      return toMessage(e);
    }
  }

  function reset(id: AgentId) {
    const d = DEFAULT_AGENTS.find((a) => a.id === id);
    const a = agents.value.find((x) => x.id === id);
    if (d && a) {
      a.prompt = d.prompt;
      a.primary = { ...d.primary };
      a.fallback = { ...d.fallback };
    }
  }

  /** Slug for a new agent's id: lowercase letters, digits and dashes, unique among all agents. */
  function newId(label: string): string {
    const base = label.toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 30) || "agent";
    let id = BUILT_IN.includes(base) ? `${base}-2` : base;
    for (let n = 2; agents.value.some((a) => a.id === id); n++) id = `${base}-${n}`;
    return id;
  }

  /** Save an edited agent, or add a new custom one (when `draft.id` is empty). Returns an error message if invalid. */
  function saveAgent(draft: AgentDef): string | undefined {
    const modelOk = (m: ModelRef) => /^[A-Za-z0-9._:/-]{1,128}$/.test(m.model.trim());
    if (!draft.label.trim()) return "Give the agent a name.";
    if (!draft.prompt.trim()) return "The prompt cannot be empty.";
    if (!modelOk(draft.primary) || !modelOk(draft.fallback)) return "Model names may use letters, numbers and . _ : / - only.";
    const existing = agents.value.find((a) => a.id === draft.id);
    const clean = { ...draft, label: draft.label.trim(), role: draft.role.trim(), prompt: draft.prompt.trim(), primary: { ...draft.primary, model: draft.primary.model.trim() }, fallback: { ...draft.fallback, model: draft.fallback.model.trim() }, tools: [...draft.tools] };
    if (existing) {
      // Built-in positions keep their name, role and tools; only the prompt and models change.
      if (existing.custom) Object.assign(existing, clean, { custom: true });
      else Object.assign(existing, { prompt: clean.prompt, primary: clean.primary, fallback: clean.fallback });
      return undefined;
    }
    if (agents.value.length >= 20) return "That is the maximum number of agents.";
    if (agents.value.some((a) => a.label.toLowerCase() === clean.label.toLowerCase())) return "An agent with that name already exists.";
    agents.value.push({ ...clean, id: newId(clean.label), custom: true });
    return undefined;
  }

  function removeAgent(id: AgentId) {
    agents.value = agents.value.filter((a) => !(a.id === id && a.custom));
  }

  function decide(ok: boolean) {
    resolveApproval?.(ok);
    resolveApproval = undefined;
    approval.value = undefined;
  }
  function askApproval(a: Approval): Promise<boolean> {
    setStatus(a.agent, `Waiting for your approval: ${a.kind === "write_file" ? "write" : "run"} ${a.detail}`, "waiting");
    return new Promise((resolve) => {
      approval.value = a;
      resolveApproval = resolve;
    });
  }
  function stop() {
    cancelled = true;
    decide(false);
  }

  /** Primary model first; on any error (Ollama down, out of memory, too slow) try the fallback. */
  async function ask(agent: AgentDef, messages: { role: string; content: string }[]): Promise<string> {
    const errors: string[] = [];
    for (const target of [agent.primary, agent.fallback]) {
      if (cancelled) throw new Error("Stopped");
      const where = target.provider === "ollama" ? "Ollama (local)" : "OpenRouter";
      setStatus(agent.label, `Thinking with ${target.model} on ${where}${target === agent.fallback ? " (backup)" : ""}`);
      try {
        const reply = await commands.teamChat(target.provider, target.model, messages);
        if (target === agent.fallback) add("note", `Answered by backup model ${target.model} on ${where}`, agent.label);
        return reply;
      } catch (e) {
        const msg = toMessage(e);
        errors.push(`${target.provider}:${target.model}: ${msg}`);
        add("note", `${target.provider} ${target.model} failed: ${msg}`, agent.label);
      }
    }
    throw new Error(errors.join(" | "));
  }

  async function runTool(agent: AgentDef, act: Record<string, unknown>): Promise<string> {
    const kind = String(act.action);
    const path = String(act.path ?? ".");
    const dir = root.value;
    setStatus(agent.label, kind === "run_cmd" ? `Running command: ${String(act.command ?? "")}` : `${kind.replace("_", " ")} ${path}`);
    try {
      switch (kind) {
        case "list_dir":
          return await commands.teamListDir(dir, path);
        case "read_file":
          return await commands.teamReadFile(dir, path);
        case "write_file": {
          const content = String(act.content ?? "");
          if (!autoWrites.value && !(await askApproval({ kind: "write_file", agent: agent.label, detail: `${path} (${content.length} characters)` }))) return "DENIED by user";
          return await commands.teamWriteFile(dir, path, content);
        }
        case "run_cmd": {
          const command = String(act.command ?? "");
          if (!(await askApproval({ kind: "run_cmd", agent: agent.label, detail: command }))) return "DENIED by user";
          return await commands.teamRunCmd(dir, command);
        }
        case "http_probe":
          return await commands.teamHttpProbe(String(act.url ?? ""), String(act.method ?? "GET"));
        default:
          return `Unknown action '${kind}'`;
      }
    } catch (e) {
      return `ERROR: ${toMessage(e)}`;
    }
  }

  async function runAgent(agent: AgentDef, task: string, context: string): Promise<string> {
    const system =
      `You are the ${agent.label} agent.\n${agent.prompt.trim()}\n\n` +
      "Work only inside the project folder. Reply with EXACTLY ONE JSON object per turn, no prose.\nAvailable actions:\n" +
      agent.tools.map((t) => TOOL_HELP[t]).join("\n") +
      '\n{"action":"finish","summary":"what you did / found"}\n' +
      "Read files before changing them. Write complete file contents. Finish when done.";
    const msgs = [
      { role: "system", content: system },
      { role: "user", content: `${context}\n\nTASK: ${task}`.trim() },
    ];
    for (let round = 0; round < MAX_ROUNDS; round++) {
      const reply = await ask(agent, msgs);
      msgs.push({ role: "assistant", content: reply });
      const act = extractJson(reply);
      if (!act || typeof act.action !== "string") {
        msgs.push({ role: "user", content: "Reply with one valid JSON action object only." });
        continue;
      }
      if (act.action === "finish") return String(act.summary ?? "");
      if (!agent.tools.includes(act.action as Tool)) {
        msgs.push({ role: "user", content: `RESULT:\nAction '${act.action}' is not allowed. Allowed: ${agent.tools.join(", ")}` });
        continue;
      }
      add("tool", `${act.action} ${String(act.path ?? act.command ?? act.url ?? "")}`, agent.label);
      const result = await runTool(agent, act);
      add("result", result.slice(0, 600), agent.label);
      msgs.push({ role: "user", content: `RESULT:\n${result.slice(0, MAX_OUT)}` });
      if (cancelled) throw new Error("Stopped");
    }
    return "(stopped: step limit reached)";
  }

  async function plan(request: string): Promise<{ agent: AgentId; task: string }[]> {
    const lead = agents.value.find((a) => a.id === "lead")!;
    const specialists = Object.fromEntries(agents.value.filter((a) => a.id !== "lead").map((a) => [a.id, a.role || a.prompt.split("\n")[0]]));
    let listing = "";
    try {
      listing = await commands.teamListDir(root.value, ".");
    } catch {
      /* the plan still works without it */
    }
    const prompt =
      "Split the request into ordered steps and assign each to one specialist.\n" +
      `Specialists:\n${JSON.stringify(specialists, null, 1)}\nProject files:\n${listing}\n\nRequest: ${request}\n\n` +
      'Reply with JSON only: {"steps":[{"agent":"frontend","task":"..."}]}. Max 6 steps. Put security review last when code changed.';
    const data = extractJson(await ask(lead, [{ role: "system", content: lead.prompt.trim() }, { role: "user", content: prompt }]));
    const steps = (Array.isArray(data?.steps) ? data.steps : []) as { agent?: string; task?: string }[];
    const valid = steps.filter((s): s is { agent: AgentId; task: string } => !!s.task && agents.value.some((a) => a.id === s.agent && a.id !== "lead")).slice(0, 6);
    return valid.length ? valid : [{ agent: "backend", task: request }];
  }

  /** `only` skips planning and sends the whole request to one specialist. */
  async function run(request: string, only?: AgentId) {
    if (running.value) return;
    log.value = [];
    cancelled = false;
    running.value = true;
    notes.value = {};
    if (!only) setStatus("Lead", "Planning the steps");
    try {
      if (!root.value) throw new Error("Choose a project folder first.");
      const steps = only ? [{ agent: only, task: request }] : await plan(request);
      add("plan", steps.map((s, i) => `${i + 1}. ${s.agent}: ${s.task}`).join("\n"));
      if (!only) note("Lead", "done", `Planned ${steps.length} step${steps.length === 1 ? "" : "s"}`);
      for (const [i, s] of steps.entries()) {
        const label = agents.value.find((a) => a.id === s.agent)!.label;
        if (!notes.value[label]) note(label, "queued", `Step ${i + 1} of ${steps.length}: ${s.task}`);
      }
      let earlier = "";
      for (const [i, s] of steps.entries()) {
        const agent = agents.value.find((a) => a.id === s.agent)!;
        add("step", `Step ${i + 1} of ${steps.length}: ${agent.label} — ${s.task}`, agent.label);
        setStatus(agent.label, "Starting");
        const out = await runAgent(agent, s.task, earlier ? `Earlier steps:\n${earlier}` : "");
        add("summary", out, agent.label);
        note(agent.label, "done", out || "Finished");
        earlier += `- ${agent.id}: ${out}\n`;
      }
      activity.record("success", "Agent team finished a task");
    } catch (e) {
      add("error", toMessage(e));
      // Show the failure on the card of the agent that was working.
      const who = status.value?.agent;
      if (who) note(who, "error", cancelled ? "Stopped" : toMessage(e));
    } finally {
      // Agents that never got their turn are not "queued" any more.
      notes.value = Object.fromEntries(Object.entries(notes.value).filter(([, n]) => n.phase !== "queued"));
      running.value = false;
      status.value = undefined;
      decide(false);
    }
  }

  function isEdited(a: AgentDef): boolean {
    return !a.custom && a.prompt !== (DEFAULT_PROMPTS as Record<string, string>)[a.id];
  }

  return { isEdited, saveAgent, removeAgent, agents, root, autoWrites, keySet, log, running, approval, status, notes, refreshKey, setKey, reset, decide, stop, run };
});
