<script setup lang="ts">
import { ref } from "vue";
import { Check, Copy } from "lucide-vue-next";

const props = defineProps<{ text: string; label?: string }>();
const copied = ref(false);

async function copy() {
  try {
    await navigator.clipboard.writeText(props.text);
    copied.value = true;
    window.setTimeout(() => (copied.value = false), 1500);
  } catch {
    /* clipboard can be unavailable; nothing useful to show */
  }
}
</script>

<template>
  <button
    type="button"
    class="grid size-6 shrink-0 place-items-center rounded-control text-text-muted transition-colors hover:bg-panel-hover hover:text-text-primary"
    :aria-label="copied ? 'Copied' : (label ?? 'Copy')"
    :title="copied ? 'Copied' : (label ?? 'Copy')"
    @click="copy"
  >
    <Check v-if="copied" :size="13" class="text-success" aria-hidden="true" />
    <Copy v-else :size="13" aria-hidden="true" />
  </button>
</template>
