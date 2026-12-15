<script setup lang="ts">
import { LoaderCircle } from "lucide-vue-next";

defineProps<{ label?: string }>();
</script>

<template>
  <div class="flex items-center justify-center gap-2 py-12 text-text-secondary" role="status">
    <LoaderCircle :size="18" class="animate-spin" aria-hidden="true" />
    <span class="text-xs">{{ label ?? "Loading…" }}</span>
  </div>
</template>
