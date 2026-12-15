<script setup lang="ts">
import { Activity, CircleAlert, CircleCheck, Info, TriangleAlert } from "lucide-vue-next";
import EmptyState from "../common/EmptyState.vue";
import type { ActivityEvent, ActivitySeverity } from "../../types/activity";

defineProps<{ events: ActivityEvent[] }>();

const ICONS = { info: Info, success: CircleCheck, warning: TriangleAlert, error: CircleAlert } as const;
const TONES: Record<ActivitySeverity, string> = {
  info: "text-info",
  success: "text-success",
  warning: "text-warning",
  error: "text-danger",
};

const time = (iso: string) =>
  new Date(iso).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit", second: "2-digit" });
</script>

<template>
  <EmptyState
    v-if="events.length === 0"
    compact
    :icon="Activity"
    title="No activity yet"
    description="Starting or stopping a service shows up here for this session."
  />
  <ul v-else class="divide-y divide-border-subtle">
    <li v-for="e in events.slice(0, 8)" :key="e.id" class="flex items-start gap-2.5 px-4 py-2.5">
      <component :is="ICONS[e.severity]" :size="14" class="mt-0.5 shrink-0" :class="TONES[e.severity]" aria-hidden="true" />
      <p class="min-w-0 flex-1 text-[13px]">{{ e.message }}</p>
      <time class="shrink-0 text-xs text-text-muted tabular-nums" :datetime="e.at">{{ time(e.at) }}</time>
    </li>
  </ul>
</template>
