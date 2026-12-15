<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { ArrowDown, Copy, Eraser, FolderOpen, Pause, Play, ScrollText, Search } from "lucide-vue-next";
import BaseButton from "../components/common/BaseButton.vue";
import EmptyState from "../components/common/EmptyState.vue";
import ErrorState from "../components/common/ErrorState.vue";
import LoadingState from "../components/common/LoadingState.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import { toMessage } from "../services/tauri/commands";
import { useNotifications } from "../composables/useNotifications";
import { useServicesStore } from "../stores/services";

const services = useServicesStore();
const { notify } = useNotifications();

type Severity = "error" | "warning" | "info" | "debug";

const sourceId = ref<string | undefined>();
const severity = ref<Severity | "all">("all");
const query = ref("");
const paused = ref(false);

const text = ref("");
const loadError = ref<string | undefined>();
const loadedOnce = ref(false);
/** Last line that was visible when the user pressed Clear; older lines stay hidden. */
const clearedAfter = ref<string | undefined>();

// Only services that have been installed can have logs.
const sources = computed(() => services.services.filter((s) => s.status !== "not_installed" && s.status !== "installing"));
const source = computed(() => sources.value.find((s) => s.id === sourceId.value));

watch(
  sources,
  (list) => {
    if (!sourceId.value || !list.some((s) => s.id === sourceId.value)) sourceId.value = list[0]?.id;
  },
  { immediate: true },
);

/** Severity is guessed from the text: log formats differ between programs. */
function levelOf(line: string): Severity {
  if (/\b(error|fatal|critical|emerg|alert|panic)\b/i.test(line)) return "error";
  if (/\bwarn(ing)?\b/i.test(line)) return "warning";
  if (/\bdebug\b/i.test(line)) return "debug";
  return "info";
}

const allLines = computed(() => {
  const lines = text.value.split(/\r?\n/);
  while (lines.length && lines[lines.length - 1] === "") lines.pop();
  if (clearedAfter.value !== undefined) {
    const at = lines.lastIndexOf(clearedAfter.value);
    if (at >= 0) return lines.slice(at + 1);
  }
  return lines;
});

const visible = computed(() => {
  const q = query.value.trim().toLowerCase();
  return allLines.value
    .map((line, i) => ({ i, line, level: levelOf(line) }))
    .filter((l) => (severity.value === "all" || l.level === severity.value) && (!q || l.line.toLowerCase().includes(q)));
});

const LEVEL_CLASS: Record<Severity, string> = {
  error: "text-danger",
  warning: "text-warning",
  info: "text-text-secondary",
  debug: "text-text-muted",
};

// Scrolling: follow new lines only while the user is at the bottom.
const scroller = ref<HTMLElement | null>(null);
const atBottom = ref(true);
const newBelow = ref(false);

function onScroll() {
  const el = scroller.value;
  if (!el) return;
  atBottom.value = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  if (atBottom.value) newBelow.value = false;
}
async function jumpToLatest() {
  await nextTick();
  if (scroller.value) scroller.value.scrollTop = scroller.value.scrollHeight;
  atBottom.value = true;
  newBelow.value = false;
}

async function refresh() {
  const id = sourceId.value;
  if (!id) return;
  try {
    const next = await services.readLogs(id);
    if (id !== sourceId.value) return; // user switched source while loading
    const grew = next !== text.value;
    text.value = next;
    loadError.value = undefined;
    if (grew) {
      if (atBottom.value) await jumpToLatest();
      else newBelow.value = true;
    }
  } catch (e) {
    loadError.value = toMessage(e);
  } finally {
    loadedOnce.value = true;
  }
}

let timer: number | undefined;
function schedule() {
  window.clearInterval(timer);
  timer = window.setInterval(() => {
    if (!paused.value && !document.hidden) void refresh();
  }, 2000);
}
watch(
  sourceId,
  () => {
    text.value = "";
    clearedAfter.value = undefined;
    loadError.value = undefined;
    loadedOnce.value = false;
    atBottom.value = true;
    void refresh().then(jumpToLatest);
    schedule();
  },
  { immediate: true },
);
onBeforeUnmount(() => window.clearInterval(timer));

function clearView() {
  // Hides what is on screen only. The log file on disk is not touched.
  clearedAfter.value = allLines.value[allLines.value.length - 1];
}

async function copyVisible() {
  try {
    await navigator.clipboard.writeText(visible.value.map((l) => l.line).join("\n"));
    notify("success", `Copied ${visible.value.length} line${visible.value.length === 1 ? "" : "s"}`);
  } catch {
    notify("error", "Could not copy to the clipboard");
  }
}

