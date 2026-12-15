import { ref } from "vue";

export interface Toast {
  id: number;
  kind: "success" | "error" | "info";
  message: string;
}

// Module-level state so every caller shares one toast list.
const toasts = ref<Toast[]>([]);
let nextId = 1;

/**
 * Short-lived outcome messages. Callers must only invoke `notify("success", ...)`
 * AFTER the backend call resolved: never optimistically (spec section 12).
 */
export function useNotifications() {
  function dismiss(id: number) {
    toasts.value = toasts.value.filter((t) => t.id !== id);
  }

  function notify(kind: Toast["kind"], message: string, ms?: number) {
    const id = nextId++;
    toasts.value = [...toasts.value, { id, kind, message }].slice(-4);
    // Errors stay longer; they are also kept as inline alerts elsewhere.
    window.setTimeout(() => dismiss(id), ms ?? (kind === "error" ? 8000 : 4000));
  }

  return { toasts, notify, dismiss };
}
