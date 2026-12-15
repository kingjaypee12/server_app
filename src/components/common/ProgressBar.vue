<script setup lang="ts">
/** Thin progress bar. Without a percent it shows a pulsing bar (work in progress, size unknown). */
defineProps<{ percent?: number; label: string }>();
</script>

<template>
  <div
    class="h-1.5 overflow-hidden rounded-full bg-surface-muted"
    role="progressbar"
    :aria-valuenow="percent"
    aria-valuemin="0"
    aria-valuemax="100"
    :aria-label="label"
  >
    <div v-if="percent !== undefined" class="h-full rounded-full bg-accent-lime transition-[width]" :style="{ width: `${percent}%` }" />
    <div v-else class="h-full w-1/3 animate-pulse rounded-full bg-accent-lime" />
  </div>
</template>
