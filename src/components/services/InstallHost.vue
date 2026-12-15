<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { CircleAlert, CircleCheck, LoaderCircle, TriangleAlert } from "lucide-vue-next";
import BaseButton from "../common/BaseButton.vue";
import { useServicesStore } from "../../stores/services";
import { formatBytes, hostOf } from "../../utils/format";

/**
 * Mounted once in AppLayout so an install started from any page shows the same dialogs:
 * first a confirmation (what, from where, whether it can be verified), then real progress.
 * There is deliberately no Cancel: the backend cannot abort a download yet.
 */
const store = useServicesStore();

const confirmEl = ref<HTMLDialogElement | null>(null);
const progressEl = ref<HTMLDialogElement | null>(null);

const target = computed(() => (store.installPrompt ? store.byId(store.installPrompt) : undefined));
const job = computed(() => store.installJob);

watch(target, (t) => {
  const el = confirmEl.value;
  if (!el) return;
  if (t && !el.open) el.showModal();
  if (!t && el.open) el.close();
});
watch(
  () => job.value !== undefined,
  (show) => {
    const el = progressEl.value;
    if (!el) return;
    if (show && !el.open) el.showModal();
    if (!show && el.open) el.close();
  },
);

function confirm() {
  const id = store.installPrompt;
  store.installPrompt = undefined;
  if (id) void store.install(id);
}

const STEPS = [
  { stage: "downloading", label: "Downloading" },
  { stage: "verifying", label: "Verifying checksum" },
  { stage: "extracting", label: "Extracting files" },
] as const;
const order = ["downloading", "verifying", "extracting", "done"];
const stepIndex = computed(() => order.indexOf(job.value?.progress.stage ?? "downloading"));

/** Percentage only when the server announced a size; otherwise the bar is indeterminate. */
const percent = computed(() => {
  const p = job.value?.progress;
  if (!p || p.stage !== "downloading" || !p.total) return undefined;
  return Math.min(100, Math.round((p.received / p.total) * 100));
});
const sizeText = computed(() => {
  const p = job.value?.progress;
  if (!p || p.stage !== "downloading") return "";
  return p.total ? `${formatBytes(p.received)} of ${formatBytes(p.total)}` : formatBytes(p.received);
});
const dialogClass =
  "m-auto w-[min(28rem,90vw)] rounded-card border border-border-subtle bg-panel-bg p-0 text-text-primary backdrop:bg-black/60";
</script>

<template>
  <!-- Step 1: confirm -->
  <dialog ref="confirmEl" :class="dialogClass" @cancel.prevent="store.installPrompt = undefined">
    <div v-if="target" class="p-5">
      <h2 class="text-base font-semibold">Install {{ target.name }}?</h2>
      <dl class="mt-3 grid grid-cols-[5.5rem_1fr] gap-y-1.5 text-[13px]">
        <dt class="text-text-secondary">Version</dt>
        <dd>{{ target.availableVersion }}</dd>
        <dt class="text-text-secondary">Source</dt>
        <dd class="truncate">{{ target.sourceUrl ? hostOf(target.sourceUrl) : "Unknown" }}</dd>
        <dt class="text-text-secondary">Checksum</dt>
        <dd>{{ target.hasChecksum ? "Verified after download" : "Not available for this package" }}</dd>
      </dl>
      <p
        v-if="target.hasChecksum === false"
        class="mt-3 flex gap-2 rounded-control bg-warning/10 p-2.5 text-xs text-warning"
      >
        <TriangleAlert :size="14" class="mt-px shrink-0" aria-hidden="true" />
        The download cannot be verified against a known checksum. Install only if you trust the source.
      </p>
    </div>
    <div class="flex justify-end gap-2 border-t border-border-subtle px-5 py-3">
      <BaseButton @click="store.installPrompt = undefined">Cancel</BaseButton>
      <BaseButton variant="primary" @click="confirm">Install</BaseButton>
    </div>
  </dialog>

  <!-- Step 2: progress -->
  <dialog ref="progressEl" :class="dialogClass" @cancel.prevent>
    <div v-if="job" class="p-5">
      <h2 class="text-base font-semibold">
        {{ job.error ? `Could not install ${job.name}` : job.finished ? `${job.name} installed` : `Installing ${job.name}` }}
      </h2>

      <ul class="mt-4 flex flex-col gap-2.5 text-[13px]">
        <li v-for="(s, i) in STEPS" :key="s.stage" class="flex items-center gap-2.5">
          <CircleCheck v-if="job.finished && !job.error || stepIndex > i" :size="15" class="text-success" aria-hidden="true" />
          <CircleAlert v-else-if="job.error && stepIndex === i" :size="15" class="text-danger" aria-hidden="true" />
          <LoaderCircle v-else-if="stepIndex === i" :size="15" class="animate-spin text-info" aria-hidden="true" />
          <span v-else class="inline-block size-[15px] rounded-full border border-text-muted" aria-hidden="true" />
          <span :class="stepIndex < i && !job.finished ? 'text-text-muted' : ''">{{ s.label }}</span>
          <span v-if="stepIndex === i && s.stage === 'downloading' && !job.finished" class="ml-auto text-xs text-text-secondary tabular-nums">
            {{ sizeText }}<template v-if="percent !== undefined"> · {{ percent }}%</template>
          </span>
        </li>
      </ul>

      <div
        v-if="!job.finished"
        class="mt-4 h-1.5 overflow-hidden rounded-full bg-surface-muted"
        role="progressbar"
        :aria-valuenow="percent"
        aria-valuemin="0"
        aria-valuemax="100"
        :aria-label="`Installing ${job.name}`"
      >
        <div
          v-if="percent !== undefined"
          class="h-full rounded-full bg-accent-lime transition-[width]"
          :style="{ width: `${percent}%` }"
        />
        <div v-else class="h-full w-1/3 animate-pulse rounded-full bg-accent-lime" />
      </div>

      <p v-if="job.error" class="mt-4 max-h-32 overflow-y-auto text-xs whitespace-pre-wrap text-danger">{{ job.error }}</p>
    </div>
    <div class="flex justify-end gap-2 border-t border-border-subtle px-5 py-3">
      <BaseButton v-if="job?.error" @click="store.requestInstall(job.id); store.dismissInstall()">Try again</BaseButton>
      <BaseButton :variant="job?.finished ? 'primary' : 'secondary'" :disabled="!job?.finished" @click="store.dismissInstall()">
        {{ job?.finished ? "Close" : "Installing…" }}
      </BaseButton>
    </div>
  </dialog>
</template>
