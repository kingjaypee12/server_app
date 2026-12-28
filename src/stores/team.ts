import { defineStore } from "pinia";
import { ref, shallowRef, watch } from "vue";
import { commands, toMessage } from "../services/tauri/commands";
import { useActivityStore } from "./activity";
import { APP_ACTIONS, APP_CONTEXT, APP_HELP, runAppAction } from "./teamApp";
import { DEFAULT_PROMPTS } from "./teamPrompts";
import { RESEARCH_CONTEXT, RESEARCH_PROMPTS } from "./teamResearch";
import { useTownsStore, type TownId } from "./towns";

const DEFAULT_STEP_ROUNDS = 40;
const DEFAULT_TASK_ROUNDS = 150;
/** Same action this many times in a row, or this many errors in a row, means the agent is stuck. */
const STALL_REPEATS = 3;
const STALL_ERRORS = 4;
const MAX_OUT = 6000;
/** An agent may start this many helpers per step, each within the step limit. */
const MAX_HELPERS = 4;
/** Teamwork limits, so agents cannot talk in circles. */
const MAX_QUESTIONS = 3; // per step or chat message
const MAX_SENDBACKS = 2; // per task
/** Jobs the Lead may hand to specialists in one chat message. */
const MAX_ASSIGNS = 6;
/** Times a teammate that stopped may be given the same work again, per step or chat message. */
const MAX_RETRIES = 2;
/** How long a reply stays up in town, so you can read it. */
const SPEECH_MS = 4000;

export type Provider = "ollama" | "openrouter";
export interface ModelRef {
  provider: Provider;
  model: string;
}
export type Tool = "list_dir" | "read_file" | "write_file" | "run_cmd" | "http_probe" | "serverapp";
export type AgentId = string;
export const ALL_TOOLS: { id: Tool; label: string; hint: string }[] = [
  { id: "list_dir", label: "List folders", hint: "See what files exist" },
  { id: "read_file", label: "Read files", hint: "Open files in the project" },
  { id: "write_file", label: "Write files", hint: "Create or change files (asks first)" },
  { id: "run_cmd", label: "Run commands", hint: "Run shell commands (always asks first)" },
  { id: "http_probe", label: "Probe localhost", hint: "GET requests to localhost and your sites" },
  { id: "serverapp", label: "Use ServerApp", hint: "See services and sites, read logs, start and run them (asks first)" },
];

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
  /** Created by the user (can be deleted and fully edited), as opposed to the built-in positions. */
  custom?: boolean;
  /** Set on a short-lived helper: the agent that started it, and whose avatar it borrows. */
  helperOf?: AgentId;
  look?: AgentId;
  /** Set while a teammate has asked this agent something, or sent work back to it. */
  consulted?: "answer" | "fix" | "assign";
}

const LOCAL: ModelRef = { provider: "ollama", model: "qwen2.5-coder:7b" };
const CLOUD: ModelRef = { provider: "openrouter", model: "openrouter/free" };
const FILE_TOOLS: Tool[] = ["list_dir", "read_file", "write_file", "run_cmd", "serverapp"];

/** A built-in agent's job title once you have given it a name of your own; otherwise empty. */
export function positionOf(a: AgentDef): string {
  if (a.custom) return "";
  // the only id two towns share is the Lead's, and its title is the same in both
  const position = [...DEFAULT_AGENTS, ...RESEARCH_AGENTS].find((d) => d.id === a.id)?.label;
  return position && position !== a.label ? position : "";
}
/** How an agent is told who it is. */
const identity = (a: AgentDef) => (positionOf(a) ? `Your name is ${a.label}. You are the ${positionOf(a)} agent.` : `You are the ${a.label} agent.`);
const NAME_OK = /^[\p{L}\p{N} .'_-]{1,30}$/u;

const DEFAULT_AGENTS: AgentDef[] = [
  { id: "lead", prompt: DEFAULT_PROMPTS.lead, label: "Lead", role: "Project lead. Breaks a request into steps and assigns each to the right specialist.", primary: LOCAL, fallback: CLOUD, tools: ["list_dir", "read_file", "serverapp"] },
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

const RESEARCH_TOOLS: Tool[] = ["list_dir", "read_file", "write_file"];
const RESEARCH_AGENTS: AgentDef[] = [
  { id: "lead", prompt: RESEARCH_PROMPTS.lead, label: "Lead", role: "Research lead. Breaks a question into steps and assigns each to the right specialist.", primary: LOCAL, fallback: CLOUD, tools: ["list_dir", "read_file"] },
  { id: "researcher", prompt: RESEARCH_PROMPTS.researcher, label: "Researcher", role: "Researcher: reads the documents and data in the project folder and collects sourced notes.", primary: LOCAL, fallback: CLOUD, tools: RESEARCH_TOOLS },
  { id: "analyst", prompt: RESEARCH_PROMPTS.analyst, label: "Analyst", role: "Analyst: compares sources, finds patterns, weighs options and draws conclusions.", primary: LOCAL, fallback: CLOUD, tools: RESEARCH_TOOLS },
  { id: "fact-checker", prompt: RESEARCH_PROMPTS["fact-checker"], label: "Fact Checker", role: "Fact checker: tests claims against the source files and reports problems; does not change documents.", primary: LOCAL, fallback: CLOUD, tools: ["list_dir", "read_file"] },
  { id: "writer", prompt: RESEARCH_PROMPTS.writer, label: "Writer", role: "Writer: turns the findings into a clear report or summary file.", primary: LOCAL, fallback: CLOUD, tools: RESEARCH_TOOLS },
];

/** Only the Lead may look around the computer to find a project. */
const LEAD_HELP = [
  '{"action":"list_folder","path":"D:\\\\projects"}  (any folder on this PC, names only; "" lists the drives and the user\'s sites)',
  '{"action":"open_project","path":"D:\\\\projects\\\\my-app"}  (makes that folder the project the team works in; asks the user first)',
].join("\n");

const OLD_DEFAULTS = ["qwen/qwen-2.5-coder-32b-instruct", "deepseek/deepseek-chat"];

const TOOL_HELP: Record<Tool, string> = {
  list_dir: '{"action":"list_dir","path":"."}',
  read_file: '{"action":"read_file","path":"src/index.html"}',
  write_file: '{"action":"write_file","path":"src/index.html","content":"...full file..."}',
  run_cmd: '{"action":"run_cmd","command":"npm test"}',
  http_probe: '{"action":"http_probe","url":"http://localhost:8000/","method":"GET"}',
  serverapp: APP_HELP,
};

export interface ChatLine {
  from: "you" | "agent" | "team" | "error";
  text: string;
}
export interface LogEntry {
  id: number;
  kind: "plan" | "step" | "tool" | "result" | "summary" | "note" | "error";
  agent?: string;
  text: string;
}
export type Phase = "queued" | "working" | "waiting" | "paused" | "done" | "error";
export interface AgentNote {
  phase: Phase;
  text: string;
  since: number;
  /** What it is doing right now: "think" while a model answers, otherwise the tool in use. The town uses it to pick a place. */
  act?: string;
}
export interface Approval {
  kind: "write_file" | "run_cmd" | "open_project" | "serverapp";
  agent: string;
  detail: string;
}

/** What makes one town's team different from another's. */
interface TownSpec {
  id: TownId;
  /** Where its settings are kept in this browser profile. */
  key: string;
  agents: AgentDef[];
  context: string;
  /** Who gets the work when the Lead's plan cannot be read. */
  standIn: AgentId;
  /** Teammates named in the examples agents are shown: one to ask, one to hand work to. */
  examples: { ask: AgentId; assign: AgentId };
  leadRule: string;
  planRule: string;
  /** What the page suggests in the task box, and the starting prompt of a new agent. */
  placeholder: string;
  newPrompt: string;
}
const TOWN_SPECS: Record<TownId, TownSpec> = {
  dev: {
    id: "dev",
    key: "serverapp.agents",
    agents: DEFAULT_AGENTS,
    context: APP_CONTEXT,
    standIn: "backend",
    examples: { ask: "backend", assign: "frontend" },
    leadRule: "Never write code or do front-end, back-end, DevOps, testing or security work yourself",
    planRule: "Put testing and then security review last when code changed.",
    placeholder: "Describe what you want built, fixed, tested or audited…",
    newPrompt: `You are a specialist on a web development team. Describe the job here.

Your scope: what this agent is responsible for.

Standards you follow:
- Read the existing code and match the project's style before changing anything.
- Keep changes small and focused on the task.
- Never put secrets in code.
When you finish, summarise what you did and anything the team needs to know.`,
  },
  research: {
    id: "research",
    key: "serverapp.agents.research",
    agents: RESEARCH_AGENTS,
    context: RESEARCH_CONTEXT,
    standIn: "researcher",
    examples: { ask: "researcher", assign: "researcher" },
    leadRule: "Never do the research, analysis, fact checking or writing yourself",
    planRule: "Put fact checking after the analysis, and writing last when the user wants a report.",
    placeholder: "Ask a question, or describe what you want researched, compared or summarised from the files in the project folder…",
    newPrompt: `You are a specialist on a research team. Describe the job here.

Your scope: what this agent is responsible for.

Standards you follow:
- Read the material in the project folder before answering.
- Name the file behind each important claim, and mark anything unverified.
- Never invent sources, quotes or figures.
When you finish, summarise what you found and what is still unknown.`,
  },
};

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

/** Is this a request to run a command, rather than a question about one? */
const WANTS_COMMAND = /^\W*(?:(?:please|now|ok|okay|hey|can you|could you|would you|will you)[\s,]+)*(?:run|execute)\b|\b(?:run|execute) (?:this|the|that|these|following)\b[^.?!]*\bcommands?\b/i;

/** Show a JSON value the way a person would write it. */
function readable(v: unknown, indent = ""): string {
  if (Array.isArray(v)) return v.map((x) => `${indent}- ${readable(x, `${indent}  `).trimStart()}`).join("\n");
  if (v && typeof v === "object")
    return Object.entries(v)
      .map(([k, x]) => `${indent}${k.replace(/_/g, " ")}:${x && typeof x === "object" ? `\n${readable(x, `${indent}  `)}` : ` ${String(x)}`}`)
      .join("\n");
  return `${indent}${String(v ?? "")}`;
}

/** Small models often answer a chat with their own JSON shape. Pull out what they meant to say. */
export function chatText(reply: string): string {
  const whole = reply.trim().replace(/^```(?:json)?\s*|\s*```$/g, "");
  if (!whole.startsWith("{")) return reply.trim();
  const obj = extractJson(whole);
  if (!obj) {
    // cut off or malformed: still try to find the sentence inside
    const found = /"(?:summary|reply|response|message|answer)"\s*:\s*"((?:[^"\\]|\\.)*)/.exec(whole)?.[1];
    if (found === undefined) return whole;
    try {
      return JSON.parse(`"${found}"`) as string;
    } catch {
      return found;
    }
  }
  const main = ["summary", "reply", "response", "message", "answer", "content", "text"].find((k) => typeof obj[k] === "string" && obj[k]);
  return main ? (obj[main] as string) : readable(obj);
}

