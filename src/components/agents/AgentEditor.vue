<script setup lang="ts">
import { computed, ref, watch } from "vue";
import BaseButton from "../common/BaseButton.vue";
import { ALL_TOOLS, DEFAULT_AGENTS, type AgentDef, type Tool } from "../../stores/team";
import { DEFAULT_PROMPTS } from "../../stores/teamPrompts";

/** Edit a built-in position (prompt and models) or create and edit a custom agent. Works on a copy until Save. */
const props = defineProps<{ open: boolean; agent?: AgentDef; error?: string }>();
const emit = defineEmits<{ save: [AgentDef]; remove: [string]; close: [] }>();

const NEW_PROMPT = `You are a specialist on a web development team. Describe the job here.

Your scope: what this agent is responsible for.

Standards you follow:
- Read the existing code and match the project's style before changing anything.
- Keep changes small and focused on the task.
- Never put secrets in code.
When you finish, summarise what you did and anything the team needs to know.`;

const blank = (): AgentDef => ({
  id: "",
  label: "",
  role: "",
  prompt: NEW_PROMPT,
  primary: { provider: "ollama", model: "qwen2.5-coder:7b" },
  fallback: { provider: "openrouter", model: "openrouter/free" },
  tools: ["list_dir", "read_file"],
  custom: true,
});

const draft = ref<AgentDef>(blank());
const dialog = ref<HTMLDialogElement | null>(null);
const isNew = computed(() => !props.agent);
const isCustom = computed(() => draft.value.custom === true);
const builtIn = computed(() => DEFAULT_AGENTS.find((d) => d.id === draft.value.id));

watch(
  () => props.open,
  (open) => {
    const el = dialog.value;
    if (open) {
      draft.value = props.agent ? JSON.parse(JSON.stringify(props.agent)) : blank();
      if (el && !el.open) el.showModal();
    } else if (el?.open) el.close();
  },
);

function toggleTool(id: Tool, on: boolean) {
  const set = new Set(draft.value.tools);
  if (on) set.add(id);
  else set.delete(id);
  draft.value.tools = ALL_TOOLS.map((t) => t.id).filter((t) => set.has(t));
}
function restore() {
  const d = builtIn.value;
  if (!d) return;
  draft.value.prompt = DEFAULT_PROMPTS[d.id as keyof typeof DEFAULT_PROMPTS];
  draft.value.primary = { ...d.primary };
  draft.value.fallback = { ...d.fallback };
}

const field = "h-8 rounded-control border border-border-strong bg-app-bg px-2.5 text-[13px] text-text-primary";
const label = "text-xs font-medium text-text-secondary";
</script>

<template>
  <dialog
    ref="dialog"
    class="m-auto w-[min(44rem,94vw)] rounded-card border border-border-subtle bg-panel-bg p-0 text-text-primary backdrop:bg-black/60"
    @cancel.prevent="emit('close')"
  >
    <form class="flex max-h-[88vh] flex-col" @submit.prevent="emit('save', draft)">
      <header class="border-b border-border-subtle px-5 py-3">
        <h2 class="text-base font-semibold">{{ isNew ? "New agent" : `Edit ${agent?.label}` }}</h2>
        <p class="mt-0.5 text-xs text-text-secondary">
          {{ isNew ? "Create a specialist, give it a prompt and choose its models." : isCustom ? "Your custom agent." : "Built-in position. You can change its name, prompt and models." }}
        </p>
      </header>

      <div class="flex flex-col gap-4 overflow-y-auto px-5 py-4">
        <label class="flex flex-col gap-1">
          <span :class="label">Name</span>
          <input v-model="draft.label" :class="field" :maxlength="isCustom ? 40 : 30" :placeholder="builtIn ? `e.g. Simon (${builtIn.label})` : 'e.g. Database Designer'" autocomplete="off" />
        </label>
        <template v-if="isCustom">
          <label class="flex flex-col gap-1">
            <span :class="label">What it does (one line, the lead reads this when planning)</span>
            <input v-model="draft.role" :class="field" maxlength="200" placeholder="e.g. Designs schemas, indexes and migrations" autocomplete="off" />
          </label>
        </template>

        <label class="flex flex-col gap-1">
          <span :class="label">Prompt</span>
          <textarea v-model="draft.prompt" rows="12" spellcheck="false" class="rounded-control border border-border-strong bg-app-bg p-2.5 text-xs leading-relaxed text-text-primary" />
          <span class="text-xs text-text-secondary">The tool instructions are added automatically, so you only describe the job and the standards.</span>
        </label>

        <div class="grid grid-cols-[5rem_9rem_1fr] items-center gap-2 max-md:grid-cols-1">
          <span :class="label">Main model</span>
          <select v-model="draft.primary.provider" aria-label="Main provider" :class="field"><option value="ollama">Ollama (local)</option><option value="openrouter">OpenRouter</option></select>
          <input v-model="draft.primary.model" aria-label="Main model" :class="[field, 'font-mono text-xs']" spellcheck="false" />
          <span :class="label">Backup</span>
          <select v-model="draft.fallback.provider" aria-label="Backup provider" :class="field"><option value="ollama">Ollama (local)</option><option value="openrouter">OpenRouter</option></select>
          <input v-model="draft.fallback.model" aria-label="Backup model" :class="[field, 'font-mono text-xs']" spellcheck="false" />
        </div>

        <fieldset>
          <legend :class="label">Tools</legend>
          <div class="mt-1.5 flex flex-wrap gap-x-5 gap-y-1.5">
            <label v-for="t in ALL_TOOLS" :key="t.id" class="flex items-center gap-1.5 text-[13px]" :title="t.hint">
              <input type="checkbox" :checked="draft.tools.includes(t.id)" :disabled="!isCustom" @change="toggleTool(t.id, ($event.target as HTMLInputElement).checked)" />
              {{ t.label }}
            </label>
          </div>
          <p v-if="!isCustom" class="mt-1 text-xs text-text-secondary">A built-in position keeps its tools. Create a custom agent to choose different ones.</p>
          <p v-else-if="draft.tools.length === 0" class="mt-1 text-xs text-text-secondary">With no tools the agent can only answer in text.</p>
        </fieldset>

        <p v-if="error" class="text-xs text-danger" role="alert">{{ error }}</p>
      </div>

      <footer class="flex items-center gap-2 border-t border-border-subtle px-5 py-3">
        <BaseButton v-if="!isNew && isCustom" variant="danger" @click="emit('remove', draft.id)">Delete agent</BaseButton>
        <BaseButton v-if="builtIn" @click="restore">Restore standard</BaseButton>
        <span class="flex-1" />
        <BaseButton @click="emit('close')">Cancel</BaseButton>
        <BaseButton type="submit" variant="primary">{{ isNew ? "Create agent" : "Save" }}</BaseButton>
      </footer>
    </form>
  </dialog>
</template>
