import { defineStore } from "pinia";
import { ref } from "vue";
import { useNotifications } from "../composables/useNotifications";
import { repositories } from "../services/repositories";
import type { AiModel, AiPullProgress } from "../services/repositories/types";
import { toMessage } from "../services/tauri/commands";
import { useActivityStore } from "./activity";

/** Models held by the local Ollama server. Only meaningful while Ollama runs. */
export const useAiStore = defineStore("ai", () => {
  const models = ref<AiModel[]>([]);
  const loading = ref(false);
  const error = ref<string | undefined>();

  /** Name of the model being downloaded, and how far along it is. */
  const pulling = ref<string | undefined>();
  const progress = ref<AiPullProgress | undefined>();
  const removing = ref<string | undefined>();

  const { notify } = useNotifications();
  const activity = useActivityStore();

  async function load() {
    loading.value = true;
    try {
      models.value = await repositories.ai.models();
      error.value = undefined;
    } catch (e) {
      models.value = [];
      error.value = toMessage(e);
    } finally {
      loading.value = false;
    }
  }

  /** 0-100 for the current layer, or undefined when the step has no byte count. */
  function percent(p: AiPullProgress | undefined): number | undefined {
    if (!p?.totalBytes) return undefined;
    return Math.min(100, Math.floor(((p.completedBytes ?? 0) / p.totalBytes) * 100));
  }

  /** Returns an error message on failure so the form can show it inline. */
  async function pull(name: string): Promise<string | undefined> {
    if (pulling.value) return "A download is already running.";
    pulling.value = name;
    progress.value = { status: "starting" };
    try {
      await repositories.ai.pull(name, (p) => (progress.value = p));
      activity.record("success", `Model ${name} downloaded`);
      notify("success", `Model ${name} downloaded`);
      await load();
      return undefined;
    } catch (e) {
      activity.record("error", `Downloading ${name} failed`);
      return toMessage(e);
    } finally {
      pulling.value = undefined;
      progress.value = undefined;
    }
  }

  async function remove(name: string) {
    removing.value = name;
    try {
      await repositories.ai.remove(name);
      activity.record("success", `Model ${name} deleted`);
      notify("success", `Model ${name} deleted`);
      await load();
    } catch (e) {
      notify("error", `Could not delete ${name}: ${toMessage(e)}`);
    } finally {
      removing.value = undefined;
    }
  }

  return { models, loading, error, pulling, progress, removing, load, pull, remove, percent };
});
