<script setup lang="ts">
import { computed, onMounted, onUnmounted, ref } from "vue";
import { Check, FastForward, FolderOpen, LayoutGrid, LoaderCircle, MessageCircle, Map as MapIcon, Pencil, Play, Plus, Square, Trash2, X } from "lucide-vue-next";
import AgentChat from "../components/agents/AgentChat.vue";
import TownHall from "../components/agents/TownHall.vue";
import AgentAvatar from "../components/agents/AgentAvatar.vue";
import AgentEditor from "../components/agents/AgentEditor.vue";
import AgentTown from "../components/agents/AgentTown.vue";
import ConfirmDialog from "../components/common/ConfirmDialog.vue";
import BaseButton from "../components/common/BaseButton.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import { isTauri, pickFolder } from "../services/tauri/commands";
import { ALL_TOOLS, type AgentDef, type AgentId, type Phase, type Provider, type Tool, useTeamStore } from "../stores/team";

const team = useTeamStore();
const request = ref("");
const only = ref<AgentId | "">("");
const keyInput = ref("");
const keyError = ref<string | undefined>();
const inApp = isTauri();

const now = ref(Date.now());
let timer: number | undefined;
onMounted(() => {
  void team.refreshKey();
  timer = window.setInterval(() => (now.value = Date.now()), 1000);
});
onUnmounted(() => window.clearInterval(timer));
const elapsed = () => Math.max(0, Math.floor((now.value - (team.status?.since ?? now.value)) / 1000));

async function browse() {
  const picked = await pickFolder();
  if (picked) team.root = picked;
}
async function saveKey() {
  keyError.value = await team.setKey(keyInput.value);
  if (!keyError.value) keyInput.value = "";
}
function go() {
  const text = request.value.trim();
  if (text) void team.run(text, only.value || undefined);
}

const providerName = (p: Provider) => (p === "ollama" ? "Ollama" : "OpenRouter");
const toolLabel = (t: Tool) => ALL_TOOLS.find((x) => x.id === t)?.label ?? t;
const working = (a: AgentDef) => team.running && ["working", "waiting"].includes(team.notes[a.label]?.phase ?? "");
const note = (a: AgentDef) => team.notes[a.label];
const helperNote = (a: AgentDef) => team.notes[`${a.label} helper`];
const phase = (a: AgentDef): Phase | "idle" => note(a)?.phase ?? "idle";
const seconds = (a: AgentDef) => Math.max(0, Math.floor((now.value - (note(a)?.since ?? now.value)) / 1000));
const PHASE: Record<Phase | "idle", { label: string; box: string; dot: string }> = {
  idle: { label: "Idle", box: "border-border-subtle", dot: "bg-text-secondary/50" },
  queued: { label: "Queued", box: "border-border-subtle", dot: "bg-text-secondary" },
  working: { label: "Working", box: "border-accent-lime/60 bg-accent-lime-soft/40 text-text-primary", dot: "bg-accent-lime" },
  paused: { label: "Paused", box: "border-warning/70 bg-warning/10", dot: "bg-warning" },
  waiting: { label: "Needs your approval", box: "border-warning/70 bg-warning/10", dot: "bg-warning" },
  done: { label: "Done", box: "border-border-subtle", dot: "bg-accent-lime" },
  error: { label: "Failed", box: "border-danger/70 bg-danger/10", dot: "bg-danger" },
};

const VIEW_KEY = "serverapp.agents.view";
const layout = ref<"town" | "cards">(localStorage.getItem(VIEW_KEY) === "cards" ? "cards" : "town");
function setLayout(v: "town" | "cards") {
  layout.value = v;
  localStorage.setItem(VIEW_KEY, v);
}

const chattingWith = ref<AgentId>();
const chatAgent = computed(() => team.agents.find((a) => a.id === chattingWith.value));
/** The last thing that went wrong or finished, so a task's outcome is visible without a log. */
const outcome = computed(() => (team.running ? undefined : [...team.log].reverse().find((e) => e.kind === "error" || e.kind === "summary")));

const editorOpen = ref(false);
const editing = ref<AgentDef | undefined>();
const editorError = ref<string | undefined>();
const confirmRemove = ref<string | undefined>();
function openEditor(a?: AgentDef) {
  editing.value = a;
  editorError.value = undefined;
  editorOpen.value = true;
}
function saveEditor(draft: AgentDef) {
  editorError.value = team.saveAgent(draft);
  if (!editorError.value) editorOpen.value = false;
}
function removeConfirmed() {
  const id = confirmRemove.value;
  confirmRemove.value = undefined;
  if (id) {
    team.removeAgent(id);
    editorOpen.value = false;
    if (only.value === id) only.value = "";
  }
}

