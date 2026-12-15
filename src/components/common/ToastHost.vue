<script setup lang="ts">
import { CircleAlert, CircleCheck, Info, X } from "lucide-vue-next";
import { useNotifications } from "../../composables/useNotifications";

const { toasts, dismiss } = useNotifications();
const icons = { success: CircleCheck, error: CircleAlert, info: Info } as const;
const tones = { success: "text-success", error: "text-danger", info: "text-info" } as const;
</script>

<template>
  <div
    class="pointer-events-none fixed right-4 bottom-10 z-50 flex w-80 flex-col gap-2"
    aria-live="polite"
  >
    <div
      v-for="t in toasts"
      :key="t.id"
      class="pointer-events-auto flex items-start gap-2.5 rounded-control border border-border-subtle bg-panel-bg px-3 py-2.5 shadow-lg"
      :role="t.kind === 'error' ? 'alert' : 'status'"
    >
      <component :is="icons[t.kind]" :size="16" class="mt-0.5 shrink-0" :class="tones[t.kind]" aria-hidden="true" />
      <p class="flex-1 text-[13px]">{{ t.message }}</p>
      <button
        class="rounded p-0.5 text-text-muted hover:text-text-primary"
        aria-label="Dismiss notification"
        @click="dismiss(t.id)"
      >
        <X :size="14" />
      </button>
    </div>
  </div>
</template>
