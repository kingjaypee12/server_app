<script setup lang="ts">
import { LoaderCircle, LogOut, Play, Send, Square, Trash2 } from "lucide-vue-next";
import { computed, nextTick, onMounted, onUnmounted, ref, watch } from "vue";
import BaseButton from "../common/BaseButton.vue";
import { useTeamStore } from "../../stores/team";
import { portraitFor } from "./village/avatars";

/** Inside the Town Hall: the team around a table, you at its foot. */
const team = useTeamStore();
const text = ref("");
const box = ref<HTMLTextAreaElement>();
const list = ref<HTMLElement>();

const portraits = ref<Record<string, string>>({});
watch(
  () => team.agents.map((a) => a.id),
  (ids) => {
    for (const id of [...ids, "you"]) {
      if (portraits.value[id]) continue;
      portraitFor(id).then(
        (src) => (portraits.value = { ...portraits.value, [id]: src }),
        () => {},
      );
    }
  },
  { immediate: true },
);

/** The Lead sits at the head, you at the foot, everyone else down the two long sides. */
const seats = computed(() => {
  const at = (id: string, label: string, degrees: number) => {
    const r = (degrees * Math.PI) / 180;
    return { id, label, x: 50 + 39 * Math.cos(r), y: 54 + 33 * Math.sin(r), busy: id !== "you" && team.isBusy(label) };
  };
  const others = team.agents.filter((a) => a.id !== "lead");
  const right = Math.ceil(others.length / 2);
  const spread = (i: number, n: number) => (n === 1 ? 0 : -48 + (96 * i) / (n - 1));
  const lead = team.agents.find((a) => a.id === "lead");
  return [
    ...(lead ? [at(lead.id, lead.label, -90)] : []),
    ...others.map((a, i) => at(a.id, a.label, i < right ? spread(i, right) : 180 - spread(i - right, others.length - right))),
    at("you", "You", 90),
  ];
});
const label = (who: string) => seats.value.find((s) => s.id === who)?.label ?? who;
/** The bubble over the table shows whoever spoke last. */
const last = computed(() => {
  const line = team.meeting[team.meeting.length - 1];
  return team.speaking ? { who: team.speaking, text: "…" } : line;
});

watch(
  () => [team.meeting.length, team.speaking] as const,
  async () => {
    await nextTick();
    list.value?.scrollTo({ top: list.value.scrollHeight });
  },
  { immediate: true },
);

function send() {
  const message = text.value.trim();
  if (!message || team.speaking) return;
  text.value = "";
  void team.meet(message);
}
function leave() {
  team.meetingOpen = false;
}
/** Caught first, so Esc leaves the hall without also leaving the town's full screen. */
function escape(e: KeyboardEvent) {
  if (e.key !== "Escape") return;
  e.preventDefault();
  leave();
}
let before: HTMLElement | null = null;
onMounted(() => {
  before = document.activeElement as HTMLElement | null;
  window.addEventListener("keydown", escape, true);
  box.value?.focus();
});
onUnmounted(() => {
  window.removeEventListener("keydown", escape, true);
  before?.focus?.({ preventScroll: true });
});
</script>

