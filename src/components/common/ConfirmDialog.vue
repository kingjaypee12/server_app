<script setup lang="ts">
import { ref, watch } from "vue";
import BaseButton from "./BaseButton.vue";

/** Built on the native <dialog>, which gives us focus trapping and Esc-to-close for free. */
const props = withDefaults(
  defineProps<{
    open: boolean;
    title: string;
    message: string;
    confirmLabel?: string;
    danger?: boolean;
  }>(),
  { confirmLabel: "Confirm", danger: false },
);
const emit = defineEmits<{ confirm: []; cancel: [] }>();

const dialog = ref<HTMLDialogElement | null>(null);

watch(
  () => props.open,
  (open) => {
    const el = dialog.value;
    if (!el) return;
    if (open && !el.open) el.showModal();
    if (!open && el.open) el.close();
  },
);
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto w-[min(26rem,90vw)] rounded-card border border-border-subtle bg-panel-bg p-0 text-text-primary backdrop:bg-black/60"
    @cancel.prevent="emit('cancel')"
  >
    <div class="p-5">
      <h2 class="text-base font-semibold">{{ title }}</h2>
      <p class="mt-2 text-[13px] text-text-secondary">{{ message }}</p>
    </div>
    <div class="flex justify-end gap-2 border-t border-border-subtle px-5 py-3">
      <BaseButton @click="emit('cancel')">Cancel</BaseButton>
      <BaseButton :variant="danger ? 'danger' : 'primary'" @click="emit('confirm')">
        {{ confirmLabel }}
      </BaseButton>
    </div>
  </dialog>
</template>
