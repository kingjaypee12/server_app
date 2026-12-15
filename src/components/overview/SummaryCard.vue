<script setup lang="ts">
import type { Component } from "vue";

defineProps<{ label: string; value: string; hint?: string; icon: Component }>();
</script>

<template>
  <div class="rounded-card border border-border-subtle bg-panel-bg p-4">
    <div class="flex items-center justify-between text-text-secondary">
      <span class="text-xs">{{ label }}</span>
      <component :is="icon" :size="16" aria-hidden="true" />
    </div>
    <p class="mt-2 text-2xl leading-8 font-semibold tabular-nums">{{ value }}</p>
    <p v-if="hint" class="mt-0.5 truncate text-xs text-text-muted">{{ hint }}</p>
  </div>
</template>
