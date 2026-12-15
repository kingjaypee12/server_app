<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { useRoute } from "vue-router";
import { ArrowLeft, Bot, Download, Play, Send, Sparkles } from "lucide-vue-next";
import BaseButton from "../components/common/BaseButton.vue";
import ConfirmDialog from "../components/common/ConfirmDialog.vue";
import EmptyState from "../components/common/EmptyState.vue";
import { useAiStore } from "../stores/ai";
import { useDatabasesStore } from "../stores/databases";
import { useQueryStore } from "../stores/query";
import { useServicesStore } from "../stores/services";
import type { SqlEngine } from "../services/repositories/types";

const route = useRoute();
const services = useServicesStore();
const dbs = useDatabasesStore();
const ai = useAiStore();
const q = useQueryStore();

const mariaRunning = computed(() => services.byId("mariadb")?.status === "running");
const pgRunning = computed(() => services.byId("postgresql")?.status === "running");
const ollamaRunning = computed(() => services.byId("ollama")?.status === "running");
const engineRunning = computed(() => (q.engine === "mariadb" ? mariaRunning.value : pgRunning.value));
const names = computed(() => (q.engine === "mariadb" ? dbs.names : dbs.pgNames));

watch(mariaRunning, (r) => { if (r) void dbs.load(); }, { immediate: true });
watch(pgRunning, (r) => { if (r) void dbs.loadPg(); }, { immediate: true });
watch(ollamaRunning, (r) => { if (r) void ai.load(); }, { immediate: true });

// Open from a database row: /query?engine=mariadb&db=blog. Otherwise keep the last choice.
{
  const e = route.query.engine;
  const d = route.query.db;
  if ((e === "mariadb" || e === "postgresql") && typeof d === "string") {
    q.engine = e;
    q.database = d;
  }
}

// Pick the first database once the list arrives, and fall back when the chosen one disappears.
watch(
  names,
  (list) => {
    if (list.length > 0 && !list.includes(q.database)) q.database = list[0];
  },
  { immediate: true },
);
function setEngine(e: SqlEngine) {
  q.engine = e;
  q.database = names.value[0] ?? "";
}
void q.loadSchema();

// The model list comes from Ollama; keep the saved choice only if it still exists.
watch(
  () => ai.models,
  (models) => {
    if (models.length && !models.some((m) => m.name === q.model)) q.model = models[0].name;
  },
  { immediate: true },
);

const dialectLabel = computed(() => (q.engine === "mariadb" ? "MariaDB" : "PostgreSQL"));
const summary = computed(() => {
  const r = q.result;
  if (!r) return "";
  if (r.message) return `${r.message} · ${r.elapsedMs} ms`;
  const shown = r.rows.length.toLocaleString();
  const total = r.totalRows.toLocaleString();
  return `${r.truncated ? `Showing first ${shown} of ${total} rows` : `${total} rows`} · ${r.elapsedMs} ms`;
});

function pickHistory(e: Event) {
  const el = e.target as HTMLSelectElement;
  if (el.value) q.sql = el.value;
  el.value = "";
}

// ------------------------------------------------------------------ AI chat
const draft = ref("");
const chatEnd = ref<HTMLElement | null>(null);
async function send() {
  const text = draft.value.trim();
  if (!text) return;
  draft.value = "";
  const sending = q.ask(text);
  await nextTick();
  chatEnd.value?.scrollIntoView({ block: "end" });
  await sending;
  await nextTick();
  chatEnd.value?.scrollIntoView({ block: "end" });
}

type Segment = { code: boolean; text: string };
/** Split a reply into prose and ```code``` blocks so code gets Insert / Run buttons. */
function segments(reply: string): Segment[] {
  const out: Segment[] = [];
  const re = /```[\w]*[ \t]*\r?\n([\s\S]*?)```/g;
  let last = 0;
  for (let m = re.exec(reply); m; m = re.exec(reply)) {
    if (m.index > last) out.push({ code: false, text: reply.slice(last, m.index) });
    out.push({ code: true, text: m[1].trim() });
    last = m.index + m[0].length;
  }
  if (last < reply.length) out.push({ code: false, text: reply.slice(last) });
  return out.filter((s) => s.text.trim());
}
function insert(code: string, run = false) {
  q.sql = code;
  if (run) void q.run();
}
</script>