function load(spec: TownSpec): { agents: AgentDef[]; root: string; autoWrites: boolean; autoApp: boolean; talkModel: string; stepRounds: number; taskRounds: number } {
  try {
    const saved = JSON.parse(localStorage.getItem(spec.key) ?? "{}");
    const agents = spec.agents.map((d) => {
      const s = saved.models?.[d.id];
      const ok = (m: ModelRef | undefined): m is ModelRef =>
        !!m && (m.provider === "ollama" || m.provider === "openrouter") && /^[A-Za-z0-9._:/-]{1,128}$/.test(m.model ?? "");
      // Earlier versions defaulted OpenRouter to paid models; move those saved defaults to the free router.
      const fix = (m: ModelRef): ModelRef => (m.provider === "openrouter" && OLD_DEFAULTS.includes(m.model) ? { ...m, model: "openrouter/free" } : m);
      return { ...d, label: typeof s?.name === "string" && NAME_OK.test(s.name) ? s.name : d.label, prompt: typeof s?.prompt === "string" && s.prompt.trim() && !(d.id === "lead" && s.prompt.includes("never more than 6")) ? s.prompt : d.prompt, primary: ok(s?.primary) ? fix(s.primary) : d.primary, fallback: ok(s?.fallback) ? fix(s.fallback) : d.fallback };
    });
    const okTool = (t: unknown): t is Tool => ALL_TOOLS.some((x) => x.id === t);
    const okModel = (m: ModelRef | undefined): m is ModelRef =>
      !!m && (m.provider === "ollama" || m.provider === "openrouter") && /^[A-Za-z0-9._:/-]{1,128}$/.test(m.model ?? "");
    for (const c of Array.isArray(saved.custom) ? saved.custom : []) {
      if (!c || typeof c.id !== "string" || !/^[a-z0-9-]{1,40}$/.test(c.id) || agents.some((a) => a.id === c.id)) continue;
      if (typeof c.label !== "string" || typeof c.prompt !== "string" || !okModel(c.primary) || !okModel(c.fallback)) continue;
      agents.push({ id: c.id, label: c.label.slice(0, 40), role: String(c.role ?? "").slice(0, 200), prompt: c.prompt, primary: c.primary, fallback: c.fallback, tools: (Array.isArray(c.tools) ? c.tools : []).filter(okTool), custom: true });
    }
    const int = (v: unknown, lo: number, hi: number, d: number) => (Number.isInteger(v) && (v as number) >= lo && (v as number) <= hi ? (v as number) : d);
    return {
      agents,
      root: typeof saved.root === "string" ? saved.root : "",
      autoWrites: saved.autoWrites === true,
      autoApp: saved.autoApp === true,
      talkModel: typeof saved.talkModel === "string" && /^[A-Za-z0-9._:/-]{0,128}$/.test(saved.talkModel) ? saved.talkModel : "",
      stepRounds: int(saved.stepRounds, 5, 200, DEFAULT_STEP_ROUNDS),
      taskRounds: int(saved.taskRounds, 10, 1000, DEFAULT_TASK_ROUNDS),
    };
  } catch {
    return { agents: spec.agents.map((d) => ({ ...d })), root: "", autoWrites: false, autoApp: false, talkModel: "", stepRounds: DEFAULT_STEP_ROUNDS, taskRounds: DEFAULT_TASK_ROUNDS };
  }
}

