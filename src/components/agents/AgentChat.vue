<script setup lang="ts">
import { computed, nextTick, ref, watch } from "vue";
import { LoaderCircle, Pencil, Send, Square, Trash2, X } from "lucide-vue-next";
import AgentAvatar from "./AgentAvatar.vue";
import BaseButton from "../common/BaseButton.vue";
import { type AgentDef, useTeamStore } from "../../stores/team";

const props = defineProps<{ agent: AgentDef }>();
const emit = defineEmits<{ close: []; edit: [] }>();

const team = useTeamStore();
const text = ref("");
const box = ref<HTMLTextAreaElement>();
const list = ref<HTMLElement>();
const lines = computed(() => team.chats[props.agent.id] ?? []);
/** This agent is in the middle of the running work, so it cannot chat right now. */
const busy = computed(() => team.isBusy(props.agent.label));
const aside = computed(() => team.asides[props.agent.id]);
const busyNote = computed(() => aside.value ?? (busy.value ? team.notes[props.agent.label]?.text : undefined));

watch(
  () => [props.agent.id, lines.value.length, busyNote.value] as const,
  async () => {
    await nextTick();
    list.value?.scrollTo({ top: list.value.scrollHeight });
  },
  { immediate: true },
);
watch(
  () => props.agent.id,
  async () => {
    await nextTick();
    box.value?.focus();
  },
  { immediate: true },
);

function send() {
  const message = text.value.trim();
  if (!message || busy.value || aside.value) return;
  text.value = "";
  void team.talk(props.agent.id, message);
}
</script>

<template>
  <aside class="fixed bottom-24 right-4 z-40 flex h-[30rem] max-h-[calc(100vh-7rem)] w-[24rem] max-w-[calc(100vw-2rem)] flex-col rounded-card border border-accent-lime bg-panel-bg shadow-2xl" :aria-label="`Chat with ${agent.label}`" @keydown.esc="emit('close')">
    <header class="flex items-center gap-2 border-b border-border-subtle px-3 py-2">
      <AgentAvatar :id="agent.id" />
      <div class="min-w-0 flex-1">
        <h3 class="truncate text-[14px] font-semibold">{{ agent.label }}</h3>
        <p class="truncate text-xs text-text-secondary">{{ agent.role }}</p>
      </div>
      <BaseButton size="sm" variant="ghost" :aria-label="`Edit ${agent.label}`" title="Edit agent" @click="emit('edit')"><Pencil :size="13" aria-hidden="true" /></BaseButton>
      <BaseButton size="sm" variant="ghost" aria-label="Clear conversation" title="Clear conversation" :disabled="busy || !!aside || !lines.length" @click="team.clearChat(agent.id)"><Trash2 :size="13" aria-hidden="true" /></BaseButton>
      <BaseButton size="sm" variant="ghost" aria-label="Close chat" @click="emit('close')"><X :size="14" aria-hidden="true" /></BaseButton>
    </header>

    <div ref="list" class="flex flex-1 flex-col gap-2 overflow-y-auto px-3 py-3 text-[13px]" role="log" aria-live="polite">
      <p v-if="!lines.length" class="m-auto max-w-[16rem] text-center text-text-secondary">Say hello, or ask about your project. {{ agent.label }} remembers this conversation, even after you close the app.</p>
      <p
        v-for="(l, i) in lines"
        :key="i"
        class="max-w-[88%] whitespace-pre-wrap break-words rounded-lg px-3 py-2"
        :class="l.from === 'you' ? 'self-end bg-accent-lime-soft' : l.from === 'error' ? 'self-start border border-danger/60 text-danger' : l.from === 'team' ? 'self-start border border-dashed border-border-strong text-text-secondary' : 'self-start bg-panel-hover'"
      >{{ l.text }}</p>
      <p v-if="busyNote" class="flex items-center gap-2 text-xs text-text-secondary">
        <LoaderCircle :size="12" class="shrink-0 animate-spin" aria-hidden="true" />
        <span class="break-words">{{ busyNote }}</span>
      </p>
    </div>

    <div v-if="team.approval" class="border-t border-accent-lime px-3 py-2" role="alertdialog" aria-label="Approval needed">
      <p class="mb-2 break-words text-xs">
        <b>{{ team.approval.agent }}</b> wants to {{ { write_file: "write", run_cmd: "run", open_project: "work in", serverapp: "use ServerApp to" }[team.approval.kind] }}
        <code class="font-mono">{{ team.approval.detail }}</code>
      </p>
      <div class="flex gap-2">
        <BaseButton size="sm" variant="primary" @click="team.decide(true)">Allow</BaseButton>
        <BaseButton size="sm" @click="team.decide(false)">Deny</BaseButton>
      </div>
    </div>

    <form class="flex items-end gap-2 border-t border-border-subtle px-3 py-2" @submit.prevent="send">
      <textarea ref="box" v-model="text" rows="2" :placeholder="busy ? `${agent.label} is working…` : team.running ? `Ask ${agent.label} while the team works…` : `Message ${agent.label}…`" :aria-label="`Message ${agent.label}`" class="flex-1 resize-none rounded-control border border-border-strong bg-app-bg px-2.5 py-1.5 text-[13px] text-text-primary" @keydown.enter.exact.prevent="send" />
      <BaseButton v-if="aside" type="button" aria-label="Stop this reply" title="Stop this reply" @click="team.stopAside(agent.id)"><Square :size="13" aria-hidden="true" /></BaseButton>
      <BaseButton v-else-if="busy" type="button" aria-label="Stop the team" title="Stop the team" @click="team.stop()"><Square :size="13" aria-hidden="true" /></BaseButton>
      <BaseButton v-else type="submit" variant="primary" aria-label="Send" :disabled="!text.trim()"><Send :size="13" aria-hidden="true" /></BaseButton>
    </form>
  </aside>
</template>
