import { defineStore } from "pinia";
import { computed, ref, watch } from "vue";
import { useNotifications } from "../composables/useNotifications";
import { repositories } from "../services/repositories";
import type { AgentStep, ChatMessage, ExportFormat, QueryResult, SchemaTable, SqlEngine } from "../services/repositories/types";
import { toMessage } from "../services/tauri/commands";

const HISTORY_KEY = "serverapp.query.history";
const MODEL_KEY = "serverapp.query.model";

const HISTORY_MAX = 20;
/** Schema text sent to the model is capped so small local models keep their context window. */
const SCHEMA_CHARS = 6000;

export interface ChatEntry {
  role: "user" | "assistant";
  content: string;
  /** Set on assistant replies that failed, so the UI can style them as errors. */
  error?: boolean;
  /** Queries the assistant ran itself (when it looked something up). */
  steps?: AgentStep[];
}

function loadHistory(): string[] {
  try {
    const v = JSON.parse(localStorage.getItem(HISTORY_KEY) ?? "[]");
    return Array.isArray(v) ? v.filter((s): s is string => typeof s === "string").slice(0, HISTORY_MAX) : [];
  } catch {
    return [];
  }
}

/** First fenced code block of a reply (```sql ... ```), without the fences. */
export function extractSql(reply: string): string | undefined {
  const m = /```(?:sql|mysql|postgresql|pgsql)?[ \t]*\r?\n([\s\S]*?)```/i.exec(reply);
  return m?.[1]?.trim() || undefined;
}

/** `users(id bigint, name text)` per table, tables the question mentions first, cut at SCHEMA_CHARS. */
export function schemaPrompt(tables: SchemaTable[], question: string): string {
  const q = question.toLowerCase();
  const mentioned = (t: SchemaTable) => q.includes(t.name.toLowerCase());
  const ordered = [...tables.filter(mentioned), ...tables.filter((t) => !mentioned(t))];
  let out = "";
  for (const t of ordered) {
    const line = `${t.name}(${t.columns.map((c) => `${c.name} ${c.type}`).join(", ")})\n`;
    if (out.length + line.length > SCHEMA_CHARS) break;
    out += line;
  }
  return out.trim();
}