const selectClass = "h-8 rounded-control border border-border-strong bg-app-bg px-2 text-[13px] text-text-primary";
</script>

<template>
  <Teleport to="#header-actions">
    <BaseButton :disabled="!source" @click="paused = !paused">
      <Play v-if="paused" :size="13" aria-hidden="true" />
      <Pause v-else :size="13" aria-hidden="true" />
      {{ paused ? "Resume" : "Pause" }}
    </BaseButton>
  </Teleport>

  <PageContainer>
    <LoadingState v-if="services.loading" label="Reading your services…" />
    <ErrorState
      v-else-if="services.loadError && services.services.length === 0"
      title="Could not read your services"
      :message="services.loadError"
      @retry="services.load()"
    />
    <div v-else-if="sources.length === 0" class="rounded-card border border-border-subtle bg-panel-bg">
      <EmptyState
        :icon="ScrollText"
        title="No logs yet"
        description="Logs appear here once a service is installed and has been started."
      />
    </div>

    <div v-else class="flex flex-col gap-3">
      <div class="flex flex-wrap items-center gap-2">
        <select v-model="sourceId" aria-label="Log source" :class="selectClass">
          <option v-for="s in sources" :key="s.id" :value="s.id">{{ s.name }}</option>
        </select>
        <select v-model="severity" aria-label="Severity" :class="selectClass">
          <option value="all">All severities</option>
          <option value="error">Error</option>
          <option value="warning">Warning</option>
          <option value="info">Info</option>
          <option value="debug">Debug</option>
        </select>
        <div class="relative min-w-48 flex-1">
          <Search :size="14" class="pointer-events-none absolute top-2.5 left-2.5 text-text-muted" aria-hidden="true" />
          <input v-model="query" type="search" placeholder="Search log lines" aria-label="Search log lines" :class="[selectClass, 'w-full pl-8']" />
        </div>
        <BaseButton :disabled="visible.length === 0" title="Copy the lines shown" @click="copyVisible"><Copy :size="13" aria-hidden="true" /> Copy</BaseButton>
        <BaseButton :disabled="allLines.length === 0" title="Hides the lines on screen. The log file is not changed." @click="clearView"><Eraser :size="13" aria-hidden="true" /> Clear view</BaseButton>
        <BaseButton :disabled="!source?.logPath" title="Show the log file in Explorer" @click="services.reveal(source?.logPath)"><FolderOpen :size="13" aria-hidden="true" /> Open location</BaseButton>
      </div>

      <div class="relative">
        <div
          ref="scroller"
          class="h-[min(32rem,calc(100vh-14rem))] overflow-auto rounded-card border border-border-subtle bg-sidebar-bg p-3"
          role="log"
          aria-live="off"
          :aria-label="`${source?.name} log`"
          @scroll="onScroll"
        >
          <ErrorState v-if="loadError" title="Could not read the log" :message="loadError" @retry="refresh()" />
          <LoadingState v-else-if="!loadedOnce" label="Reading log…" />
          <EmptyState
            v-else-if="allLines.length === 0"
            compact
            :icon="ScrollText"
            :title="clearedAfter !== undefined ? 'View cleared' : 'Nothing logged yet'"
            :description="clearedAfter !== undefined ? 'New output appears here. The log file was not changed.' : 'Output appears here once the service has been started.'"
          />
          <EmptyState v-else-if="visible.length === 0" compact :icon="Search" title="No lines match" description="Change the severity or search filter." />
          <ol v-else class="font-mono text-xs leading-5">
            <li v-for="l in visible" :key="l.i" class="flex gap-3 whitespace-pre-wrap break-all">
              <span class="w-14 shrink-0 text-[10px] tracking-wide uppercase" :class="LEVEL_CLASS[l.level]">{{ l.level }}</span>
              <span :class="l.level === 'info' || l.level === 'debug' ? 'text-text-secondary' : LEVEL_CLASS[l.level]">{{ l.line }}</span>
            </li>
          </ol>
        </div>
        <button
          v-if="newBelow"
          type="button"
          class="absolute right-4 bottom-4 flex items-center gap-1.5 rounded-full bg-accent-lime-strong px-3 py-1.5 text-xs font-semibold text-app-bg shadow-lg hover:bg-accent-lime"
          @click="jumpToLatest"
        >
          <ArrowDown :size="13" aria-hidden="true" /> Jump to latest
        </button>
      </div>
      <p class="text-xs text-text-secondary">
        Showing the end of the log file{{ paused ? " (updates paused)" : ", refreshed every 2 seconds" }}. Severity is guessed from each line's text.
      </p>
    </div>
  </PageContainer>
</template>
