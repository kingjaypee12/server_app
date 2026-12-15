<script setup lang="ts">
import { onBeforeUnmount, ref, watch, type Component } from "vue";
import { Ellipsis } from "lucide-vue-next";

export interface MenuItem {
  key: string;
  label: string;
  icon?: Component;
  danger?: boolean;
  disabled?: boolean;
  /** Shown as a tooltip, mainly to explain why an item is disabled. */
  hint?: string;
}

defineProps<{ items: MenuItem[]; label: string }>();
const emit = defineEmits<{ select: [key: string] }>();

const open = ref(false);
const root = ref<HTMLElement | null>(null);

function onDocClick(e: MouseEvent) {
  if (root.value && !root.value.contains(e.target as Node)) open.value = false;
}
function onKey(e: KeyboardEvent) {
  if (e.key === "Escape") open.value = false;
}
watch(open, (isOpen) => {
  if (isOpen) {
    document.addEventListener("mousedown", onDocClick);
    document.addEventListener("keydown", onKey);
  } else {
    document.removeEventListener("mousedown", onDocClick);
    document.removeEventListener("keydown", onKey);
  }
});
onBeforeUnmount(() => {
  document.removeEventListener("mousedown", onDocClick);
  document.removeEventListener("keydown", onKey);
});

function pick(item: MenuItem) {
  if (item.disabled) return;
  open.value = false;
  emit("select", item.key);
}
</script>

<template>
  <div ref="root" class="relative">
    <button
      type="button"
      class="grid size-8 place-items-center rounded-control text-text-secondary transition-colors hover:bg-panel-hover hover:text-text-primary"
      :aria-label="label"
      aria-haspopup="menu"
      :aria-expanded="open"
      @click="open = !open"
    >
      <Ellipsis :size="16" aria-hidden="true" />
    </button>
    <ul
      v-if="open"
      role="menu"
      class="absolute right-0 z-20 mt-1 w-52 rounded-card border border-border-strong bg-panel-bg py-1 shadow-xl"
    >
      <li v-for="item in items" :key="item.key" role="none">
        <button
          type="button"
          role="menuitem"
          :disabled="item.disabled"
          :title="item.hint"
          class="flex w-full items-center gap-2 px-3 py-1.5 text-left text-[13px] transition-colors hover:bg-panel-hover disabled:cursor-not-allowed disabled:opacity-40 disabled:hover:bg-transparent"
          :class="item.danger ? 'text-danger' : 'text-text-primary'"
          @click="pick(item)"
        >
          <component :is="item.icon" v-if="item.icon" :size="14" aria-hidden="true" />
          {{ item.label }}
        </button>
      </li>
    </ul>
  </div>
</template>