<template>
  <div class="flex w-full flex-col gap-4 p-6">
    <!-- Toolbar -->
    <div class="flex flex-wrap items-center gap-2">
      <RouterLink to="/databases" class="inline-flex h-8 items-center gap-1.5 rounded-control px-2 text-[13px] text-text-secondary hover:bg-panel-hover hover:text-text-primary">
        <ArrowLeft :size="14" aria-hidden="true" /> Databases
      </RouterLink>
      <select
        :value="q.engine"
        aria-label="Database server"
        class="h-8 rounded-control border border-border-strong bg-app-bg px-2 text-[13px]"
        @change="setEngine(($event.target as HTMLSelectElement).value as SqlEngine)"
      >
        <option value="mariadb">MariaDB</option>
        <option value="postgresql">PostgreSQL</option>
      </select>
      <select
        v-model="q.database"
        aria-label="Database"
        class="h-8 min-w-40 rounded-control border border-border-strong bg-app-bg px-2 font-mono text-[13px]"
        :disabled="names.length === 0"
      >
        <option v-if="names.length === 0" value="">No databases</option>
        <option v-for="n in names" :key="n" :value="n">{{ n }}</option>
      </select>
      <select
        class="h-8 max-w-56 rounded-control border border-border-strong bg-app-bg px-2 text-[13px]"
        aria-label="Recent queries"
        :disabled="q.history.length === 0"
        @change="pickHistory"
      >
        <option value="">Recent queries</option>
        <option v-for="h in q.history" :key="h" :value="h">{{ h.replace(/\s+/g, " ").slice(0, 60) }}</option>
      </select>
      <span class="flex-1" />
      <BaseButton :disabled="!q.result?.columns.length || q.exporting" :loading="q.exporting" title="Re-runs the query and saves every row" @click="q.exportAs('csv')">
        <Download v-if="!q.exporting" :size="13" aria-hidden="true" /> CSV
      </BaseButton>
      <BaseButton :disabled="!q.result?.columns.length || q.exporting" title="Re-runs the query and saves every row" @click="q.exportAs('xlsx')">
        <Download :size="13" aria-hidden="true" /> Excel
      </BaseButton>
      <BaseButton variant="primary" :loading="q.running" :disabled="!q.canQuery || !q.sql.trim() || !engineRunning" title="Ctrl+Enter" @click="q.run()">
        <Play v-if="!q.running" :size="13" aria-hidden="true" /> Run
      </BaseButton>
    </div>

    <EmptyState
      v-if="!engineRunning"
      :icon="Sparkles"
      :title="`${dialectLabel} is not running`"
      description="Start it from the Databases page, then come back to run queries."
    />

    <div v-else class="grid min-h-0 grid-cols-[minmax(0,1fr)_22rem] items-start gap-4 max-xl:grid-cols-1">
      <!-- Editor + results -->
      <div class="flex min-w-0 flex-col gap-3">
        <textarea
          v-model="q.sql"
          rows="8"
          spellcheck="false"
          :placeholder="q.database ? `SELECT * FROM … (Ctrl+Enter to run)` : 'Create or pick a database first'"
          :aria-label="`SQL for ${q.database}`"
          class="w-full resize-y rounded-card border border-border-subtle bg-panel-bg p-3 font-mono text-[13px] leading-5 text-text-primary"
          @keydown.ctrl.enter.prevent="q.run()"
          @keydown.meta.enter.prevent="q.run()"
        />

        <div v-if="q.error" class="flex items-start gap-3 rounded-card bg-danger/10 p-3 text-xs text-danger" role="alert">
          <p class="flex-1 whitespace-pre-wrap">{{ q.error }}</p>
          <BaseButton v-if="ollamaRunning && q.model" size="sm" :disabled="q.thinking" @click="q.explainError()">
            <Sparkles :size="12" aria-hidden="true" /> Ask AI
          </BaseButton>
        </div>

        <section v-if="q.result" class="rounded-card border border-border-subtle bg-panel-bg">
          <div v-if="q.result.columns.length" class="max-h-[30rem] overflow-auto">
            <table class="w-full border-collapse text-left font-mono text-xs">
              <thead class="sticky top-0 bg-panel-hover">
                <tr>
                  <th v-for="c in q.result.columns" :key="c" class="border-b border-border-subtle px-3 py-2 font-semibold whitespace-nowrap">{{ c }}</th>
                </tr>
              </thead>
              <tbody>
                <tr v-for="(row, i) in q.result.rows" :key="i" class="odd:bg-app-bg/40">
                  <td v-for="(cell, j) in row" :key="j" class="max-w-80 truncate border-b border-border-subtle/50 px-3 py-1.5 whitespace-nowrap" :title="cell ?? 'NULL'">
                    <span v-if="cell === null" class="text-text-muted italic">NULL</span>
                    <template v-else>{{ cell }}</template>
                  </td>
                </tr>
              </tbody>
            </table>
            <p v-if="q.result.rows.length === 0" class="px-3 py-4 text-xs text-text-secondary">The query returned no rows.</p>
          </div>
          <p class="border-t border-border-subtle px-4 py-2 text-xs text-text-secondary first:border-t-0">{{ summary }}</p>
        </section>
      </div>

      <!-- AI console -->
      <aside class="flex h-[34rem] min-w-0 flex-col rounded-card border border-border-subtle bg-panel-bg max-xl:h-96" aria-label="AI assistant">
        <header class="flex items-center gap-2 border-b border-border-subtle px-4 py-2.5">
          <Bot :size="15" class="text-text-secondary" aria-hidden="true" />
          <h2 class="flex-1 text-[13px] font-semibold">Ask about {{ q.database || "your database" }}</h2>
          <select
            v-if="ai.models.length"
            v-model="q.model"
            aria-label="Model"
            class="h-7 max-w-36 rounded-control border border-border-strong bg-app-bg px-1.5 font-mono text-xs"
          >
            <option v-for="m in ai.models" :key="m.name" :value="m.name">{{ m.name }}</option>
          </select>
        </header>

        <div v-if="!ollamaRunning || ai.models.length === 0" class="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center text-xs text-text-secondary">
          <p v-if="!ollamaRunning">Ollama is not running. Start it to get SQL suggestions based on this database's tables.</p>
          <p v-else>Ollama has no models yet. Download one, for example <code class="font-mono">qwen2.5-coder:7b</code>.</p>
          <RouterLink to="/ai" class="text-accent-lime underline">Open AI Models</RouterLink>
        </div>

        <template v-else>
          <div class="flex flex-1 flex-col gap-3 overflow-y-auto p-4 text-[13px]">
            <p v-if="q.chat.length === 0" class="text-xs text-text-secondary">
              Ask for a query (“top 5 customers by number of orders”) or ask a question about your data (“how many school instruments are there?”).
              The assistant decides which. To answer, it runs read-only queries on <span class="font-mono">{{ q.database }}</span> and shows you which; it cannot change anything.
              Works best with a model that supports tools, such as <code class="font-mono">qwen2.5-coder:7b</code> or <code class="font-mono">llama3.1:8b</code>.
            </p>
            <p v-if="q.schemaError" class="text-xs text-danger">Could not read the table list: {{ q.schemaError }}</p>
            <div
              v-for="(m, i) in q.chat"
              :key="i"
              class="flex flex-col gap-2 rounded-card p-2.5"
              :class="m.role === 'user' ? 'self-end bg-accent-lime-soft' : m.error ? 'bg-danger/10 text-danger' : 'bg-app-bg'"
            >
              <template v-if="m.role === 'assistant' && !m.error">
                <template v-for="(s, k) in segments(m.content)" :key="k">
                  <div v-if="s.code" class="flex flex-col gap-1.5">
                    <pre class="overflow-x-auto rounded-control bg-panel-bg p-2 font-mono text-xs leading-5">{{ s.text }}</pre>
                    <div class="flex gap-1.5">
                      <BaseButton size="sm" @click="insert(s.text)">Insert</BaseButton>
                      <BaseButton size="sm" variant="primary" :disabled="!engineRunning" @click="insert(s.text, true)">Insert &amp; run</BaseButton>
                    </div>
                  </div>
                  <p v-else class="whitespace-pre-wrap">{{ s.text.trim() }}</p>
                </template>
              </template>
              <p v-else class="whitespace-pre-wrap">{{ m.content }}</p>
              <p v-if="m.error && /tool/i.test(m.content)" class="text-xs">Pick a model that supports tools, such as qwen2.5-coder:7b.</p>
              <ul v-if="m.steps?.length" class="flex flex-col gap-1 border-t border-border-subtle pt-2 text-[11px] text-text-secondary">
                <li v-for="(st, n) in m.steps" :key="n" class="flex items-start gap-1.5">
                  <span class="min-w-0 flex-1 font-mono break-words" :class="st.error ? 'text-danger' : ''">
                    {{ st.tool === "describe_table" ? "describe " : "" }}{{ st.input }} → {{ st.summary }}
                  </span>
                  <button v-if="st.tool === 'run_select' && !st.error" type="button" class="shrink-0 text-accent-lime underline" @click="insert(st.input)">Use</button>
                </li>
              </ul>
            </div>
            <p v-if="q.thinking" class="text-xs text-text-secondary">Thinking…</p>
            <span ref="chatEnd" />
          </div>
          <form class="flex items-end gap-2 border-t border-border-subtle p-3" @submit.prevent="send">
            <textarea
              v-model="draft"
              rows="2"
              placeholder="Ask for a query or a question about your data…"
              aria-label="Message to the assistant"
              class="min-h-0 flex-1 resize-none rounded-control border border-border-strong bg-app-bg p-2 text-[13px]"
              @keydown.enter.exact.prevent="send"
            />
            <BaseButton type="submit" variant="primary" :disabled="!draft.trim() || !q.database || q.thinking" aria-label="Send">
              <Send :size="13" aria-hidden="true" />
            </BaseButton>
          </form>
        </template>
      </aside>
    </div>

    <ConfirmDialog
      :open="q.pendingWrite !== undefined"
      title="Run a query that changes data?"
      :message="`This statement may change or delete data in ${q.database}, and it cannot be undone. Back up the database first if it matters.`"
      confirm-label="Run query"
      danger
      @confirm="q.confirmWrite()"
      @cancel="q.cancelWrite()"
    />
  </div>
</template>