const inputClass = "h-8 rounded-control border border-border-strong bg-app-bg px-2.5 text-[13px] text-text-primary";
</script>

<template>
  <PageContainer>
    <div class="flex flex-col gap-5">
      <p v-if="!inApp" class="rounded-card border border-border-subtle bg-panel-bg px-5 py-3 text-[13px] text-text-secondary">
        Agents run only in the desktop app, because they read and write your project files.
      </p>

      <section class="rounded-card border border-border-subtle bg-panel-bg">
        <header class="border-b border-border-subtle px-5 py-3"><h2 class="text-[15px] font-semibold">Project</h2></header>
        <div class="flex flex-col gap-3 px-5 py-4">
          <div class="flex items-center gap-2">
            <input v-model="team.root" type="text" placeholder="Project folder the agents may read and write" aria-label="Project folder" :class="[inputClass, 'flex-1 font-mono text-xs']" spellcheck="false" />
            <BaseButton :disabled="!inApp" @click="browse"><FolderOpen :size="13" aria-hidden="true" /> Browse</BaseButton>
          </div>
          <label class="flex items-center gap-2 text-[13px] text-text-secondary">
            <input v-model="team.autoWrites" type="checkbox" /> Apply file changes without asking (shell commands always ask)
          </label>
          <label class="flex items-center gap-2 text-[13px] text-text-secondary">
            <input v-model="team.autoApp" type="checkbox" /> Let agents start, stop and run things in ServerApp without asking
          </label>
          <label class="flex items-center gap-2 text-[13px] text-text-secondary">
            <span class="shrink-0">Ollama model for teammate talk</span>
            <input v-model="team.talkModel" type="text" placeholder="Blank: each agent's own model. For example qwen2.5:3b" :class="[inputClass, 'flex-1 font-mono text-xs']" spellcheck="false" />
          </label>
          <form class="flex items-center gap-2" @submit.prevent="saveKey">
            <input v-model="keyInput" type="password" autocomplete="off" :placeholder="team.keySet ? 'OpenRouter key saved. Paste a new one to replace it' : 'OpenRouter API key (optional)'" aria-label="OpenRouter API key" :class="[inputClass, 'flex-1 font-mono text-xs']" />
            <BaseButton type="submit" :disabled="!inApp || !keyInput.trim()">Save key</BaseButton>
            <BaseButton v-if="team.keySet" @click="team.setKey('')">Remove</BaseButton>
          </form>
          <p v-if="keyError" class="text-xs text-danger">{{ keyError }}</p>
          <p class="text-xs text-text-secondary">
            The key is stored on this computer and used only to call OpenRouter. Agents try their main model first and switch to the backup if it fails.
          </p>
        </div>
      </section>

      <section class="rounded-card border border-border-subtle bg-panel-bg">
        <header class="border-b border-border-subtle px-5 py-3"><h2 class="text-[15px] font-semibold">Task</h2></header>
        <form class="flex flex-col gap-3 px-5 py-4" @submit.prevent="go">
          <textarea v-model="request" rows="3" placeholder="Describe what you want built, fixed, tested or audited…" aria-label="Task" class="rounded-control border border-border-strong bg-app-bg p-2.5 text-[13px] text-text-primary" :disabled="team.running" />
          <div class="flex items-center gap-2">
            <select v-model="only" aria-label="Who handles it" :class="inputClass" :disabled="team.running">
              <option value="">Lead plans the steps</option>
              <option v-for="a in team.agents.filter((x) => x.id !== 'lead')" :key="a.id" :value="a.id">{{ a.label }} only</option>
            </select>
            <span class="flex-1" />
            <BaseButton v-if="team.running" variant="danger" @click="team.stop()"><Square :size="13" aria-hidden="true" /> Stop</BaseButton>
            <BaseButton v-if="!team.running && team.resume" variant="primary" @click="team.continueRun()"><FastForward :size="13" aria-hidden="true" /> Continue</BaseButton>
            <BaseButton v-if="!team.running" type="submit" :variant="team.resume ? 'secondary' : 'primary'" :disabled="!inApp || !request.trim() || !team.root.trim()"><Play :size="13" aria-hidden="true" /> Run</BaseButton>
          </div>
          <p v-if="outcome?.kind === 'error'" class="break-words text-xs text-danger" role="alert">{{ outcome.text }}</p>
          <p v-else-if="outcome" class="text-xs text-text-secondary">Finished. Each agent's report is in its chat: visit them in the village, or press Chat on a card.</p>
          <details class="text-xs text-text-secondary">
            <summary class="cursor-pointer hover:text-text-primary">Limits</summary>
            <div class="mt-2 flex flex-wrap items-center gap-x-5 gap-y-2">
              <label class="flex items-center gap-2">Rounds per step
                <input v-model.number="team.maxStepRounds" type="number" min="5" max="200" :class="[inputClass, 'w-20']" />
              </label>
              <label class="flex items-center gap-2">Rounds per task
                <input v-model.number="team.maxTaskRounds" type="number" min="10" max="1000" :class="[inputClass, 'w-20']" />
              </label>
            </div>
            <p class="mt-1.5">An agent stops by itself when it is done, or when it repeats the same action or keeps failing. These limits only catch runaways, and a paused step can be continued.</p>
          </details>
        </form>
      </section>

      <section v-if="team.running && team.status" class="flex items-center gap-3 rounded-card border border-border-subtle bg-panel-bg px-5 py-3" role="status" aria-live="polite">
        <LoaderCircle :size="16" class="shrink-0 animate-spin text-accent-lime" aria-hidden="true" />
        <span class="text-[13px] font-semibold">{{ team.status.agent }}</span>
        <span class="min-w-0 flex-1 truncate text-[13px] text-text-secondary">{{ team.status.text }}</span>
        <span class="text-xs tabular-nums text-text-secondary">{{ elapsed() }}s</span>
      </section>

      <section v-if="team.approval" class="rounded-card border border-accent-lime bg-panel-bg px-5 py-4" role="alertdialog" aria-label="Approval needed">
        <p class="text-[13px] font-semibold">
          {{ team.approval.agent }} wants to {{ { write_file: "write a file", run_cmd: "run a command", open_project: "work in this folder", serverapp: "use ServerApp" }[team.approval.kind] }}
        </p>
        <code class="mt-1 block break-all font-mono text-xs text-text-secondary">{{ team.approval.detail }}</code>
        <div class="mt-3 flex gap-2">
          <BaseButton variant="primary" @click="team.decide(true)"><Check :size="13" aria-hidden="true" /> Allow</BaseButton>
          <BaseButton @click="team.decide(false)"><X :size="13" aria-hidden="true" /> Deny</BaseButton>
        </div>
      </section>

      <section>
        <header class="mb-3 flex items-center gap-3">
          <h2 class="flex-1 text-[15px] font-semibold">Your team</h2>
          <div class="flex rounded-control border border-border-subtle p-0.5" role="group" aria-label="Team layout">
            <button type="button" class="flex items-center gap-1.5 rounded-control px-2.5 py-1 text-xs" :class="layout === 'town' ? 'bg-accent-lime-soft text-accent-lime' : 'text-text-secondary hover:text-text-primary'" :aria-pressed="layout === 'town'" @click="setLayout('town')"><MapIcon :size="12" aria-hidden="true" /> Town</button>
            <button type="button" class="flex items-center gap-1.5 rounded-control px-2.5 py-1 text-xs" :class="layout === 'cards' ? 'bg-accent-lime-soft text-accent-lime' : 'text-text-secondary hover:text-text-primary'" :aria-pressed="layout === 'cards'" @click="setLayout('cards')"><LayoutGrid :size="12" aria-hidden="true" /> Cards</button>
          </div>
          <BaseButton v-if="layout === 'cards'" @click="team.meetingOpen = true">Town hall meeting</BaseButton>
          <BaseButton variant="primary" @click="openEditor()"><Plus :size="13" aria-hidden="true" /> New agent</BaseButton>
        </header>
        <AgentTown v-if="layout === 'town'" :agents="[...team.agents, ...team.helpers]" :notes="team.notes" :chatting="chattingWith" :visit="team.visit" @talk="chattingWith = $event.id" />
        <ul v-else class="grid grid-cols-3 gap-3 max-xl:grid-cols-2 max-md:grid-cols-1">
          <li v-for="a in team.agents" :key="a.id" class="flex flex-col gap-3 rounded-card border bg-panel-bg p-4" :class="working(a) ? 'border-accent-lime' : 'border-border-subtle'">
            <div class="flex items-start gap-3">
              <AgentAvatar :id="a.id" />
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-1.5">
                  <h3 class="truncate text-[14px] font-semibold">{{ a.label }}</h3>
                  <span v-if="a.custom" class="rounded-control bg-panel-hover px-1.5 py-0.5 text-[11px] text-text-secondary">Custom</span>
                  <span v-else-if="team.isEdited(a)" class="rounded-control bg-accent-lime-soft px-1.5 py-0.5 text-[11px] text-accent-lime">Edited</span>
                </div>
                <p class="mt-0.5 line-clamp-2 text-xs text-text-secondary">{{ a.role || a.prompt.split("\n")[0] }}</p>
              </div>
            </div>
            <div class="rounded-control border px-3 py-2 text-xs" :class="PHASE[phase(a)].box" role="status" aria-live="polite">
              <div class="flex items-center gap-1.5 font-semibold">
                <LoaderCircle v-if="phase(a) === 'working'" :size="12" class="animate-spin" aria-hidden="true" />
                <span v-else class="size-1.5 rounded-full" :class="PHASE[phase(a)].dot" aria-hidden="true" />
                {{ PHASE[phase(a)].label }}
                <span v-if="note(a) && (phase(a) === 'working' || phase(a) === 'waiting')" class="ml-auto font-normal tabular-nums text-text-secondary">{{ seconds(a) }}s</span>
              </div>
              <p v-if="note(a)" class="mt-1 line-clamp-3 break-words text-text-secondary">{{ note(a)!.text }}</p>
              <p v-if="helperNote(a)" class="mt-1 line-clamp-2 break-words border-l-2 border-accent-lime pl-2 text-text-secondary">Helper: {{ helperNote(a)!.text }}</p>
            </div>
            <dl class="grid grid-cols-[3.5rem_1fr] gap-x-2 gap-y-1 text-xs">
              <dt class="text-text-secondary">Main</dt>
              <dd class="truncate font-mono" :title="`${a.primary.provider}: ${a.primary.model}`">{{ providerName(a.primary.provider) }} · {{ a.primary.model }}</dd>
              <dt class="text-text-secondary">Backup</dt>
              <dd class="truncate font-mono" :title="`${a.fallback.provider}: ${a.fallback.model}`">{{ providerName(a.fallback.provider) }} · {{ a.fallback.model }}</dd>
            </dl>
            <ul class="flex flex-wrap gap-1" :aria-label="`${a.label} tools`">
              <li v-for="t in a.tools" :key="t" class="rounded-control border border-border-subtle px-1.5 py-0.5 text-[11px] text-text-secondary">{{ toolLabel(t) }}</li>
              <li v-if="a.tools.length === 0" class="text-[11px] text-text-secondary">Plans only, no tools</li>
            </ul>
            <div class="mt-auto flex gap-2">
              <BaseButton size="sm" variant="primary" class="flex-1" @click="chattingWith = a.id"><MessageCircle :size="12" aria-hidden="true" /> Chat</BaseButton>
              <BaseButton size="sm" class="flex-1" @click="openEditor(a)"><Pencil :size="12" aria-hidden="true" /> Edit</BaseButton>
              <BaseButton v-if="a.custom" size="sm" variant="ghost" :aria-label="`Delete ${a.label}`" @click="confirmRemove = a.id"><Trash2 :size="12" aria-hidden="true" /></BaseButton>
            </div>
          </li>
        </ul>
      </section>
    </div>
  </PageContainer>

  <AgentChat v-if="chatAgent" :agent="chatAgent" @close="chattingWith = undefined" @edit="openEditor(chatAgent)" />
  <TownHall v-if="team.meetingOpen" />
  <AgentEditor :open="editorOpen" :agent="editing" :error="editorError" @save="saveEditor" @remove="confirmRemove = $event" @close="editorOpen = false" />
  <ConfirmDialog
    :open="confirmRemove !== undefined"
    title="Delete this agent?"
    message="The agent and its prompt are removed. Built-in positions cannot be deleted."
    confirm-label="Delete"
    danger
    @confirm="removeConfirmed"
    @cancel="confirmRemove = undefined"
  />
</template>
