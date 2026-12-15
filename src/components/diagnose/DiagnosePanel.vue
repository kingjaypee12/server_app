<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { Bot, Check, FileEdit, Minus, Play, RotateCw, Send, Sparkles, Trash2, X } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import { useAiStore } from "../../stores/ai";
import { useDiagnoseStore } from "../../stores/diagnose";

/**
 * Floating chat assistant in the lower right corner: a round button that opens a chat window over the page.
 * It reads service state, site checks and logs; it changes nothing.
 */
const d = useDiagnoseStore();
const ai = useAiStore();

const draft = ref("");
const chatEnd = ref<HTMLElement | null>(null);
const input = ref<HTMLTextAreaElement | null>(null);

const SUGGESTIONS = [
  "Is anything failing right now?",
  "Why isn't one of my sites loading?",
  "Are there errors in the web server log?",
  "What is using port 80?",
];

function scrollToEnd() {
  void nextTick(() => chatEnd.value?.scrollIntoView({ block: "end" }));
}

async function send(text = draft.value) {
  const question = text.trim();
  if (!question) return;
  draft.value = "";
  const sending = d.ask(question);
  scrollToEnd();
  await sending;
  scrollToEnd();
}

// Questions can arrive from other pages ("Ask AI" buttons), so keep the view at the newest message.
watch(() => d.chat.length, scrollToEnd);
watch(
  () => d.open,
  (open) => {
    if (open) void nextTick(() => input.value?.focus());
  },
);

/** "service_logs" shows as "caddy log" style text: tool name in words, then what it looked at. */
const TOOL_LABEL: Record<string, string> = {
  list_services: "services",
  service_logs: "service log",
  list_sites: "sites",
  check_site: "site check",
  site_log: "site log",
  check_port: "port",
  read_config: "config",
  list_dir: "folder",
  read_file: "file",
  propose_start_service: "proposed start",
  propose_restart_service: "proposed restart",
  propose_start_dev_server: "proposed dev server",
  propose_file_edit: "proposed edit",
};
</script>

