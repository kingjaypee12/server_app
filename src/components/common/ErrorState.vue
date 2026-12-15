<script setup lang="ts">
import { CircleAlert } from "lucide-vue-next";
import BaseButton from "./BaseButton.vue";

defineProps<{ title?: string; message: string }>();
defineEmits<{ retry: [] }>();
</script>

<template>
  <div class="flex flex-col items-center gap-2 py-12 text-center" role="alert">
    <CircleAlert :size="28" class="text-danger" aria-hidden="true" />
    <p class="text-sm font-medium">{{ title ?? "Something went wrong" }}</p>
    <p class="max-w-md text-xs whitespace-pre-wrap text-text-secondary">{{ message }}</p>
    <BaseButton class="mt-2" @click="$emit('retry')">Retry</BaseButton>
  </div>
</template>
