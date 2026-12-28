<script setup lang="ts">
import { nextTick, ref, watch } from "vue";
import { Check, Pencil, X } from "lucide-vue-next";
import CapitalTown from "../components/agents/CapitalTown.vue";
import TownTeam from "../components/agents/TownTeam.vue";
import BaseButton from "../components/common/BaseButton.vue";
import PageContainer from "../components/layout/PageContainer.vue";
import { useTeamStore } from "../stores/team";
import { MAX_TOWN_NAME, PLACES, useTownsStore, type PlaceId } from "../stores/towns";

const towns = useTownsStore();
const teams = { dev: useTeamStore("dev"), research: useTeamStore("research") };
/** Work goes on in the town you are not looking at, so its tab says when it needs you. */
const state = (id: PlaceId) => (id === "capital" ? "" : teams[id].approval ? "Needs approval" : teams[id].running ? "Working" : "");

const renaming = ref(false);
const name = ref("");
const error = ref<string>();
const box = ref<HTMLInputElement>();
async function startRename() {
  name.value = towns.names[towns.active];
  error.value = undefined;
  renaming.value = true;
  await nextTick();
  box.value?.select();
}
function saveName() {
  error.value = towns.rename(towns.active, name.value);
  if (!error.value) renaming.value = false;
}
// you can also get to another place on foot
watch(() => towns.active, () => (renaming.value = false));
</script>

<template>
  <PageContainer>
    <div class="mb-5 flex flex-wrap items-center gap-2">
      <div class="flex rounded-control border border-border-subtle p-0.5" role="group" aria-label="Place">
        <button
          v-for="t in PLACES"
          :key="t.id"
          type="button"
          class="flex items-center gap-2 rounded-control px-3 py-1.5 text-[13px] font-semibold"
          :class="towns.active === t.id ? 'bg-accent-lime-soft text-accent-lime' : 'text-text-secondary hover:text-text-primary'"
          :aria-pressed="towns.active === t.id"
          @click="towns.active = t.id"
        >
          {{ towns.names[t.id] }}
          <span v-if="state(t.id)" class="text-[11px] font-normal" :class="state(t.id) === 'Needs approval' ? 'text-warning' : 'text-text-secondary'">{{ state(t.id) }}</span>
        </button>
      </div>
      <BaseButton v-if="!renaming" size="sm" variant="ghost" @click="startRename"><Pencil :size="12" aria-hidden="true" /> Rename</BaseButton>
      <form v-else class="flex items-center gap-2" @submit.prevent="saveName" @keydown.esc.prevent="renaming = false">
        <input ref="box" v-model="name" type="text" :maxlength="MAX_TOWN_NAME" aria-label="Town name" autocomplete="off" class="h-8 rounded-control border border-border-strong bg-app-bg px-2.5 text-[13px] text-text-primary" />
        <BaseButton size="sm" type="submit" variant="primary"><Check :size="12" aria-hidden="true" /> Save</BaseButton>
        <BaseButton size="sm" @click="renaming = false"><X :size="12" aria-hidden="true" /> Cancel</BaseButton>
      </form>
      <p v-if="renaming && error" class="text-xs text-danger" role="alert">{{ error }}</p>
    </div>
    <CapitalTown v-if="towns.active === 'capital'" />
    <TownTeam v-else :key="towns.active" />
  </PageContainer>
</template>