/** The SQL editor, results, export and the Ollama chat for the selected database. */
export const useQueryStore = defineStore("query", () => {
  const { notify } = useNotifications();

  const engine = ref<SqlEngine>("mariadb");
  const database = ref("");
  const sql = ref("");
  const result = ref<QueryResult | undefined>();
  const error = ref<string | undefined>();
  const running = ref(false);
  const exporting = ref(false);
  /** SQL waiting for the user to confirm because it changes data. */
  const pendingWrite = ref<string | undefined>();
  const history = ref<string[]>(loadHistory());

  const schema = ref<SchemaTable[]>([]);
  const schemaError = ref<string | undefined>();
  let schemaToken = 0;

  async function loadSchema() {
    const token = ++schemaToken;
    schema.value = [];
    schemaError.value = undefined;
    if (!database.value) return;
    try {
      const s = await repositories.query.schema(engine.value, database.value);
      if (token === schemaToken) schema.value = s;
    } catch (e) {
      if (token === schemaToken) schemaError.value = toMessage(e);
    }
  }

  /** Switching database clears the previous result and chat: both belong to the old schema. */
  watch([engine, database], () => {
    result.value = undefined;
    error.value = undefined;
    chat.value = [];
    void loadSchema();
  });

  function remember(text: string) {
    history.value = [text, ...history.value.filter((h) => h !== text)].slice(0, HISTORY_MAX);
    try {
      localStorage.setItem(HISTORY_KEY, JSON.stringify(history.value));
    } catch {
      /* storage full or unavailable: history is a convenience only */
    }
  }

  async function execute(text: string) {
    running.value = true;
    error.value = undefined;
    try {
      result.value = await repositories.query.run(engine.value, database.value, text);
      remember(text);
    } catch (e) {
      result.value = undefined;
      error.value = toMessage(e);
    } finally {
      running.value = false;
    }
  }

  /** Run the editor's SQL. Statements that change data wait for `confirmWrite()` first. */
  async function run() {
    const text = sql.value.trim();
    if (!text || !database.value || running.value) return;
    if (!(await repositories.query.isReadOnly(text))) {
      pendingWrite.value = text;
      return;
    }
    await execute(text);
  }

  async function confirmWrite() {
    const text = pendingWrite.value;
    pendingWrite.value = undefined;
    if (text) await execute(text);
  }

  function cancelWrite() {
    pendingWrite.value = undefined;
  }

  async function exportAs(format: ExportFormat) {
    const text = sql.value.trim();
    if (!text || !database.value || exporting.value) return;
    const dest = await repositories.query.pickExportFile(format, database.value);
    if (!dest) return;
    exporting.value = true;
    try {
      const rows = await repositories.query.export(engine.value, database.value, text, format, dest);
      notify("success", `Exported ${rows.toLocaleString()} rows to ${dest}`);
    } catch (e) {
      notify("error", `Export failed: ${toMessage(e)}`);
    } finally {
      exporting.value = false;
    }
  }

  // ------------------------------------------------------------------ AI chat
  const chat = ref<ChatEntry[]>([]);
  const thinking = ref(false);
  const model = ref(localStorage.getItem(MODEL_KEY) ?? "");
  watch(model, (m) => {
    try {
      localStorage.setItem(MODEL_KEY, m);
    } catch {
      /* ignore */
    }
  });

  /**
   * One assistant for both jobs: it decides from the message whether to hand back a query to run or to
   * look the data up itself and answer in words. Its tools are read-only (see agent.rs).
   */
  function systemPrompt(question: string): ChatMessage {
    const dialect = engine.value === "mariadb" ? "MariaDB (MySQL syntax, backtick identifiers)" : "PostgreSQL (double-quoted identifiers)";
    const tables = schemaPrompt(schema.value, question);
    return {
      role: "system",
      content:
        `You are an assistant inside a local database tool. The user is connected to the ${dialect} database "${database.value}".\n` +
        `Decide what the user wants:\n` +
        `- If they ask for a query, SQL, or how to get something (for example "write a query", "show me all ..."), reply with ONE query in a single \`\`\`sql code block and at most two short sentences. ` +
        `You may use your tools first to check names or data so the query is right.\n` +
        `- If they ask a question about the data (for example "how many ...", "who has ...", "what is the total ..."), find the answer with run_select and reply in one or two plain sentences. Do not paste SQL unless asked. Never guess numbers or names.\n` +
        `You can only read data: use SELECT, SHOW, DESCRIBE or EXPLAIN, prefer COUNT, SUM, GROUP BY and LIMIT, and if a query fails read the error and try again. ` +
        `Do not write INSERT, UPDATE, DELETE, DROP or ALTER unless the user clearly asks for it, and then only as a query for them to review, never run by you.\n\n` +
        (tables ? `Schema:\n${tables}` : "Schema: (not available, use describe_table)"),
    };
  }

  /** Send the conversation so far plus `question`. Resolves when the reply has been added. */
  async function ask(question: string) {
    const text = question.trim();
    if (!text || !model.value || !database.value || thinking.value) return;
    chat.value.push({ role: "user", content: text });
    thinking.value = true;
    try {
      // Keep only the last few turns: small models lose track of long chats and the schema matters more.
      const recent: ChatMessage[] = chat.value
        .filter((m) => !m.error)
        .slice(-7)
        .map((m) => ({ role: m.role, content: m.content }));
      const r = await repositories.ai.agentChat(engine.value, database.value, model.value, [systemPrompt(text), ...recent]);
      chat.value.push({ role: "assistant", content: r.content.trim() || "(the model sent an empty reply)", steps: r.steps });
    } catch (e) {
      chat.value.push({ role: "assistant", content: toMessage(e), error: true });
    } finally {
      thinking.value = false;
    }
  }

  /** Ask the model to explain the last failed query. */
  async function explainError() {
    if (!error.value) return;
    await ask(`This query failed:\n${sql.value.trim()}\n\nError: ${error.value}\n\nExplain what is wrong and give a corrected query.`);
  }

  const canQuery = computed(() => database.value !== "");

  return {
    engine, database, sql, result, error, running, exporting, pendingWrite, history, schema, schemaError, canQuery,
    chat, thinking, model, loadSchema, run, confirmWrite, cancelWrite, exportAs, ask, explainError,
  };
});
