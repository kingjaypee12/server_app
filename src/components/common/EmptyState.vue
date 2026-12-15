<script setup lang="ts">
import type { Component } from "vue";

defineProps<{ icon?: Component; title: string; description?: string; compact?: boolean }>();
</script>

<template>
  <div
    class="flex flex-col items-center justify-center text-center"
    :class="compact ? 'gap-1.5 py-6' : 'gap-2 py-12'"
  >
    <component :is="icon" v-if="icon" :size="compact ? 20 : 28" class="text-text-muted" aria-hidden="true" />
    <p class="text-sm font-medium text-text-primary">{{ title }}</p>
    <p v-if="description" class="max-w-sm text-xs text-text-secondary">{{ description }}</p>
    <div v-if="$slots.default" class="mt-2 flex gap-2"><slot /></div>
  </div>
</template>