<template>
  <!-- Above the status bar (h-7) and below the toasts (z-50). -->
  <div class="pointer-events-none fixed right-4 bottom-10 z-40 flex flex-col items-end gap-3">
  <section
    v-if="d.open"
    class="pointer-events-auto flex h-[min(34rem,calc(100vh-8.5rem))] w-[min(24rem,calc(100vw-2rem))] flex-col overflow-hidden rounded-card border border-border-strong bg-panel-bg shadow-2xl"
    aria-label="Troubleshooting assistant"
    @keydown.esc="d.close()"
  >
    <header class="flex items-center gap-2 border-b border-border-subtle px-4 py-2.5">
      <Sparkles :size="15" class="text-accent-lime" aria-hidden="true" />
      <h2 class="flex-1 text-[13px] font-semibold">Assistant</h2>
      <select
        v-if="ai.models.length"
        v-model="d.model"
        aria-label="Model"
        class="h-7 max-w-32 rounded-control border border-border-strong bg-app-bg px-1.5 font-mono text-xs"
      >
        <option v-for="m in ai.models" :key="m.name" :value="m.name">{{ m.name }}</option>
      </select>
      <button
        type="button"
        class="grid size-7 place-items-center rounded-control text-text-secondary hover:bg-panel-hover disabled:opacity-40"
        aria-label="Clear conversation"
        title="Clear conversation"
        :disabled="d.chat.length === 0 || d.thinking"
        @click="d.clear()"
      >
        <Trash2 :size="14" aria-hidden="true" />
      </button>
      <button
        type="button"
        class="grid size-7 place-items-center rounded-control text-text-secondary hover:bg-panel-hover"
        aria-label="Minimize assistant"
        title="Minimize"
        @click="d.close()"
      >
        <Minus :size="15" aria-hidden="true" />
      </button>
    </header>

    <div v-if="!d.ready" class="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center text-xs text-text-secondary">
      <Bot :size="22" aria-hidden="true" />
      <p v-if="!d.ollamaRunning">Ollama is not running. Start it from the Services page to get help with problems in your environment.</p>
      <p v-else>Ollama has no models yet. Download one that supports tools, for example <code class="font-mono">qwen2.5-coder:7b</code>.</p>
      <RouterLink to="/ai" class="text-accent-lime underline" @click="d.close()">Open AI Models</RouterLink>
    </div>

    <template v-else>
      <div class="flex flex-1 flex-col gap-3 overflow-y-auto p-4 text-[13px]" aria-live="polite">
        <div v-if="d.chat.length === 0" class="flex flex-col gap-3">
          <p class="text-xs text-text-secondary">
            Describe a problem, or pick one below. The assistant looks at your services, sites, ports, config files and logs to find the cause,
            and shows you what it looked at. It can only read: it never starts, stops or changes anything.
          </p>
          <div class="flex flex-col items-start gap-1.5">
            <button
              v-for="s in SUGGESTIONS"
              :key="s"
              type="button"
              class="rounded-control border border-border-strong px-2.5 py-1.5 text-left text-xs hover:bg-panel-hover"
              @click="send(s)"
            >
              {{ s }}
            </button>
          </div>
        </div>

        <div
          v-for="(m, i) in d.chat"
          :key="i"
          class="flex flex-col gap-2 rounded-card p-2.5"
          :class="m.role === 'user' ? 'self-end bg-accent-lime-soft' : m.error ? 'bg-danger/10 text-danger' : 'bg-app-bg'"
        >
          <p class="whitespace-pre-wrap break-words">{{ m.content }}</p>
          <p v-if="m.error && /tool/i.test(m.content)" class="text-xs">Pick a model that supports tools, such as qwen2.5-coder:7b.</p>
          <!-- Fixes the assistant proposes. Nothing happens until the user clicks Apply. -->
          <div v-for="(fix, k) in m.actions ?? []" :key="k" class="flex flex-col gap-2 rounded-control border border-border-strong bg-panel-bg p-2.5">
            <div class="flex items-center gap-2">
              <FileEdit v-if="fix.kind === 'edit_file'" :size="14" class="shrink-0 text-accent-lime" aria-hidden="true" />
              <RotateCw v-else-if="fix.kind === 'restart_service'" :size="14" class="shrink-0 text-accent-lime" aria-hidden="true" />
              <Play v-else :size="14" class="shrink-0 text-accent-lime" aria-hidden="true" />
              <span class="min-w-0 flex-1 truncate text-[13px] font-medium" :title="fix.kind === 'edit_file' ? fix.path : undefined">{{ d.fixTitle(fix) }}</span>
            </div>
            <p v-if="fix.reason" class="text-xs text-text-secondary">{{ fix.reason }}</p>
            <template v-if="fix.kind === 'edit_file'">
              <p class="truncate font-mono text-[11px] text-text-muted" :title="fix.path">{{ fix.path }}</p>
              <pre class="max-h-40 overflow-auto rounded-control bg-app-bg p-2 font-mono text-[11px] leading-4 whitespace-pre-wrap break-words"><span class="block text-danger">- {{ fix.find }}</span><span class="block text-success">+ {{ fix.replace }}</span></pre>
            </template>
            <div v-if="fix.state === 'pending'" class="flex gap-1.5">
              <BaseButton size="sm" variant="primary" :disabled="d.thinking" @click="d.apply(m, fix)">Apply</BaseButton>
              <BaseButton size="sm" variant="ghost" @click="d.dismiss(m, fix)">Dismiss</BaseButton>
            </div>
            <p v-else-if="fix.state === 'applying'" class="text-xs text-text-secondary">Applying…</p>
            <p v-else-if="fix.state === 'done'" class="flex items-start gap-1 text-xs text-success">
              <Check :size="13" class="mt-px shrink-0" aria-hidden="true" />
              <span class="min-w-0 break-words">Done<template v-if="fix.kind === 'edit_file' && fix.message">. Original saved as <span class="font-mono">{{ fix.message }}</span></template><template v-else-if="fix.kind === 'start_dev_server'">. {{ fix.message }}</template></span>
            </p>
            <p v-else-if="fix.state === 'failed'" class="text-xs break-words text-danger">Failed: {{ fix.message }}</p>
            <p v-else class="text-xs text-text-muted">Dismissed</p>
          </div>
          <details v-if="m.steps?.length" class="border-t border-border-subtle pt-2 text-[11px] text-text-secondary">
            <summary class="cursor-pointer select-none">Looked at {{ m.steps.length }} {{ m.steps.length === 1 ? "thing" : "things" }}</summary>
            <ul class="mt-1.5 flex flex-col gap-1">
              <li v-for="(st, n) in m.steps" :key="n" class="font-mono break-words" :class="st.error ? 'text-danger' : ''">
                {{ TOOL_LABEL[st.tool] ?? st.tool }}<template v-if="st.input"> {{ st.input }}</template> → {{ st.summary }}
              </li>
            </ul>
          </details>
        </div>
        <p v-if="d.thinking" class="text-xs text-text-secondary">Looking into it…</p>
        <span ref="chatEnd" />
      </div>

      <form class="flex items-end gap-2 border-t border-border-subtle p-3" @submit.prevent="send()">
        <textarea
          ref="input"
          v-model="draft"
          rows="2"
          placeholder="What is going wrong?"
          aria-label="Message to the troubleshooting assistant"
          class="min-h-0 flex-1 resize-none rounded-control border border-border-strong bg-app-bg p-2 text-[13px]"
          @keydown.enter.exact.prevent="send()"
        />
        <BaseButton type="submit" variant="primary" :disabled="!draft.trim() || d.thinking" aria-label="Send">
          <Send :size="13" aria-hidden="true" />
        </BaseButton>
      </form>
    </template>
  </section>

  <button
    type="button"
    class="pointer-events-auto relative grid size-12 place-items-center rounded-full bg-accent-lime text-app-bg shadow-lg transition-transform hover:scale-105 focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-accent-lime"
    :aria-label="d.open ? 'Close troubleshooting assistant' : 'Open troubleshooting assistant'"
    :aria-expanded="d.open"
    :title="d.open ? 'Close assistant' : 'Ask the assistant'"
    @click="d.toggle()"
  >
    <X v-if="d.open" :size="20" aria-hidden="true" />
    <Sparkles v-else :size="20" aria-hidden="true" />
    <span v-if="d.unread && !d.open" class="absolute top-0.5 right-0.5 size-3 rounded-full border-2 border-app-bg bg-danger" aria-hidden="true" />
  </button>
  </div>
</template>