const defineTeam = (spec: TownSpec) => defineStore(`team-${spec.id}`, () => {
  const initial = load(spec);
  /** How this town's rows are marked in the shared database. DevTown came first, so its rows have no mark. */
  const saved = (id: string) => (spec.id === "dev" ? id : `${spec.id}/${id}`);
  const agents = ref<AgentDef[]>(initial.agents);
  const root = ref(initial.root);
  const autoWrites = ref(initial.autoWrites);
  /** Let agents start, stop and add things in ServerApp without asking each time. */
  const autoApp = ref(initial.autoApp);
  /** A local Ollama model for teammates answering each other. Empty: each agent uses its own models. */
  const talkModel = ref(initial.talkModel);
  /** Who is walking over to whom, so the town can show it. */
  const visit = shallowRef<{ who: string; to: string } | undefined>();
  let sendBacks = 0;
  const keySet = ref(false);
  /** Safety limits. An agent normally stops on its own; these only catch runaways. */
  const maxStepRounds = ref(initial.stepRounds);
  const maxTaskRounds = ref(initial.taskRounds);

  const log = ref<LogEntry[]>([]);
  const running = ref(false);
  /** Shell commands the agents have running right now. */
  const commandsRunning = ref(0);
  const approval = ref<Approval | undefined>();
  /** What is happening right now, shown live on the page. */
  const status = ref<{ agent: string; text: string; since: number } | undefined>();
  /** What each agent is doing, by name, so its card can show it. Kept after the run to show how it ended. */
  const notes = ref<Record<string, AgentNote>>({});
  function note(agent: string, phase: Phase, text: string, act?: string) {
    notes.value = { ...notes.value, [agent]: { phase, text, since: Date.now(), act } };
  }
  function setStatus(agent: string, text: string, phase: Phase = "working", act?: string) {
    status.value = { agent, text, since: Date.now() };
    note(agent, phase, text, act);
  }
  let resolveApproval: ((ok: boolean) => void) | undefined;
  let cancelled = false;
  let nextId = 1;

  const activity = useActivityStore();

  watch(
    [agents, root, autoWrites, autoApp, talkModel, maxStepRounds, maxTaskRounds],
    () => {
      try {
        const models = Object.fromEntries(agents.value.map((a) => [a.id, { name: a.label, primary: a.primary, fallback: a.fallback, prompt: a.prompt }]));
        const custom = agents.value.filter((a) => a.custom);
        localStorage.setItem(spec.key, JSON.stringify({ models, custom, root: root.value, autoWrites: autoWrites.value, autoApp: autoApp.value, talkModel: talkModel.value, stepRounds: maxStepRounds.value, taskRounds: maxTaskRounds.value }));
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
    const d = spec.agents.find((a) => a.id === id);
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
    let id = [...DEFAULT_AGENTS, ...RESEARCH_AGENTS].some((a) => a.id === base) ? `${base}-2` : base;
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
    const name = draft.label.trim();
    if (!existing?.custom && existing && !NAME_OK.test(name)) return "A name may use up to 30 letters, numbers, spaces and . ' _ -";
    const taken = agents.value.some((a) => a.id !== draft.id && [a.id, a.label, spec.agents.find((d) => d.id === a.id)?.label ?? ""].some((n) => n.toLowerCase() === name.toLowerCase()));
    // notes and the town follow agents by name, so a name cannot change under running work
    if (existing && existing.label !== name) {
      if (running.value || speaking.value || Object.keys(asides.value).length) return "Wait until the team has finished before renaming.";
      if (taken) return "Another agent already has that name.";
      const rest = { ...notes.value };
      delete rest[existing.label];
      notes.value = rest;
    }
    const clean = { ...draft, label: draft.label.trim(), role: draft.role.trim(), prompt: draft.prompt.trim(), primary: { ...draft.primary, model: draft.primary.model.trim() }, fallback: { ...draft.fallback, model: draft.fallback.model.trim() }, tools: [...draft.tools] };
    if (existing) {
      // Built-in positions keep their role and tools; the name, prompt and models can change.
      if (existing.custom) Object.assign(existing, clean, { custom: true });
      else Object.assign(existing, { label: clean.label, prompt: clean.prompt, primary: clean.primary, fallback: clean.fallback });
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
  async function askApproval(a: Approval): Promise<boolean> {
    const verb = { write_file: "write", run_cmd: "run", open_project: "work in", serverapp: "use ServerApp to" }[a.kind];
    const before = notes.value[a.agent];
    setStatus(a.agent, `Waiting for your approval: ${verb} ${a.detail}`, "waiting", a.kind);
    const ok = await new Promise<boolean>((resolve) => {
      approval.value = a;
      resolveApproval = resolve;
    });
    // back to work, so in the village they leave the Town Hall for the place where they do it
    if (ok && before) setStatus(a.agent, before.text, "working", before.act);
    return ok;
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
      setStatus(agent.label, `Thinking with ${target.model} on ${where}${target === agent.fallback ? " (backup)" : ""}`, "working", "think");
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

  const leadName = () => agents.value.find((a) => a.id === "lead")!.label;
  /** A meeting the Lead agreed to in chat; it starts once the Lead has finished answering. */
  let calledMeeting = "";

  async function runTool(agent: AgentDef, act: Record<string, unknown>): Promise<string> {
    const kind = String(act.action);
    const path = String(act.path ?? ".");
    const dir = root.value;
    setStatus(agent.label, kind === "run_cmd" ? `Running command: ${String(act.command ?? "")}` : `${kind.replace("_", " ")} ${path}`, "working", kind);
    try {
      switch (kind) {
        case "list_dir":
          return await commands.teamListDir(dir, path);
        case "read_file":
          try {
            return await commands.teamReadFile(dir, path);
          } catch (e) {
            // Show what is really there, so the agent stops guessing file names.
            const parent = /[\\/]/.test(path) ? path.replace(/[\\/][^\\/]*$/, "") || "." : ".";
            let hint: string;
            try {
              hint = `\nFiles in ${parent}:\n${await commands.teamListDir(dir, parent)}`;
            } catch {
              hint = `\nThe folder ${parent} does not exist either. Use list_dir on "." to see the project.`;
            }
            return `ERROR: ${toMessage(e)}${hint}`;
          }
        case "write_file": {
          const content = String(act.content ?? "");
          if (!autoWrites.value && !(await askApproval({ kind: "write_file", agent: agent.label, detail: `${path} (${content.length} characters)` }))) return "DENIED by user";
          return await commands.teamWriteFile(dir, path, content);
        }
        case "run_cmd": {
          const command = String(act.command ?? "");
          if (!(await askApproval({ kind: "run_cmd", agent: agent.label, detail: command }))) return "DENIED by user";
          commandsRunning.value++;
          try {
            return await commands.teamRunCmd(dir, command);
          } finally {
            commandsRunning.value--;
          }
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

  async function browseTool(agent: AgentDef, kind: string, path: string): Promise<string> {
    setStatus(agent.label, kind === "list_folder" ? `Looking in ${path || "this PC"}` : `Opening ${path}`, "working", "list_dir");
    try {
      const listing = await commands.teamListFolder(path);
      if (kind === "list_folder") return listing;
      if (!path || /^[a-z]:[\\/]*$/i.test(path)) return "ERROR: choose a project folder, not a whole drive";
      if (!(await askApproval({ kind: "open_project", agent: agent.label, detail: path }))) return "DENIED by user";
      root.value = path;
      return `The project folder is now ${path}. list_dir and read_file paths are relative to it. Its contents:\n${listing}`;
    } catch (e) {
      return `ERROR: ${toMessage(e)}`;
    }
  }

  interface Msg {
    role: string;
    content: string;
  }
  type StepOutcome = { done: true; summary: string } | { done: false; reason: string };

  /** Everything needed to carry on a step that stopped at a limit. */
  interface Resume {
    steps: { agent: AgentId; task: string }[];
    index: number;
    earlier: string;
    msgs: Msg[];
  }
  const resume = shallowRef<Resume | undefined>();
  let taskRounds = 0;

  /** Keep long runs small: old tool results and file contents are shortened, the newest messages stay whole. */
  function compact(msgs: Msg[]) {
    const KEEP_WHOLE = 6;
    for (let i = 2; i < msgs.length - KEEP_WHOLE; i++) {
      const m = msgs[i];
      if (m.role === "assistant") {
        const act = extractJson(m.content);
        if (act && typeof act.content === "string" && act.content.length > 300) {
          m.content = JSON.stringify({ ...act, content: "(omitted: already written)" });
        }
      } else if (m.content.length > 400) {
        m.content = `${m.content.slice(0, 300)}\n…(older output shortened)`;
      }
    }
  }

  /** Helpers that are working right now (at most one: they run one at a time). */
  const helpers = shallowRef<AgentDef[]>([]);

  /** Start a helper for one small job and hand its report back to the agent that asked. */
  async function delegate(parent: AgentDef, act: Record<string, unknown>, used: number): Promise<string> {
    const task = String(act.task ?? "").trim();
    if (!task) return 'ERROR: delegate needs a "task"';
    if (used >= MAX_HELPERS) return `ERROR: you already used ${MAX_HELPERS} helpers. Do the rest yourself.`;
    const to = String(act.to ?? "").trim().toLowerCase();
    const base = to ? agents.value.find((a) => a.id !== "lead" && (a.id === to || a.label.toLowerCase() === to)) : parent;
    if (!base) return `ERROR: there is no specialist called '${to}'`;
    // a helper never gets more access than the agent that asked for it
    const tools = base.tools.filter((t) => parent.tools.includes(t));
    const helper: AgentDef = { ...base, id: `${parent.id}-helper`, label: `${parent.label} helper`, tools, helperOf: parent.id, look: base.id };
    add("note", `Started a helper${base === parent ? "" : ` (${base.label})`}: ${task}`, parent.label);
    note(parent.label, "working", `Waiting for a helper: ${task}`);
    helpers.value = [helper];
    try {
      const { outcome } = await runAgent(helper, task, "");
      if (!outcome.done) {
        add("error", `Stopped before finishing: ${outcome.reason}`, helper.label);
        say(parent.id, "team", `${helper.label} did not finish: ${outcome.reason}`);
        return `HELPER STOPPED: ${outcome.reason}`;
      }
      add("summary", outcome.summary, helper.label);
      return `HELPER DONE:\n${outcome.summary}`;
    } catch (e) {
      if (cancelled) throw e;
      return `ERROR: the helper failed: ${toMessage(e)}`;
    } finally {
      helpers.value = [];
      const rest = { ...notes.value };
      delete rest[helper.label];
      notes.value = rest;
      setStatus(parent.label, "Reading the helper's report");
    }
  }

  /** Ask a teammate something, send work back to them, or (Lead) hand them a job. The asker walks over and both chats keep it. */
  async function consult(asker: AgentDef, act: Record<string, unknown>, asked: number, turn: Msg[]): Promise<string> {
    // only the Lead hands out jobs; small models often call that "delegate", so it means the same here
    const assign = asker.id === "lead" && (act.action === "assign" || act.action === "delegate");
    const fix = act.action === "send_back";
    const field = assign ? "task" : fix ? "problem" : "question";
    const text = String(act[field] ?? "").trim();
    const to = String(act.to ?? "").trim().toLowerCase();
    const mate = agents.value.find((a) => a.id !== asker.id && (a.id === to || a.label.toLowerCase() === to));
    if (!mate || ((fix || assign) && mate.id === "lead")) return `ERROR: there is no teammate called '${to}' you can send this to`;
    if (!text) return `ERROR: ${String(act.action)} needs "${field}"`;
    if (fix && sendBacks >= MAX_SENDBACKS) return `ERROR: work was already sent back ${MAX_SENDBACKS} times. Finish and report what is still wrong.`;
    if (assign && asked >= MAX_ASSIGNS) return `ERROR: you already handed out ${MAX_ASSIGNS} jobs. Finish and report to the user.`;
    if (!fix && !assign && asked >= MAX_QUESTIONS) return `ERROR: you already asked ${MAX_QUESTIONS} questions. Carry on with what you know.`;
    // what stopped this teammate before, in this step or chat message
    const marker = `RESULT:\nTEAMMATE STOPPED: ${mate.label} `;
    const stops = turn.filter((m) => m.content.startsWith(marker));
    if (stops.length > MAX_RETRIES) return `ERROR: ${mate.label} already stopped ${stops.length} times. Do not try again: finish and tell the user why.`;
    if (fix) sendBacks++;

    const exchange = (line: string) => {
      say(asker.id, "team", line);
      say(mate.id, "team", line);
    };
    const before = notes.value[mate.label];
    let stopped = "";
    exchange(`${asker.label} → ${mate.label}: ${text}`);
    visit.value = { who: asker.label, to: mate.label };
    note(asker.label, "working", `${mate.label}, ${text}`, "visit");

    const talk = !fix && !assign && talkModel.value.trim();
    const teammate: AgentDef = {
      ...mate,
      consulted: assign ? "assign" : fix ? "fix" : "answer",
      // Answering a teammate only needs to look; a job or a fix uses the teammate's own tools, with the usual approvals.
      // The Lead may hand out any job, and small models often word one as a question, so its questions count as jobs here.
      tools: fix || assign || asker.id === "lead" ? mate.tools : mate.tools.filter((t) => t === "list_dir" || t === "read_file"),
      primary: talk ? { provider: "ollama", model: talk } : mate.primary,
    };
    try {
      const again = stops.length ? "\nAn earlier attempt stopped before finishing. Check what is already done, then take a different approach." : "";
      const request = assign ? `${asker.label} hands you this job: ${text}` : fix ? `${asker.label} checked the work and sends it back to you: ${text}\nFix it.` : `${asker.label} asks you: ${text}`;
      const { outcome } = await runAgent(teammate, request + again, memory.length ? `Recent work by the team:\n${recall(8)}` : "");
      const reply = outcome.done ? outcome.summary || "(no answer)" : `I had to stop. ${outcome.reason}`;
      exchange(`${mate.label} → ${asker.label}: ${reply}`);
      if ((fix || assign) && outcome.done) remember(mate.id, assign ? text : `fix for ${asker.label}: ${text}`, reply);
      if (!outcome.done) {
        stopped = outcome.reason;
        add("error", `Stopped before finishing: ${outcome.reason}`, mate.label);
      }
      note(mate.label, "working", reply, "say");
      await new Promise((r) => setTimeout(r, SPEECH_MS));
      return outcome.done
        ? `${assign ? "DONE by" : "ANSWER from"} ${mate.label}:\n${reply}`
        : `TEAMMATE STOPPED: ${mate.label} did not finish. ${outcome.reason} ${
            stops.length < MAX_RETRIES
              ? "Try again: give the same teammate the work once more, in smaller or clearer steps that avoid what went wrong."
              : "Do not try again: tell the user this and why."
          }`;
    } catch (e) {
      if (cancelled) throw e;
      return `ERROR: ${mate.label} could not answer: ${toMessage(e)}`;
    } finally {
      visit.value = undefined;
      const rest = { ...notes.value };
      // a teammate that could not finish keeps saying why on its card
      if (stopped) rest[mate.label] = { phase: "paused", text: `Did not finish: ${stopped}`, since: Date.now() };
      else if (before) rest[mate.label] = before;
      else delete rest[mate.label];
      notes.value = rest;
      setStatus(asker.label, `Back from talking with ${mate.label}`);
    }
  }

  async function runAgent(agent: AgentDef, task: string, context: string, prior?: Msg[], chat = false, checkpoint?: (msgs: Msg[]) => void): Promise<{ outcome: StepOutcome; msgs: Msg[] }> {
    const isLead = agent.id === "lead";
    const canTeam = !agent.helperOf && !agent.consulted && agent.tools.length > 0;
    // the Lead hands work to the specialists themselves; a copy of the Lead could not do it
    const canDelegate = canTeam && !isLead;
    const others = agents.value.filter((a) => a.id !== "lead").map((a) => a.id);
    const runners = agents.value.filter((a) => a.id !== "lead" && a.tools.includes("run_cmd")).map((a) => a.id);
    const runner = runners.includes("devops") ? "devops" : runners[0];
    const system =
      `${identity(agent)}\n${agent.prompt.trim()}\n\n${spec.context}\n` +
      `Project folder: ${root.value || "none yet"}.\n` +
      "Read and change files only inside the project folder. Reply with EXACTLY ONE JSON object per turn, no prose.\nAvailable actions:\n" +
      agent.tools.map((t) => TOOL_HELP[t]).join("\n") +
      (isLead ? `\n${LEAD_HELP}` : "") +
      (canDelegate ? '\n{"action":"delegate","task":"one small job, with every detail needed","to":"optional specialist"}' : "") +
      '\n{"action":"finish","summary":"what you did / found"}\n' +
      (canDelegate
        ? `delegate starts a helper that does that job and reports back. It knows only what you write in "task". "to" may be one of: ${others.join(", ")}. Use it for a separate lookup or side job, at most ${MAX_HELPERS} times.\n`
        : "") +
      (canTeam
        ? `You have teammates: ${agents.value.filter((a) => a.id !== agent.id).map((a) => (positionOf(a) ? `${a.id} (${a.label})` : a.id)).join(", ")}. Talk to them like a team:\n` +
          '{"action":"ask_teammate","to":"' + spec.examples.ask + '","question":"..."}  (a quick question only, when they know something you need)\n' +
          (isLead
            ? '{"action":"assign","to":"' + spec.examples.assign + '","task":"the whole job, with every detail needed"}  (they do the work and report back)\n' +
              `Your job is only to plan and hand out work. ${spec.leadRule}: when the user asks for any of it, use assign.\n` +
              (agent.tools.includes("run_cmd") || !runner
                ? ""
                : `You cannot run commands yourself, but these teammates can, on the user's own computer: ${runners.join(", ")}. When the user wants a command run, never refuse and never tell them to run it themselves. Hand it over: {"action":"assign","to":"${runner}","task":"Run this command and report its output: <the command>"}\n`)
            : '{"action":"send_back","to":"' + spec.examples.ask + '","problem":"what is wrong and where"}  (when their work has a bug; check it again afterwards)\n')
        : "") +
      (agent.consulted === "answer" ? "A teammate is asking you a question. Answer it in the summary of a finish action, in a few short sentences.\n" : "") +
      (agent.consulted === "answer" && agent.tools.includes("run_cmd") ? "If they want something done rather than explained, do it first with your actions, then report the result.\n" : "") +
      (agent.tools.includes("run_cmd") ? "You really can run commands on the user's computer with run_cmd; the user approves each one. When asked to run a command, use run_cmd. Never say you cannot, and never make up its output.\n" : "") +
      (agent.consulted === "assign" ? "The Lead handed you a job. Do it, then finish with a short report of what you did.\n" : "") +
      (agent.consulted === "fix" ? "A teammate sent work back to you. Fix it, then finish with a short report of what you changed.\n" : "") +
      (agent.helperOf ? "You are a helper: do only this job, then finish with a short report of what you found or changed.\n" : "") +
      "Do not guess file names: list a folder before reading a path you have not seen. Work in small steps, " +
      "and finish as soon as the task is done." +
      (isLead ? " When the user names a project or folder, find it with list_folder yourself instead of asking for the full path, then open_project it before reading its files." : "") +
      (isLead && chat ? '\n{"action":"call_meeting","topic":"..."}  (when the user wants the whole team to meet or discuss something together)' : "") +
      (chat && memory.length ? `\nRecent work by the team, oldest first:\n${recall(8)}` : "") +
      (chat ? '\nYou are talking with the user face to face. Answer in the "summary" of a finish action, in plain friendly language. Use other actions only when you need them to answer or the user asks you to do something.' : "");
    const msgs: Msg[] = prior ?? [
      { role: "system", content: system },
      { role: "user", content: `${context}\n\nTASK: ${task}`.trim() },
    ];
    if (chat) msgs[0].content = system; // picks up prompt edits made between messages
    else if (prior) msgs.push({ role: "user", content: "You were paused at a limit. Continue the task from where you left off, and finish when it is done." });
    const turnStart = chat ? msgs.length : 0;
    const paused = (reason: string) => ({ outcome: { done: false, reason } as StepOutcome, msgs });
    let lastSig = "";
    let repeats = 0;
    let errorsInRow = 0;
    const limit = maxStepRounds.value;
    // Small models sometimes refuse to run a command, or invent its output. They get one reminder before an answer counts.
    const canRun = agent.tools.includes("run_cmd");
    let remind = (canRun || (isLead && canTeam && !!runner)) && WANTS_COMMAND.test(task);
    const reminder = "You answered without running anything, so there is no real output yet. If you were asked to run a command, do it now by replying with only this: " +
      (canRun ? '{"action":"run_cmd","command":"<the command>"}' : `{"action":"assign","to":"${runner}","task":"Run this command and report its output: <the command>"}`) +
      ". If you were not asked to run one, use finish with your answer.";
    for (let round = 0; round < limit; round++) {
      if (taskRounds >= maxTaskRounds.value) return paused(`Reached the limit of ${maxTaskRounds.value} rounds for this task.`);
      taskRounds++;
      if (agent.consulted === "answer" && round === limit - 1) msgs.push({ role: "user", content: "Last turn: use finish now and answer with what you know." });
      compact(msgs);
      const reply = await ask(agent, msgs);
      msgs.push({ role: "assistant", content: reply });
      const act = extractJson(reply);
      let sig: string;
      let failed = false;
      const answering = !act || typeof act.action !== "string" ? !reply.includes('"action"') : act.action === "finish";
      if (remind && answering) {
        remind = false;
        msgs.push({ role: "user", content: reminder });
        continue;
      }
      if (!answering && act && ["run_cmd", "assign", "delegate", "ask_teammate"].includes(String(act.action))) remind = false;
      // small models often just talk back; in a chat that is a perfectly good answer
      if ((chat || agent.consulted === "answer") && (!act || typeof act.action !== "string") && !reply.includes('"action"')) return { outcome: { done: true, summary: chatText(reply) }, msgs };
      if (!act || typeof act.action !== "string") {
        sig = "invalid";
        failed = true;
        msgs.push({ role: "user", content: "Reply with one valid JSON action object only." });
      } else if (act.action === "finish") {
        const summary = typeof act.summary === "object" && act.summary ? readable(act.summary) : String(act.summary ?? "");
        return { outcome: { done: true, summary }, msgs };
      } else if (isLead && chat && act.action === "call_meeting") {
        calledMeeting = String(act.topic ?? "").trim() || task;
        return { outcome: { done: true, summary: "Everyone to the town hall. The meeting is starting." }, msgs };
      } else if (canTeam && (act.action === "ask_teammate" || (isLead ? act.action === "assign" || act.action === "delegate" || act.action === "send_back" : act.action === "send_back"))) {
        const counted = act.action === "ask_teammate" ? "RESULT:\nANSWER from" : "RESULT:\nDONE by";
        const asked = msgs.slice(turnStart).filter((m) => m.content.startsWith(counted)).length;
        const result = await consult(agent, act, asked, msgs.slice(turnStart));
        if (cancelled) throw new Error("Stopped");
        msgs.push({ role: "user", content: `RESULT:\n${result.slice(0, MAX_OUT)}` });
        failed = !result.startsWith("ANSWER") && !result.startsWith("DONE by");
        sig = `${act.action}|${String(act.to ?? "")}|${String(act.question ?? act.problem ?? act.task ?? "")}`;
        // a retry after a stop is wanted, so it does not count as repeating itself
        if (result.startsWith("TEAMMATE STOPPED")) sig += `|${msgs.length}`;
      } else if (act.action === "delegate" && canDelegate) {
        const used = msgs.slice(turnStart).filter((m) => m.content.startsWith("RESULT:\nHELPER")).length;
        const result = await delegate(agent, act, used);
        if (cancelled) throw new Error("Stopped");
        msgs.push({ role: "user", content: `RESULT:\n${result.slice(0, MAX_OUT)}` });
        failed = !result.startsWith("HELPER DONE");
        sig = `delegate|${String(act.to ?? "")}|${String(act.task ?? "")}`;
      } else if (isLead && (act.action === "list_folder" || act.action === "open_project")) {
        const path = String(act.path ?? "").trim();
        add("tool", `${act.action} ${path}`, agent.label);
        const result = await browseTool(agent, act.action, path);
        msgs.push({ role: "user", content: `RESULT:\n${result.slice(0, MAX_OUT)}` });
        failed = result.startsWith("ERROR") || result.startsWith("DENIED");
        sig = `${act.action}|${path}`;
        if (cancelled) throw new Error("Stopped");
      } else if (APP_ACTIONS.has(act.action) && agent.tools.includes("serverapp")) {
        const target = String(act.domain ?? act.id ?? act.name ?? "");
        add("tool", `${act.action} ${target}`, agent.label);
        setStatus(agent.label, `ServerApp: ${act.action.replace(/_/g, " ")} ${target}`, "working", "serverapp");
        const result = await runAppAction(act, {
          auto: autoApp.value,
          ask: (detail) => askApproval({ kind: "serverapp", agent: agent.label, detail }),
        });
        add("result", result.slice(0, 600), agent.label);
        msgs.push({ role: "user", content: `RESULT:\n${result.slice(0, MAX_OUT)}` });
        failed = result.startsWith("ERROR") || result.startsWith("DENIED");
        sig = `${act.action}|${target}|${result.slice(0, 60)}`;
        if (cancelled) throw new Error("Stopped");
      } else if (!agent.tools.includes(act.action as Tool)) {
        sig = `blocked:${act.action}`;
        failed = true;
        msgs.push({ role: "user", content: `RESULT:\nAction '${act.action}' is not allowed. Allowed: ${agent.tools.join(", ")}` });
      } else {
        add("tool", `${act.action} ${String(act.path ?? act.command ?? act.url ?? "")}`, agent.label);
        if (act.action === "write_file" || act.action === "run_cmd") {
          const detail = String(act.path ?? act.command ?? "");
          persist(() => commands.townAddEvent(saved(agent.id), String(act.action), detail));
        }
        const result = await runTool(agent, act);
        add("result", result.slice(0, 600), agent.label);
        msgs.push({ role: "user", content: `RESULT:\n${result.slice(0, MAX_OUT)}` });
        failed = result.startsWith("ERROR") || result.startsWith("DENIED");
        sig = `${act.action}|${String(act.path ?? act.command ?? act.url ?? "")}|${result.slice(0, 60)}`;
        if (cancelled) throw new Error("Stopped");
      }
      repeats = sig === lastSig ? repeats + 1 : 1;
      lastSig = sig;
      errorsInRow = failed ? errorsInRow + 1 : 0;
      checkpoint?.(msgs);
      if (repeats >= STALL_REPEATS) return paused(`Stuck: it repeated the same action ${STALL_REPEATS} times in a row.`);
      if (errorsInRow >= STALL_ERRORS) return paused(`Stuck: ${STALL_ERRORS} failed actions in a row.`);
    }
    return paused(`Reached ${limit} rounds in this step.`);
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
      `${spec.context}\nSpecialists:\n${JSON.stringify(specialists, null, 1)}\nProject files:\n${listing}\n${memory.length ? `Work already done:\n${recall(10)}\n` : ""}\nRequest: ${request}\n\n` +
      `Reply with JSON only: {"steps":[{"agent":"${spec.examples.assign}","task":"..."}]}. Max 12 steps: use 1 to 4 for a small change, and split a large feature into focused steps that one specialist can finish. ${spec.planRule}`;
    const data = extractJson(await ask(lead, [{ role: "system", content: lead.prompt.trim() }, { role: "user", content: prompt }]));
    const steps = (Array.isArray(data?.steps) ? data.steps : []) as { agent?: string; task?: string }[];
    const valid = steps.filter((s): s is { agent: AgentId; task: string } => !!s.task && agents.value.some((a) => a.id === s.agent && a.id !== "lead")).slice(0, 12);
    return valid.length ? valid : [{ agent: spec.standIn, task: request }];
  }

  /** Run the steps from `startIndex`. Returns false if a step paused at a limit (progress is kept for Continue). */
  async function execute(steps: { agent: AgentId; task: string }[], startIndex: number, earlierIn: string, prior?: Msg[]): Promise<boolean> {
    let earlier = earlierIn;
    let carried = prior;
    for (let i = startIndex; i < steps.length; i++) {
      const agent = agents.value.find((a) => a.id === steps[i].agent)!;
      add("step", `Step ${i + 1} of ${steps.length}: ${agent.label} — ${steps[i].task}${carried ? " (continuing)" : ""}`, agent.label);
      setStatus(agent.label, carried ? "Continuing" : "Starting");
      const at = (msgs: Msg[]): Resume => ({ steps, index: i, earlier, msgs });
      const { outcome, msgs } = await runAgent(agent, steps[i].task, earlier ? `Earlier steps:\n${earlier}` : "", carried, false, (m) => saveTask("running", at(m)));
      carried = undefined;
      if (!outcome.done) {
        resume.value = at(msgs);
        saveTask("paused", resume.value, outcome.reason);
        add("error", `Paused: ${outcome.reason} Press Continue to resume, or change the limits below.`, agent.label);
        note(agent.label, "paused", `${outcome.reason} Press Continue to resume.`);
        return false;
      }
      add("summary", outcome.summary, agent.label);
      remember(agent.id, steps[i].task, outcome.summary);
      say(agent.id, "agent", `Report on "${steps[i].task}":\n${outcome.summary || "Finished"}`);
      note(agent.label, "done", outcome.summary || "Finished");
      earlier += `- ${agent.id}: ${outcome.summary}\n`;
      if (steps.length > 1) add("plan", `Progress: ${i + 1} of ${steps.length} steps done`);
    }
    saveTask("done");
    return true;
  }

  /** Shared setup and teardown for a run or a continued run. */
  async function guarded(body: () => Promise<void>) {
    cancelled = false;
    running.value = true;
    taskRounds = 0;
    sendBacks = 0;
    try {
      await body();
    } catch (e) {
      add("error", toMessage(e));
      // Show the failure on the card of the agent that was working.
      const who = status.value?.agent;
      if (who) note(who, "error", cancelled ? "Stopped" : toMessage(e));
    } finally {
      // Agents that never got their turn are not "queued" any more, unless the run can be continued.
      if (!resume.value) notes.value = Object.fromEntries(Object.entries(notes.value).filter(([, n]) => n.phase !== "queued"));
      running.value = false;
      status.value = undefined;
      decide(false);
    }
  }

  /** `only` skips planning and sends the whole request to one specialist. */
  async function run(request: string, only?: AgentId) {
    if (running.value) return;
    log.value = [];
    notes.value = {};
    if (resume.value) saveTask("abandoned");
    resume.value = undefined;
    taskId = Array.from(crypto.getRandomValues(new Uint8Array(16)), (b) => b.toString(16).padStart(2, "0")).join("");
    taskRequest = request;
    await guarded(async () => {
      if (!only) setStatus(leadName(), "Planning the steps");
      if (!root.value) throw new Error("Choose a project folder first.");
      const steps = only ? [{ agent: only, task: request }] : await plan(request);
      add("plan", steps.map((s, i) => `${i + 1}. ${s.agent}: ${s.task}`).join("\n"));
      if (!only) note(leadName(), "done", `Planned ${steps.length} step${steps.length === 1 ? "" : "s"}`);
      for (const [i, s] of steps.entries()) {
        const label = agents.value.find((a) => a.id === s.agent)!.label;
        if (!notes.value[label]) note(label, "queued", `Step ${i + 1} of ${steps.length}: ${s.task}`);
      }
      if (await execute(steps, 0, "")) activity.record("success", `${useTownsStore().names[spec.id]}: the team finished a task`);
    });
  }

  /** Resume the step that stopped at a limit, with its conversation, then run the remaining steps. */
  async function continueRun() {
    const r = resume.value;
    if (!r || running.value) return;
    resume.value = undefined;
    add("note", "Continuing from where it paused");
    await guarded(async () => {
      if (await execute(r.steps, r.index, r.earlier, r.msgs)) activity.record("success", `${useTownsStore().names[spec.id]}: the team finished a task`);
    });
  }

  /** What has been said with each agent. Kept until the app closes. */
  const chats = ref<Record<AgentId, ChatLine[]>>({});
  const histories = new Map<AgentId, Msg[]>();
  /** Jobs the team has finished, oldest first: the shared memory every agent can draw on. */
  const memory: { agent: AgentId; task: string; summary: string }[] = [];
  const recall = (limit: number) => memory.slice(-limit).map((m) => `- ${m.agent}, "${m.task}": ${m.summary}`.slice(0, 400)).join("\n");
  function remember(agent: AgentId, task: string, summary: string) {
    memory.push({ agent, task, summary });
    if (memory.length > 50) memory.shift();
    persist(() => commands.townAddMemory(saved(agent), task, summary));
  }

  // ------------------------------------------------------------ the town database

  let saveFailed = false;
  /** Saving must never break a run: report the first failure and carry on in memory. */
  function persist(write: () => Promise<unknown>) {
    void Promise.resolve()
      .then(write)
      .catch((e) => {
        if (!saveFailed) add("note", `Progress is not being saved: ${toMessage(e)}`);
        saveFailed = true;
      });
  }
  let taskId = "";
  let taskRequest = "";
  function saveTask(status: "running" | "paused" | "done" | "abandoned", at?: Resume, reason = "") {
    if (!taskId) return;
    const data = at ? { ...at, request: taskRequest, root: root.value, reason } : { request: taskRequest };
    // a copy now, because the conversation keeps changing while the save is on its way
    const copy = JSON.parse(JSON.stringify(data));
    const id = taskId;
    persist(() => commands.townSaveTask(saved(id), status, copy));
  }

  interface Saved {
    messages: { agent: AgentId; from: ChatLine["from"]; text: string }[];
    agents: { agent: AgentId; history: Msg[] | null }[];
    memory: { agent: AgentId; task: string; summary: string }[];
    task: { id: string; status: "running" | "paused"; data: Resume & { request: string; root: string; reason: string } } | null;
  }
  /** Carry on from what was saved last time: chats, memory and any unfinished task. */
  async function restore() {
    const rows = (await commands.townLoad(spec.id)) as Saved | undefined;
    if (!rows?.messages) return;
    const lines: Record<AgentId, ChatLine[]> = {};
    for (const m of rows.messages) (lines[m.agent] ??= []).push({ from: m.from, text: m.text });
    chats.value = lines;
    for (const a of rows.agents) if (a.history?.length) histories.set(a.agent, a.history);
    memory.splice(0, memory.length, ...rows.memory);

    const t = rows.task;
    const known = (id: AgentId) => agents.value.some((a) => a.id === id);
    if (!t?.data?.msgs || running.value || !t.data.steps.slice(t.data.index).every((s) => known(s.agent))) return;
    const { steps, index, earlier, msgs, request, reason } = t.data;
    taskId = t.id;
    taskRequest = request;
    root.value = t.data.root || root.value;
    const closed = t.status === "running";
    if (closed) msgs.push({ role: "user", content: "The app was closed while you were working. Your last action may or may not have finished, so check before repeating it." });
    resume.value = { steps, index, earlier, msgs };
    const why = closed ? "The app was closed during this task." : reason;
    steps.slice(index).forEach((s, i) => {
      const label = agents.value.find((a) => a.id === s.agent)!.label;
      if (i === 0) note(label, "paused", `${why} Press Continue to resume.`);
      else if (!notes.value[label]) note(label, "queued", `Step ${index + i + 1} of ${steps.length}: ${s.task}`);
    });
    add("error", `${why} Press Continue to resume: ${request}`);
  }
  function say(id: AgentId, from: ChatLine["from"], text: string) {
    persist(() => commands.townAddMessage(saved(id), from, text));
    chats.value = { ...chats.value, [id]: [...(chats.value[id] ?? []), { from, text }] };
  }
  function clearChat(id: AgentId) {
    histories.delete(id);
    const rest = { ...chats.value };
    delete rest[id];
    chats.value = rest;
    persist(() => commands.townClearChat(saved(id)));
  }

  // ------------------------------------------------------------ chatting while the team works

  /** Agents answering you on the side, and what each is doing. They never touch the running task. */
  const asides = ref<Record<AgentId, string>>({});
  /** Which side chat is current per agent; Stop bumps it so a late reply is dropped. */
  const asideTurn = new Map<AgentId, number>();
  const LOOK_ACTIONS = new Set(["app_status", "dev_output", "site_log"]);

  /** Is this agent in the middle of the running work (as opposed to idle or waiting its turn)? */
  function isBusy(label: string): boolean {
    return running.value && ["working", "waiting"].includes(notes.value[label]?.phase ?? "");
  }
  function setAside(id: AgentId, text?: string) {
    const rest = { ...asides.value };
    if (text) rest[id] = text;
    else delete rest[id];
    asides.value = rest;
  }
  function stopAside(id: AgentId) {
    if (!asides.value[id]) return;
    asideTurn.set(id, (asideTurn.get(id) ?? 0) + 1);
    setAside(id);
    say(id, "error", "Stopped");
  }

  /** A read-only chat: the agent may look at files and status, but changes nothing while others work. */
  async function aside(agent: AgentDef, text: string) {
    const id = agent.id;
    const turn = (asideTurn.get(id) ?? 0) + 1;
    asideTurn.set(id, turn);
    const stale = () => asideTurn.get(id) !== turn;
    say(id, "you", text);
    setAside(id, "Thinking\u2026");

    const files = agent.tools.filter((t) => t === "list_dir" || t === "read_file");
    const app = agent.tools.includes("serverapp");
    const doing = Object.entries(notes.value).map(([who, n]) => `- ${who}: ${n.phase}, ${n.text}`.slice(0, 300)).join("\n");
    const system =
      `${identity(agent)}\n${agent.prompt.trim()}\n\n${spec.context}\n` +
      `Project folder: ${root.value || "none yet"}.\n` +
      "You are talking with the user while your teammates are working. Reply with EXACTLY ONE JSON object per turn.\nAvailable actions:\n" +
      files.map((t) => TOOL_HELP[t]).join("\n") +
      (app ? '\n{"action":"app_status"}\n{"action":"dev_output","domain":"blog.test"}\n{"action":"site_log","domain":"blog.test","source":"access|laravel|wordpress"}' : "") +
      '\n{"action":"finish","summary":"your answer, in plain friendly language"}\n' +
      "You cannot change files or run commands until the team is done. If the user asks for that, say you can do it once the current task finishes.\n" +
      (doing ? `What the team is doing right now:\n${doing}\n` : "") +
      (memory.length ? `Recent work by the team, oldest first:\n${recall(8)}` : "");

    const past = histories.get(id) ?? [];
    const msgs: Msg[] = [{ role: "system", content: system }, ...past.slice(1).slice(-30), { role: "user", content: text }];
    try {
      let answer = "I looked around but could not finish an answer. Ask me again in a moment.";
      for (let round = 0; round < maxStepRounds.value; round++) {
        let reply: string;
        try {
          reply = await commands.teamChat(agent.primary.provider, agent.primary.model, msgs);
        } catch {
          if (stale()) return;
          reply = await commands.teamChat(agent.fallback.provider, agent.fallback.model, msgs);
        }
        if (stale()) return;
        msgs.push({ role: "assistant", content: reply });
        const act = extractJson(reply);
        const kind = typeof act?.action === "string" ? act.action : "";
        if (!act || !kind) {
          answer = chatText(reply);
          break;
        }
        if (kind === "finish") {
          answer = (typeof act.summary === "object" && act.summary ? readable(act.summary) : String(act.summary ?? "")) || "(no answer)";
          break;
        }
        let result: string;
        try {
          const path = String(act.path ?? ".");
          if (kind === "list_dir" && files.includes("list_dir")) {
            setAside(id, `Looking in ${path}`);
            result = await commands.teamListDir(root.value, path);
          } else if (kind === "read_file" && files.includes("read_file")) {
            setAside(id, `Reading ${path}`);
            result = await commands.teamReadFile(root.value, path);
          } else if (app && LOOK_ACTIONS.has(kind)) {
            setAside(id, "Checking ServerApp");
            result = await runAppAction(act, { auto: false, ask: async () => false });
          } else {
            result = `DENIED: '${kind}' is not available while the team is working.`;
          }
        } catch (e) {
          result = `ERROR: ${toMessage(e)}`;
        }
        if (stale()) return;
        msgs.push({ role: "user", content: `RESULT:\n${result.slice(0, MAX_OUT)}` });
        setAside(id, "Thinking\u2026");
      }
      histories.set(id, msgs);
      const copy = JSON.parse(JSON.stringify(msgs));
      persist(() => commands.townSaveAgent(saved(id), copy));
      say(id, "agent", answer);
    } catch (e) {
      if (!stale()) say(id, "error", toMessage(e));
    } finally {
      if (!stale()) setAside(id);
    }
  }

  // ------------------------------------------------------------ town hall meetings

  /** What has been said at the table. `who` is an agent id, or "you". */
  const meeting = ref<{ who: AgentId; text: string; failed?: boolean }[]>([]);
  const speaking = ref<AgentId>();
  const meetingOpen = ref(false);
  let meetingTurn = 0;

  const nameOf = (who: AgentId) => (who === "you" ? "User" : (agents.value.find((a) => a.id === who)?.label ?? who));
  const minutes = () => meeting.value.filter((l) => !l.failed).slice(-30).map((l) => `${nameOf(l.who)}: ${l.text}`).join("\n");

  function stopMeeting() {
    meetingTurn++;
    speaking.value = undefined;
  }
  function clearMeeting() {
    stopMeeting();
    meeting.value = [];
    meetingTask.value = "";
  }

  /** A job the Lead proposed at the table, waiting for your go-ahead. */
  const meetingTask = ref("");

  const EVERYONE = /\b(everyone|everybody|all of you|each of you|you all|you guys|round the table)\b|^\s*team\b|\bteam\b[^.?!]*\bupdates?\b|\bupdates?\b[^.?!]*\bteam\b/i;
  const escapeRe = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  /** Is this agent spoken to, by name or by job? "Lead the way" is not the Lead. */
  function addressed(agent: AgentDef, text: string): boolean {
    const names = [agent.label, positionOf(agent)].filter(Boolean).map(escapeRe).join("|");
    return new RegExp(`(^|[\\s,@])(${names})(?=$|[\\s,:?!.'])`, "i").test(text);
  }

  /** What is really going on, so an update is not made up. */
  function statusNow(agent: AgentDef): string {
    const task = running.value && taskRequest ? `Running now: ${taskRequest}` : resume.value ? `Paused, waiting for Continue: ${taskRequest}` : "No task is running.";
    const mine = agent.id === "lead" ? Object.entries(notes.value) : Object.entries(notes.value).filter(([who]) => who === agent.label);
    const lines = mine.map(([who, n]) => `- ${who}: ${n.phase}, ${n.text}`.slice(0, 300)).join("\n");
    return `\nCurrent status. ${task.slice(0, 600)}\n${lines}${memory.length ? `\nRecently finished:\n${recall(8)}` : "\nNothing has been finished yet."}`;
  }

  /** One agent's turn at the table. Returns undefined if the meeting was stopped meanwhile. */
  async function sayAtTable(agent: AgentDef, instruction: string, turn: number): Promise<string | undefined> {
    speaking.value = agent.id;
    const messages = [
      {
        role: "system",
        content:
          `${identity(agent)}\n${agent.prompt.trim()}\n\n${spec.context}\nProject folder: ${root.value || "none chosen yet"}.\n` +
          "You are talking with the user and your teammates around a table in the town hall. This is a conversation: answer the user's latest message directly, follow on from what was said before, " +
          "and ask a question back when you need to know more. You cannot use tools here. Speak in plain friendly text, no JSON. State only facts from the status below or the conversation; if you do not know, say so.\n" +
          instruction +
          statusNow(agent),
      },
      { role: "user", content: `The conversation so far:\n${minutes()}\n\nYour turn, ${agent.label}.` },
    ];
    // the small local talk model, when one is set, keeps a whole table of answers quick
    const talk = talkModel.value.trim();
    const targets: ModelRef[] = [talk ? { provider: "ollama", model: talk } : agent.primary, agent.fallback];
    let error = "empty reply";
    for (const target of targets) {
      try {
        const reply = chatText(await commands.teamChat(target.provider, target.model, messages)).slice(0, 1500);
        if (turn !== meetingTurn) return undefined;
        if (reply) return reply;
      } catch (e) {
        error = toMessage(e);
        if (turn !== meetingTurn) return undefined;
      }
    }
    meeting.value.push({ who: agent.id, text: `Could not answer: ${error}`, failed: true });
    return "";
  }

  /**
   * Say something at the table. Whoever you name answers; "everyone" goes round the table;
   * otherwise the Lead answers and brings in the people who are needed. Nobody uses tools.
   */
  async function meet(text: string) {
    const topic = text.trim();
    if (!topic || speaking.value) return;
    const turn = ++meetingTurn;
    meeting.value.push({ who: "you", text: topic });
    meetingTask.value = "";

    const lead = agents.value.find((a) => a.id === "lead")!;
    const others = agents.value.filter((a) => a.id !== "lead");
    const named = EVERYONE.test(topic) ? [] : agents.value.filter((a) => addressed(a, topic));
    const round = EVERYONE.test(topic);
    const brief = "Answer in at most 3 short sentences, from your own job. Do not repeat what others said.";

    /** Speaks for one agent; false when the meeting was stopped. */
    async function hear(agent: AgentDef, instruction: string): Promise<boolean> {
      if (isBusy(agent.label)) {
        meeting.value.push({ who: agent.id, text: `I am busy working: ${notes.value[agent.label]?.text ?? "on a task"}` });
        return true;
      }
      const reply = await sayAtTable(agent, instruction, turn);
      if (reply) meeting.value.push({ who: agent.id, text: reply });
      return reply !== undefined;
    }
    /** The Lead's turn may end with lines that invite people or propose a job. */
    async function hearLead(instruction: string, mayInvite: boolean): Promise<AgentDef[] | undefined> {
      const help =
        "\nIf the user wants something done, or agrees to something that needs doing, end with a last line: TASK: <the whole job, with every detail needed>. The user decides whether to start it, so never claim it is already started." +
        (mayInvite ? `\nIf teammates know this better than you, end with a line: ASK: <their ids>. Ids: ${others.map((a) => (positionOf(a) ? `${a.id} (${a.label})` : a.id)).join(", ")}. Only those who are really needed.` : "");
      const reply = await sayAtTable(lead, instruction + help, turn);
      if (reply === undefined) return undefined;
      const job = /^\W*TASK:\s*([\s\S]+)$/im.exec(reply)?.[1]?.trim() ?? "";
      const ask = /^\W*ASK:\s*(.+)$/im.exec(reply)?.[1] ?? "";
      const said = reply.replace(/^\W*TASK:[\s\S]*$/im, "").replace(/^\W*ASK:.*$/im, "").trim();
      if (said || job) meeting.value.push({ who: "lead", text: said || "Here is what I suggest we do." });
      meetingTask.value = job.slice(0, 4000);
      return mayInvite ? others.filter((a) => ask.split(/[,;]/).some((n) => [a.id, a.label.toLowerCase()].includes(n.trim().toLowerCase().replace(/\.$/, "")))) : [];
    }

    if (named.length) {
      for (const a of named) {
        if (a.id === "lead") {
          if ((await hearLead("You were asked directly.", false)) === undefined) return;
        } else if (!(await hear(a, `You were asked directly. ${brief}`))) return;
      }
    } else if (round) {
      for (const a of others) if (!(await hear(a, `The user asked the whole team. ${brief} If it is not your area, say so in one sentence.`))) return;
      if ((await hearLead("Everyone has spoken. Sum up in a few sentences and say what happens next.", false)) === undefined) return;
      const summary = meeting.value[meeting.value.length - 1];
      if (summary?.who === "lead" && !summary.failed) remember("lead", `meeting about: ${topic.slice(0, 120)}`, summary.text);
    } else {
      const invited = await hearLead("Answer the user yourself, briefly. If they only opened the meeting, give a one or two sentence update and ask what they want to talk about.", true);
      if (invited === undefined) return;
      for (const a of invited) if (!(await hear(a, `The Lead brought you in. ${brief}`))) return;
    }
    speaking.value = undefined;
  }

  /** Start the proposed job, or hand over the whole discussion. */
  function actOnMeeting() {
    if (running.value || speaking.value || !meeting.value.length) return;
    const job = meetingTask.value || `Carry out what was agreed in this team meeting.\n\n${minutes().slice(-4000)}`;
    meetingTask.value = "";
    meetingOpen.value = false;
    void run(job);
  }

  /** Send one message to one agent. It may use its tools before answering. */
  /** A plain request for a meeting is obeyed without asking a model, which might miss it. */
  function asksForMeeting(text: string): boolean {
    const name = leadName().replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    return new RegExp(`^\\s*(?:(?:hey|hi|ok|okay)[, ]+)?(?:(?:lead|${name})[,: ]+)?(?:please |can you |could you |let'?s )?(?:call|have|hold|start|set up|schedule)(?: for)? (?:a |an |the )?(?:(?:team|town ?hall|quick) )*meeting\\b`, "i").test(text);
  }
  function openMeeting(topic: string) {
    meetingOpen.value = true;
    void meet(topic);
  }

  async function talk(id: AgentId, text: string) {
    const agent = agents.value.find((a) => a.id === id);
    if (!agent || !text.trim() || asides.value[id] || isBusy(agent.label)) return;
    if (id === "lead" && asksForMeeting(text)) {
      say(id, "you", text.trim());
      say(id, "agent", "Everyone to the town hall. The meeting is starting.");
      return openMeeting(text.trim());
    }
    if (running.value) return aside(agent, text.trim());
    say(id, "you", text.trim());
    await guarded(async () => {
      setStatus(agent.label, "Listening");
      const history = histories.get(id);
      // keep the system prompt and the most recent part of a long conversation
      if (history && history.length > 40) history.splice(1, history.length - 30);
      history?.push({ role: "user", content: text.trim() });
      try {
        const { outcome, msgs } = await runAgent(agent, text.trim(), "", history, true);
        histories.set(id, msgs);
        const copy = JSON.parse(JSON.stringify(msgs));
        persist(() => commands.townSaveAgent(saved(id), copy));
        const answer = outcome.done ? outcome.summary || "(no answer)" : `I had to stop. ${outcome.reason}`;
        say(id, "agent", answer);
        note(agent.label, "done", answer);
      } catch (e) {
        say(id, "error", cancelled ? "Stopped" : toMessage(e));
        throw e;
      }
    });
    const topic = calledMeeting;
    calledMeeting = "";
    if (topic) openMeeting(topic);
  }

  function isEdited(a: AgentDef): boolean {
    return !a.custom && a.prompt !== spec.agents.find((d) => d.id === a.id)?.prompt;
  }

  // without the desktop app there is nothing to restore
  void restore().catch(() => {});

  /** What you are typing in the task box, kept while you visit another town. */
  const draft = ref("");

  return { draft, defaults: spec.agents, placeholder: spec.placeholder, newPrompt: spec.newPrompt, meetingTask, meeting, speaking, meetingOpen, meet, stopMeeting, clearMeeting, actOnMeeting, chats, talk, asides, isBusy, stopAside, clearChat, helpers, maxStepRounds, maxTaskRounds, resume, continueRun, isEdited, saveAgent, removeAgent, agents, root, autoWrites, autoApp, talkModel, visit, keySet, log, running, approval, status, notes, refreshKey, setKey, reset, decide, stop, run, commandsRunning };
});

const teams = { dev: defineTeam(TOWN_SPECS.dev), research: defineTeam(TOWN_SPECS.research) };
/** A town's team; the town you are looking at unless you name one. Each keeps working while you are elsewhere. */
export function useTeamStore(town?: TownId) {
  const at = town ?? useTownsStore().active;
  return teams[at === "capital" ? "dev" : at](); // no team works in the capital
}
