<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, watch } from "vue";
import { FolderOpen, Sparkles, X } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import CopyButton from "../common/CopyButton.vue";
import { useDiagnoseStore } from "../../stores/diagnose";
import { useServicesStore } from "../../stores/services";
import { toMessage } from "../../services/tauri/commands";
import type { ServiceSummary } from "../../types/service";

/** Shows the tail of a service's log file, refreshed while open. Sticks to the bottom unless scrolled up. */
const props = defineProps<{ service?: ServiceSummary }>();
const emit = defineEmits<{ close: [] }>();

const store = useServicesStore();
const diagnose = useDiagnoseStore();
const dialog = ref<HTMLDialogElement | null>(null);
const scroller = ref<HTMLElement | null>(null);
const text = ref("");
const error = ref<string | undefined>();
const loaded = ref(false);
let stick = true;
let timer: number | undefined;

async function refresh() {
  if (!props.service) return;
  try {
    text.value = await store.readLogs(props.service.id);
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

watch(
  () => props.service?.id,
  (id) => {
    window.clearInterval(timer);
    const el = dialog.value;
    if (!id) {
      if (el?.open) el.close();
      return;
    }
    text.value = "";
    error.value = undefined;
    loaded.value = false;
    stick = true;
    if (el && !el.open) el.showModal();
    void refresh();
    timer = window.setInterval(() => void refresh(), 2000);
  },
);
onBeforeUnmount(() => window.clearInterval(timer));

function close() {
  window.clearInterval(timer);
  emit("close");
}

/** The dialog is modal and would cover the panel, so close it first. */
function askAi() {
  const s = props.service;
  if (!s) return;
  close();
  diagnose.openWith(`Read the log of ${s.name} (service id ${s.id}). Are there errors? Explain what they mean and what I should do.`);
}
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto h-[min(34rem,85vh)] w-[min(48rem,92vw)] flex-col rounded-card border border-border-subtle bg-panel-bg p-0 text-text-primary backdrop:bg-black/60 open:flex"
    @cancel.prevent="close"
  >
    <header class="flex items-center gap-2 border-b border-border-subtle px-4 py-3">
      <h2 class="flex-1 text-[15px] font-semibold">{{ service?.name }} logs</h2>
      <BaseButton size="sm" @click="askAi"><Sparkles :size="13" aria-hidden="true" /> Ask AI</BaseButton>
      <CopyButton :text="text" label="Copy log" />
      <BaseButton v-if="service?.logPath" size="sm" @click="store.reveal(service.logPath)">
        <FolderOpen :size="13" aria-hidden="true" /> Show file
      </BaseButton>
      <button
        type="button"
        class="grid size-7 place-items-center rounded-control text-text-secondary hover:bg-panel-hover"
        aria-label="Close logs"
        @click="close"
      >
        <X :size="15" aria-hidden="true" />
      </button>
    </header>
    <div ref="scroller" class="min-h-0 flex-1 overflow-auto bg-sidebar-bg p-4" @scroll="onScroll">
      <p v-if="error" class="text-xs text-danger">{{ error }}</p>
      <p v-else-if="loaded && !text.trim()" class="text-[13px] text-text-secondary">
        No log output yet. Output appears here once the service has been started.
      </p>
      <pre v-else class="font-mono text-xs leading-5 whitespace-pre-wrap text-text-secondary">{{ text }}</pre>
    </div>
  </dialog>
</template>