<template>
  <Teleport to="body">
    <div class="fixed inset-0 z-50 flex gap-3 bg-app-bg p-3 max-md:flex-col max-md:overflow-y-auto" role="dialog" aria-modal="true" aria-label="Town hall meeting">
      <div class="flex min-w-0 flex-1 flex-col gap-2">
        <header class="flex items-center gap-2">
          <h2 class="flex-1 text-[15px] font-semibold">Town hall meeting</h2>
          <BaseButton size="sm" @click="leave"><LogOut :size="13" aria-hidden="true" /> Leave the hall (Esc)</BaseButton>
        </header>
        <div class="stage">
          <div class="room">
            <div class="wall" aria-hidden="true">
              <span class="window" /><span class="banner" /><span class="window" /><span class="banner" /><span class="window" />
            </div>
            <div class="rug" aria-hidden="true" />
            <div class="table" aria-hidden="true"><span class="paper" /><span class="paper" /><span class="paper" /></div>
            <div
              v-for="s in seats"
              :key="s.id"
              class="seat"
              :class="{ talking: team.speaking === s.id, away: s.busy }"
              :style="{ left: `${s.x}%`, top: `${s.y}%`, zIndex: Math.round(s.y) }"
            >
              <img v-if="portraits[s.id]" :src="portraits[s.id]" alt="" />
              <span class="name">{{ s.label }}<small v-if="s.busy"> (at work)</small></span>
            </div>
            <p v-if="last" class="speech" aria-hidden="true"><b>{{ label(last.who) }}:</b> {{ last.text }}</p>
          </div>
        </div>
      </div>

      <aside class="flex w-[22rem] shrink-0 flex-col rounded-card border border-border-subtle bg-panel-bg max-md:w-full" aria-label="Meeting notes">
        <header class="flex items-center gap-2 border-b border-border-subtle px-3 py-2">
          <h3 class="flex-1 text-[14px] font-semibold">Minutes</h3>
          <BaseButton size="sm" variant="ghost" aria-label="Start a new meeting" title="Start a new meeting" :disabled="!team.meeting.length" @click="team.clearMeeting()"><Trash2 :size="13" aria-hidden="true" /></BaseButton>
        </header>
        <div ref="list" class="flex min-h-40 flex-1 flex-col gap-2 overflow-y-auto px-3 py-3 text-[13px]" role="log" aria-live="polite">
          <p v-if="!team.meeting.length" class="m-auto max-w-[16rem] text-center text-text-secondary">Talk to the team. The Lead answers and brings in whoever is needed. Name someone to ask them, or say “everyone” to go round the table. Nothing changes until you start a task.</p>
          <p
            v-for="(l, i) in team.meeting"
            :key="i"
            class="max-w-[92%] whitespace-pre-wrap break-words rounded-lg px-3 py-2"
            :class="l.who === 'you' ? 'self-end bg-accent-lime-soft' : l.failed ? 'self-start border border-danger/60 text-danger' : 'self-start bg-panel-hover'"
          ><b v-if="l.who !== 'you'" class="block text-xs">{{ label(l.who) }}</b>{{ l.text }}</p>
          <p v-if="team.speaking" class="flex items-center gap-2 text-xs text-text-secondary">
            <LoaderCircle :size="12" class="animate-spin" aria-hidden="true" /> {{ label(team.speaking) }} is speaking…
          </p>
        </div>
        <div v-if="team.approval" class="border-t border-accent-lime px-3 py-2" role="alertdialog" aria-label="Approval needed">
          <p class="mb-2 break-words text-xs">The running task needs you: <b>{{ team.approval.agent }}</b> · <code class="font-mono">{{ team.approval.detail }}</code></p>
          <div class="flex gap-2">
            <BaseButton size="sm" variant="primary" @click="team.decide(true)">Allow</BaseButton>
            <BaseButton size="sm" @click="team.decide(false)">Deny</BaseButton>
          </div>
        </div>
        <div v-if="team.meeting.length && !team.speaking" class="border-t border-border-subtle px-3 py-2">
          <p v-if="team.meetingTask" class="mb-2 max-h-24 overflow-y-auto whitespace-pre-wrap break-words text-xs"><b>Proposed task:</b> {{ team.meetingTask }}</p>
          <BaseButton size="sm" class="w-full" :variant="team.meetingTask ? 'primary' : 'secondary'" :disabled="team.running || !team.root.trim()" @click="team.actOnMeeting()">
            <Play :size="13" aria-hidden="true" /> {{ team.meetingTask ? "Start this task" : "Have the team do this" }}
          </BaseButton>
          <p v-if="team.running" class="mt-1 text-xs text-text-secondary">The team is already working. You can start this when it finishes.</p>
          <p v-else-if="!team.root.trim()" class="mt-1 text-xs text-text-secondary">Choose a project folder on the Agents page first.</p>
        </div>
        <form class="flex items-end gap-2 border-t border-border-subtle px-3 py-2" @submit.prevent="send">
          <textarea ref="box" v-model="text" rows="2" placeholder="Ask the team, or name someone…" aria-label="Say something to the meeting" class="flex-1 resize-none rounded-control border border-border-strong bg-app-bg px-2.5 py-1.5 text-[13px] text-text-primary" @keydown.enter.exact.prevent="send" />
          <BaseButton v-if="team.speaking" type="button" aria-label="Stop the meeting" title="Stop" @click="team.stopMeeting()"><Square :size="13" aria-hidden="true" /></BaseButton>
          <BaseButton v-else type="submit" variant="primary" aria-label="Send" :disabled="!text.trim()"><Send :size="13" aria-hidden="true" /></BaseButton>
        </form>
      </aside>
    </div>
  </Teleport>
