<script setup lang="ts">
import { computed } from "vue";
import { CircleAlert, LoaderCircle, TriangleAlert } from "lucide-vue-next";

/** One badge for both service and site states. Always icon/dot + text, never colour alone. */
const props = defineProps<{ status: string }>();

type Tone = "success" | "muted" | "info" | "warning" | "danger";
interface Look {
  label: string;
  tone: Tone;
  kind: "dot" | "ring" | "spinner" | "error" | "warn";
}

const LOOKS: Record<string, Look> = {
  // services
  not_installed: { label: "Not installed", tone: "muted", kind: "ring" },
  installed: { label: "Installed", tone: "muted", kind: "dot" },
  stopped: { label: "Stopped", tone: "muted", kind: "dot" },
  running: { label: "Running", tone: "success", kind: "dot" },
  installing: { label: "Installing…", tone: "info", kind: "spinner" },
  starting: { label: "Starting…", tone: "info", kind: "spinner" },
  stopping: { label: "Stopping…", tone: "info", kind: "spinner" },
  updating: { label: "Updating…", tone: "info", kind: "spinner" },
  error: { label: "Error", tone: "danger", kind: "error" },
  // sites
  configured: { label: "Configured", tone: "muted", kind: "dot" },
  online: { label: "Online", tone: "success", kind: "dot" },
  needs_attention: { label: "Needs attention", tone: "warning", kind: "warn" },
};

const look = computed<Look>(
  () => LOOKS[props.status] ?? { label: props.status, tone: "muted", kind: "dot" },
);

const toneText: Record<Tone, string> = {
  success: "text-success",
  muted: "text-text-secondary",
  info: "text-info",
  warning: "text-warning",
  danger: "text-danger",
};
const toneBg: Record<Tone, string> = {
  success: "bg-success",
  muted: "bg-text-muted",
  info: "bg-info",
  warning: "bg-warning",
  danger: "bg-danger",
};
</script>

<template>
  <span
    class="inline-flex items-center gap-1.5 text-xs font-medium whitespace-nowrap"
    :class="toneText[look.tone]"
  >
    <LoaderCircle v-if="look.kind === 'spinner'" :size="14" class="animate-spin" aria-hidden="true" />
    <CircleAlert v-else-if="look.kind === 'error'" :size="14" aria-hidden="true" />
    <TriangleAlert v-else-if="look.kind === 'warn'" :size="14" aria-hidden="true" />
    <span
      v-else
      class="inline-block size-2 rounded-full"
      :class="look.kind === 'ring' ? 'border border-text-muted' : toneBg[look.tone]"
      aria-hidden="true"
    />
    {{ look.label }}
  </span>
</template>
