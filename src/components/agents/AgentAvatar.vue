<script setup lang="ts">
import { ref, watch } from "vue";
import { portraitFor } from "./village/avatars";

const props = defineProps<{ id: string }>();
const src = ref<string>();
watch(
  () => props.id,
  async (id) => {
    src.value = await portraitFor(id).catch(() => undefined);
  },
  { immediate: true },
);
</script>

<template>
  <div class="grid h-12 w-10 shrink-0 place-items-center overflow-hidden rounded-lg bg-accent-lime-soft" aria-hidden="true">
    <img v-if="src" :src="src" alt="" class="h-11 w-auto [image-rendering:pixelated]" />
  </div>
</template>
