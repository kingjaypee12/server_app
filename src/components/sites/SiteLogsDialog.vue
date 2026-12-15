<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { FolderOpen, Sparkles, X } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import CopyButton from "../common/CopyButton.vue";
import { repositories } from "../../services/repositories";
import type { SiteLogSource } from "../../services/repositories/types";
import { toMessage } from "../../services/tauri/commands";
import { useDiagnoseStore } from "../../stores/diagnose";
import { useServicesStore } from "../../stores/services";
import type { SiteSummary } from "../../types/site";

/** One site's logs, refreshed while open: what the web server served, plus Laravel's own log. */
const props = defineProps<{ site: SiteSummary }>();
const emit = defineEmits<{ close: [] }>();

const services = useServicesStore();
const diagnose = useDiagnoseStore();
const dialog = ref<HTMLDialogElement | null>(null);
const scroller = ref<HTMLElement | null>(null);

const tabs = computed(() => {
  const list: { id: SiteLogSource; label: string }[] = [{ id: "access", label: "Requests" }];
  if (props.site.type === "laravel") list.push({ id: "laravel", label: "Laravel log" });
  if (props.site.type === "php") list.push({ id: "wordpress", label: "WordPress log" });
  return list;
});
const source = ref<SiteLogSource>("access");
const text = ref("");
const path = ref<string | undefined>();
const error = ref<string | undefined>();
const loaded = ref(false);
let stick = true;
let timer: number | undefined;

async function refresh() {
  try {
    const r = await repositories.sites.log(props.site.domain, source.value);
    text.value = r.text;
    path.value = r.path;
    error.value = undefined;
  } catch (e) {
    error.value = toMessage(e);
  } finally {
    loaded.value = true;
  }
  if (stick) {
    await nextTick();
    if (scroller.value) scroller.value.scrollTop = scroller.value.scrollHeight;
  }
}

function onScroll() {
  const el = scroller.value;
  if (el) stick = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
}

watch(source, () => {
  text.value = "";
  loaded.value = false;
  stick = true;
  void refresh();
});

onMounted(() => {
  dialog.value?.showModal();
  void refresh();
  timer = window.setInterval(() => void refresh(), 2000);
});
onBeforeUnmount(() => window.clearInterval(timer));

/** The dialog is modal and would cover the panel, so close it first. */
function askAi() {
  const log = source.value === "laravel" ? "Laravel log" : source.value === "wordpress" ? "WordPress debug log" : "request log";
  emit("close");
  diagnose.openWith(`Read the ${log} (source ${source.value}) of ${props.site.domain}. Are there errors? Explain what they mean and what I should do.`);
}

const empty = computed(() =>
  source.value === "laravel"
    ? "No Laravel log yet. It appears here when the app logs something (storage/logs)."
    : source.value === "wordpress"
      ? "No WordPress log yet. It appears here when WordPress logs a PHP error or notice (wp-content/debug.log, needs WP_DEBUG_LOG on)."
      : props.site.type === "proxy"
      ? "No requests logged yet. Open the site; the output of the dev server itself is in its terminal tab."
      : "No requests logged yet. Open the site in your browser and they show up here. Restart the web server once if this site was added before logs existed.",
);
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto h-[min(34rem,85vh)] w-[min(52rem,92vw)] flex-col rounded-card border border-border-subtle bg-panel-bg p-0 text-text-primary backdrop:bg-black/60 open:flex"
    @cancel.prevent="emit('close')"
  >
    <header class="flex items-center gap-2 border-b border-border-subtle px-4 py-3">
      <h2 class="flex-1 truncate text-[15px] font-semibold">{{ site.domain }} logs</h2>
      <BaseButton size="sm" @click="askAi"><Sparkles :size="13" aria-hidden="true" /> Ask AI</BaseButton>
      <CopyButton :text="text" label="Copy log" />
      <BaseButton v-if="path" size="sm" @click="services.reveal(path)">
        <FolderOpen :size="13" aria-hidden="true" /> Show file
      </BaseButton>
      <button type="button" class="grid size-7 place-items-center rounded-control text-text-secondary hover:bg-panel-hover" aria-label="Close logs" @click="emit('close')">
        <X :size="15" aria-hidden="true" />
      </button>
    </header>
    <div v-if="tabs.length > 1" role="tablist" class="flex gap-1 border-b border-border-subtle px-3 py-1.5">
      <button
        v-for="t in tabs"
        :key="t.id"
        type="button"
        role="tab"
        :aria-selected="source === t.id"
        class="rounded-control px-2.5 py-1 text-[13px]"
        :class="source === t.id ? 'bg-panel-hover text-text-primary' : 'text-text-secondary hover:bg-panel-hover'"
        @click="source = t.id"
      >
        {{ t.label }}
      </button>
    </div>
    <div ref="scroller" class="min-h-0 flex-1 overflow-auto bg-sidebar-bg p-4" @scroll="onScroll">
      <p v-if="error" class="text-xs text-danger">{{ error }}</p>
      <p v-else-if="loaded && !text.trim()" class="text-[13px] text-text-secondary">{{ empty }}</p>
      <pre v-else class="font-mono text-xs leading-5 whitespace-pre-wrap text-text-secondary">{{ text }}</pre>
    </div>
  </dialog>
</template>
