<script setup lang="ts">
import { computed, ref } from "vue";
import { RouterLink } from "vue-router";
import { Check, Footprints, TowerControl, X } from "lucide-vue-next";
import AgentTown from "./AgentTown.vue";
import BaseButton from "../common/BaseButton.vue";
import { useServicesStore } from "../../stores/services";
import { useSitesStore } from "../../stores/sites";
import { useTeamStore } from "../../stores/team";
import { useTerminalsStore } from "../../stores/terminals";
import { TOWNS, useTownsStore, type TownId } from "../../stores/towns";

/** The capital lies between the towns. No team works here: a house stands for each town, and the palace watches over everything. */
const towns = useTownsStore();
const services = useServicesStore();
const sites = useSitesStore();
const terminals = useTerminalsStore();
const teams = { dev: useTeamStore("dev"), research: useTeamStore("research") };
/** Each town's house stands closest to the way there. */
const HOUSES: Record<TownId, string> = { dev: "capital/forge", research: "capital/cottage" };

const overview = computed(() =>
  TOWNS.map(({ id }) => {
    const team = teams[id];
    const busy = Object.entries(team.notes).filter(([, n]) => n.phase === "working" || n.phase === "waiting" || n.phase === "paused");
    const state = team.approval ? "Needs approval" : busy.length ? `${busy.length} working` : team.running ? "Working" : "Quiet";
    return { id, name: towns.names[id], team, busy, state, active: !!team.approval || busy.length > 0 || team.running };
  }),
);
const lights = computed(() => overview.value.filter((t) => t.active).map((t) => HOUSES[t.id]));
const waiting = computed(() => overview.value.filter((t) => t.team.approval));

const commands = computed(() => terminals.tabs.filter((t) => t.command && !t.exited).length + teams.dev.commandsRunning + teams.research.commandsRunning);
const failed = computed(() => services.services.filter((s) => s.status === "error"));
const troubled = computed(() => sites.sites.filter((s) => s.status === "error" || s.status === "needs_attention"));
const facts = computed(() => [
  { label: "Services", to: "/services", value: `${services.runningCount} of ${services.installed.length} running`, warn: failed.value.map((s) => `${s.name} failed`).join(", ") },
  { label: "Sites", to: "/sites", value: `${sites.onlineCount} of ${sites.sites.length} online`, warn: troubled.value.length ? `${troubled.value.length} need${troubled.value.length === 1 ? "s" : ""} attention` : "" },
  { label: "Commands", to: "/terminal", value: commands.value ? `${commands.value} running` : "None running", warn: "" },
]);
const alarm = computed(() => waiting.value.length > 0 || failed.value.length > 0);

const map = ref<InstanceType<typeof AgentTown>>();
const tower = ref<HTMLDialogElement>();
function goTo(id: TownId) {
  tower.value?.close();
  map.value?.go(id);
}
</script>