</template>

<style scoped>
.stage {
  display: grid;
  flex: 1;
  min-height: 0;
  place-items: center;
  container-type: size;
}
/* as large as the space allows, keeping the room's shape */
.room {
  position: relative;
  width: min(100cqw, 150cqh);
  aspect-ratio: 3 / 2;
  overflow: hidden;
  container-type: inline-size;
  border: 4px solid #4a2f1a;
  border-radius: 10px;
  background: repeating-linear-gradient(90deg, transparent 0 5.8%, rgba(0, 0, 0, 0.18) 5.8% 6%), #9a6a3c;
}
.wall {
  display: flex;
  height: 14%;
  align-items: center;
  justify-content: space-around;
  border-bottom: 0.8cqw solid #5b3a20;
  background: #d9c29a;
}
.window {
  width: 9%;
  height: 68%;
  border: 0.5cqw solid #5b3a20;
  background: linear-gradient(#bfe3ff, #7fbdf0);
}
.banner {
  width: 4%;
  height: 90%;
  background: #2f56a6;
  clip-path: polygon(0 0, 100% 0, 100% 100%, 50% 78%, 0 100%);
}
.rug {
  position: absolute;
  inset: 24% 14% 8%;
  border: 0.7cqw solid #d8b25c;
  border-radius: 50%;
  background: #8c2f3a;
}
.table {
  position: absolute;
  display: flex;
  inset: 36% 22% 22%;
  align-items: center;
  justify-content: space-evenly;
  border: 0.7cqw solid #4a2f1a;
  border-radius: 45%;
  background: #7a4d28;
  box-shadow: 0 1.4cqw 0 rgba(0, 0, 0, 0.28);
}
.paper {
  width: 6%;
  height: 18%;
  transform: rotate(-6deg);
  background: #f1e7cf;
}
.seat {
  position: absolute;
  display: flex;
  flex-direction: column;
  align-items: center;
  transform: translate(-50%, -60%);
}
.seat img {
  width: 7cqw;
  image-rendering: pixelated;
}
.seat.talking img {
  filter: drop-shadow(0 0 0.8cqw #ffe27a);
  animation: nod 0.7s ease-in-out infinite alternate;
}
.seat.away {
  opacity: 0.4;
}
.name {
  padding: 1px 6px;
  border-radius: 4px;
  background: rgba(20, 14, 8, 0.8);
  color: #fff;
  font-size: max(10px, 1.5cqw);
  font-weight: 600;
  white-space: nowrap;
}
.speech {
  position: absolute;
  z-index: 200;
  top: 54%;
  left: 50%;
  display: -webkit-box;
  width: 36%;
  overflow: hidden;
  transform: translate(-50%, -50%);
  -webkit-box-orient: vertical;
  -webkit-line-clamp: 5;
  padding: 0.8cqw 1.2cqw;
  border: 2px solid #5b3a20;
  border-radius: 8px;
  background: #fdf6e3;
  color: #2a1a10;
  font-size: max(11px, 1.55cqw);
}
@keyframes nod {
  to {
    transform: translateY(-0.5cqw);
  }
}
@media (prefers-reduced-motion: reduce) {
  .seat.talking img {
    animation: none;
  }
}
@media (max-width: 768px) {
  .stage {
    min-height: 260px;
  }
}
</style>
