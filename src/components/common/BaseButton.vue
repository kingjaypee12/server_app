<script setup lang="ts">
import { LoaderCircle } from "lucide-vue-next";

/** Primary = lime fill; secondary = panel; ghost = transparent; danger = destructive only. */
withDefaults(
  defineProps<{
    variant?: "primary" | "secondary" | "ghost" | "danger";
    size?: "sm" | "md" | "lg";
    loading?: boolean;
    disabled?: boolean;
    type?: "button" | "submit";
  }>(),
  { variant: "secondary", size: "md", loading: false, disabled: false, type: "button" },
);

const variants = {
  primary: "bg-accent-lime-strong text-app-bg hover:bg-accent-lime border-transparent font-semibold",
  secondary: "bg-panel-bg text-text-primary border-border-subtle hover:bg-panel-hover",
  ghost: "bg-transparent text-text-secondary border-transparent hover:bg-panel-hover hover:text-text-primary",
  danger: "bg-danger/90 text-white border-transparent hover:bg-danger",
} as const;
const sizes = {
  sm: "h-7 px-2.5 text-xs gap-1.5",
  md: "h-8 px-3 text-[13px] gap-2",
  lg: "h-10 px-4 text-sm gap-2",
} as const;
</script>

<template>
  <button
    :type="type"
    :disabled="disabled || loading"
    class="inline-flex items-center justify-center rounded-control border transition-colors select-none disabled:cursor-not-allowed disabled:opacity-50"
    :class="[variants[variant], sizes[size]]"
  >
    <LoaderCircle v-if="loading" :size="14" class="animate-spin" aria-hidden="true" />
    <slot />
  </button>
</template>