<template>
  <AgentTown ref="map" :agents="[]" :notes="{}" :lights="lights">
    <template #bar>
      <span v-if="waiting.length" class="mr-auto text-xs text-warning" role="status">{{ waiting.map((t) => t.name).join(" and ") }} {{ waiting.length === 1 ? "needs" : "need" }} your approval</span>
      <BaseButton size="sm" @click="tower?.showModal()"><TowerControl :size="13" aria-hidden="true" /> Watchtower</BaseButton>
    </template>

    <template #map="{ building }">
      <template v-for="t in overview" :key="t.id">
        <button type="button" class="house" :style="building(HOUSES[t.id]).box" :aria-label="`Walk to ${t.name}`" :title="`Walk to ${t.name}`" @click="goTo(t.id)" />
        <span class="sign" :class="{ warn: t.team.approval }" :style="building(HOUSES[t.id]).roof" aria-hidden="true">{{ t.name }}<small>{{ t.state }}</small></span>
      </template>
      <button type="button" class="sign door" :class="{ warn: alarm }" :style="building('capital/palace').door" @click="tower?.showModal()">Watchtower<small>{{ alarm ? "Needs you" : "All calm" }}</small></button>
    </template>

    <template #help>
      Each house stands for a town: it lights up while that town's team works. Click a house, or walk over the wooden bridge or through the stone gate, to go there. The palace is your watchtower: it shows both teams, your services and your sites. Move with WASD, the arrow keys or a click, and press G to wave, H to harvest and F to feed the animals.
    </template>
  </AgentTown>

  <dialog
    ref="tower"
    aria-label="Watchtower"
    class="m-auto max-h-[90vh] w-[min(44rem,92vw)] overflow-auto rounded-card border border-border-subtle bg-panel-bg p-5 text-text-primary backdrop:bg-black/60"
    @keydown.esc.prevent="tower?.close()"
  >
    <header class="mb-4 flex items-center gap-3">
      <h2 class="flex-1 text-base font-semibold">Watchtower</h2>
      <BaseButton size="sm" variant="ghost" aria-label="Close" @click="tower?.close()"><X :size="14" aria-hidden="true" /></BaseButton>
    </header>
    <div class="grid grid-cols-2 gap-3 max-md:grid-cols-1">
      <section v-for="t in overview" :key="t.id" class="flex flex-col gap-3 rounded-card border p-4" :class="t.team.approval ? 'border-warning/70' : 'border-border-subtle'">
        <div class="flex items-center gap-2">
          <h3 class="min-w-0 flex-1 truncate text-[14px] font-semibold">{{ t.name }}</h3>
          <span class="text-xs" :class="t.team.approval ? 'text-warning' : t.active ? 'text-accent-lime' : 'text-text-secondary'">{{ t.state }}</span>
        </div>
        <ul v-if="t.busy.length" class="space-y-1 text-xs text-text-secondary">
          <li v-for="[who, n] in t.busy" :key="who" class="line-clamp-2 break-words"><b class="text-text-primary">{{ who }}</b>: {{ n.text }}</li>
        </ul>
        <p v-else class="text-xs text-text-secondary">{{ t.team.agents.length }} agents, nothing to do right now.</p>
        <div v-if="t.team.approval" class="text-xs">
          <p><b>{{ t.team.approval.agent }}</b> needs your approval:</p>
          <code class="mt-1 block max-h-32 overflow-auto break-all font-mono text-text-secondary">{{ t.team.approval.detail }}</code>
          <div class="mt-2 flex gap-2">
            <BaseButton size="sm" variant="primary" @click="t.team.decide(true)"><Check :size="12" aria-hidden="true" /> Allow</BaseButton>
            <BaseButton size="sm" @click="t.team.decide(false)"><X :size="12" aria-hidden="true" /> Deny</BaseButton>
          </div>
        </div>
        <BaseButton size="sm" class="mt-auto self-start" @click="goTo(t.id)"><Footprints :size="12" aria-hidden="true" /> Walk there</BaseButton>
      </section>
    </div>
    <ul class="mt-3 grid grid-cols-3 gap-3 max-md:grid-cols-1">
      <li v-for="f in facts" :key="f.label">
        <RouterLink :to="f.to" class="block rounded-card border border-border-subtle p-3 hover:bg-panel-hover">
          <span class="text-xs text-text-secondary">{{ f.label }}</span>
          <span class="block text-[13px] font-semibold">{{ f.value }}</span>
          <span v-if="f.warn" class="block text-xs text-warning">{{ f.warn }}</span>
        </RouterLink>
      </li>
    </ul>
  </dialog>
</template>

<style scoped>
.house {
  position: absolute;
  padding: 0;
  border: 0;
  background: none;
  cursor: pointer;
}
.house:hover,
.house:focus-visible {
  outline: 2px solid rgba(255, 226, 122, 0.9);
  border-radius: 6px;
}
.sign {
  position: absolute;
  z-index: 26;
  display: flex;
  flex-direction: column;
  align-items: center;
  transform: translate(-50%, -50%);
  padding: 1px 6px 2px;
  border: 1px solid #8a6a3e;
  border-radius: 3px;
  background: #3b2a1a;
  color: #f3e6c4;
  font-weight: 700;
  line-height: 1.15;
  white-space: nowrap;
  pointer-events: none;
}
.sign small {
  font-size: 0.85em;
  font-weight: 500;
  color: #cdb88a;
}
.sign.door {
  cursor: pointer;
  pointer-events: auto;
}
.sign.door:hover,
.sign.door:focus-visible {
  border-color: #ffe27a;
}
.sign.warn {
  border-color: #f0b429;
}
.sign.warn small {
  color: #ffd166;
}
</style>
