<script setup lang="ts">
import { computed } from "vue";
import { useRoute } from "vue-router";

/**
 * Consistent page header. Title/subtitle come from the route; a page puts its own
 * primary actions on the right with:  <Teleport to="#header-actions"> ... </Teleport>
 */
const route = useRoute();
const title = computed(() => String(route.meta.title ?? ""));
const subtitle = computed(() => String(route.meta.subtitle ?? ""));
</script>

<template>
  <header class="flex h-14 shrink-0 items-center justify-between gap-4 border-b border-border-subtle px-6">
    <div class="min-w-0">
      <h1 class="truncate text-[22px] leading-6 font-semibold tracking-tight">{{ title }}</h1>
      <p v-if="subtitle" class="truncate text-xs text-text-secondary">{{ subtitle }}</p>
    </div>
    <div id="header-actions" class="flex shrink-0 items-center gap-2"></div>
  </header>
</template>
