<script setup lang="ts">
import { Maximize2, Minimize2, Users } from "lucide-vue-next";
import { computed, nextTick, onMounted, onUnmounted, ref, shallowRef, watch } from "vue";
import { positionOf, useTeamStore } from "../../stores/team";
import type { AgentDef, AgentNote, Phase } from "../../stores/team";
import { useTerminalsStore } from "../../stores/terminals";
import { useTownsStore, type PlaceId } from "../../stores/towns";
import { boxOf, canStand, createScene, findPath, follow, L, loadSprites, nearestFree, useMap, type Exit, type Pt, type VillageObject, type Walker } from "./village/engine";
import { createFishing } from "./village/fishing";
import { createForage } from "./village/forage";
import { createGreetings } from "./village/greetings";
import { createLife, roadSpot } from "./village/life";
import { createMill } from "./village/mill";

const props = defineProps<{ agents: AgentDef[]; notes: Record<string, AgentNote>; chatting?: string; visit?: { who: string; to: string }; lights?: string[] }>();
const emit = defineEmits<{ talk: [agent: AgentDef] }>();

const towns = useTownsStore();
const here = towns.active;
/** Approvals are asked on the page behind, so full screen has to show them too. The capital has no team. */
const team = here === "capital" ? undefined : useTeamStore(here);
useMap(here); // before anything below looks at the map
const arrival = towns.takeArrival();
const full = ref(arrival?.full ?? false);
async function toggleFull() {
  full.value = !full.value;
  await nextTick();
  town.value?.focus({ preventScroll: true });
}
function escape(e: KeyboardEvent) {
  if (full.value && e.key === "Escape" && !e.defaultPrevented) full.value = false;
}
onMounted(() => window.addEventListener("keydown", escape));
onUnmounted(() => window.removeEventListener("keydown", escape));

/** World units per second. A town is 1536 wide. */
const SPEED = 170;

interface Site {
  key: string;
  label: string;
  sub?: string;
  object?: VillageObject;
  /** Where an agent stands while using it. */
  spot: Pt;
  owner?: string; // agent id
}

/** A building in the village, found by the name of its piece. */
function site(key: string, sprite: string, label: string, sub?: string, owner?: string): Site {
  const object = L.objects.find((o) => o[0] === sprite);
  const spot = object ? { x: object[1], y: object[2] + 16 } : { x: L.w / 2, y: L.h / 2 };
  return { key, label, sub, object, spot, owner };
}
const HALL = site("hall", here === "dev" ? "dev/town_hall" : "research/hall", "Town Hall", "Lead", "lead");
const TOWN_HOMES: Record<PlaceId, Record<string, Site>> = {
  capital: {},
  dev: {
    lead: HALL,
    frontend: site("home:frontend", "dev/house_red", "Frontend", undefined, "frontend"),
    backend: site("home:backend", "dev/house_green", "Backend", undefined, "backend"),
    devops: site("home:devops", "dev/inn", "DevOps", undefined, "devops"),
    testing: site("home:testing", "dev/house_purple", "Testing", undefined, "testing"),
    security: site("home:security", "dev/stall_blue", "Security", undefined, "security"),
  },
  research: {
    lead: HALL,
    researcher: site("home:researcher", "research/observatory", "Researcher", undefined, "researcher"),
    analyst: site("home:analyst", "research/house_purple", "Analyst", undefined, "analyst"),
    "fact-checker": site("home:fact-checker", "research/house_orange", "Fact Checker", undefined, "fact-checker"),
    writer: site("home:writer", "research/house_green", "Writer", undefined, "writer"),
  },
};
const HOMES = TOWN_HOMES[here];
const PLACES: Record<string, Site> = {
  hall: HALL,
  library: site("library", here === "dev" ? "dev/shop" : "research/library", "Library", "reading files"),
  workshop: site("workshop", here === "dev" ? "dev/workshop" : "research/forge", "Workshop", "writing files"),
  control: site("control", here === "dev" ? "dev/windmill" : "research/windmill", "Control mill", "running commands"),
  gate: here === "research" ? site("gate", "research/gate", "Gate", "checking sites") : { key: "gate", label: "Gate", sub: "checking sites", spot: { x: 341, y: 972 } },
};
/** Custom agents have no building; they wait around the town square. */
const SQUARE: Pt[] = [[660, 450], [876, 450], [660, 610], [876, 610], [700, 362], [836, 362], [590, 362], [946, 362], [590, 666], [946, 666], [420, 362], [1116, 666]].map(([x, y]) => ({ x, y }));
const TOOL_PLACE: Record<string, string> = { list_dir: "library", read_file: "library", write_file: "workshop", run_cmd: "control", http_probe: "gate", serverapp: "control" };

const homeOf = (a: AgentDef): Site => {
  // a helper stands beside the agent that started it
  const parent = a.helperOf ? props.agents.find((x) => x.id === a.helperOf) : undefined;
  if (parent) {
    const p = homeOf(parent);
    return { key: `home:${a.id}`, label: a.label, spot: { x: p.spot.x + 48, y: p.spot.y }, owner: a.id };
  }
  const own = HOMES[a.id];
  if (own) return a.id === "lead" ? { ...own, sub: a.label } : { ...own, label: a.label, sub: positionOf(a) || own.sub };
  const i = props.agents.filter((x) => !HOMES[x.id] && !x.helperOf).findIndex((x) => x.id === a.id);
  const p = SQUARE[i % SQUARE.length];
  return { key: `home:${a.id}`, label: a.label, spot: { x: p.x + Math.floor(i / SQUARE.length) * 24, y: p.y }, owner: a.id };
};

/** The buildings with a name sign. Only the ones whose agent exists, plus the shared places. */
const signs = computed(() => {
  const list: (Site & { agent?: AgentDef })[] = [];
  if (!team) return list; // the capital hangs up its own
  for (const a of props.agents) if (HOMES[a.id]) list.push({ ...homeOf(a), agent: a });
  list.push(PLACES.library, PLACES.workshop, PLACES.control, PLACES.gate);
  return list;
});

/** Where each agent wants to be. "Thinking" does not move an agent; using a tool does. */
const where = ref<Record<string, string>>({});
function placeFor(n: AgentNote | undefined, current: string): string {
  if (!n) return "home";
  if (n.phase === "waiting") return "hall";
  if (n.phase !== "working") return "home";
  return (n.act && TOOL_PLACE[n.act]) || current;
}
watch(
  () => [props.notes, props.agents] as const,
  () => {
    const next: Record<string, string> = {};
    for (const a of props.agents) next[a.label] = placeFor(props.notes[a.label], where.value[a.label] ?? "home");
    where.value = next;
  },
  { immediate: true },
);
const siteOf = (a: AgentDef): Site => {
  const p = where.value[a.label] ?? "home";
  return p === "home" ? homeOf(a) : PLACES[p];
};

/** Agents that share a place stand side by side. */
const targets = computed(() => {
  const groups = new Map<string, { site: Site; members: AgentDef[] }>();
  for (const a of props.agents) {
    const s = siteOf(a);
    const g = groups.get(s.key) ?? { site: s, members: [] };
    g.members.push(a);
    groups.set(s.key, g);
  }
  const out = new Map<string, Pt>();
  for (const { site: s, members } of groups.values()) members.forEach((a, i) => out.set(a.label, { x: s.spot.x + (i - (members.length - 1) / 2) * 44, y: s.spot.y }));
  // someone who went to talk stands beside their teammate
  const other = props.visit && out.get(props.visit.to);
  if (props.visit && other) out.set(props.visit.who, { x: other.x + 48, y: other.y });
  return out;
});

/** Buildings with someone working in them light up. */
const lit = computed(() => {
  const s = new Set<VillageObject>(L.objects.filter((o) => props.lights?.includes(o[0])));
  for (const a of props.agents) {
    const ph = props.notes[a.label]?.phase;
    const object = siteOf(a).object;
    if ((ph === "working" || ph === "waiting") && object) s.add(object);
  }
  return s;
});

// ---------------------------------------------------------------- walking

interface Actor extends Walker {
  path: Pt[];
  target: Pt;
  /** Strolling while there is nothing to do, and the seconds until the next stroll. */
  roaming?: boolean;
  rest?: number;
}
const actors = new Map<string, Actor>();
const live = shallowRef<Record<string, Pt>>({});
const reduced = typeof matchMedia === "function" && matchMedia("(prefers-reduced-motion: reduce)").matches;

function publish() {
  const next: Record<string, Pt> = {};
  for (const [k, a] of actors) next[k] = { x: a.x, y: a.y };
  live.value = next;
}
watch(
  [targets, () => props.agents],
  () => {
    props.agents.forEach((a) => {
      const wanted = targets.value.get(a.label);
      if (!wanted) return;
      const to = nearestFree(wanted);
      const actor = actors.get(a.label);
      if (!actor) {
        // a new helper steps out from beside its parent and walks to its own spot
        const parent = a.helperOf ? props.agents.find((x) => x.id === a.helperOf) : undefined;
        const from = (parent && !reduced && actors.get(parent.label)) || to;
        const path = from === to ? [] : findPath(from, to);
        actors.set(a.label, { x: from.x, y: from.y, path, target: to, dir: 0, walking: path.length > 0, id: a.look ?? a.id, small: !!a.helperOf });
      } else if (actor.target.x !== to.x || actor.target.y !== to.y) {
        actor.target = to;
        actor.roaming = false;
        if (reduced) Object.assign(actor, to, { path: [], walking: false });
        else actor.path = findPath(actor, to);
      }
    });
    for (const [k, gone] of [...actors])
      if (!props.agents.some((a) => a.label === k)) {
        life.hobbies.stop(gone);
        actors.delete(k);
      }
    publish();
  },
  { immediate: true },
);
// ---------------------------------------------------------------- your villager

const MY_SPEED = 260;
/** How close you must stand to an agent to talk. */
const REACH = 90;
const KEYS: Record<string, [number, number]> = { a: [-1, 0], arrowleft: [-1, 0], d: [1, 0], arrowright: [1, 0], w: [0, -1], arrowup: [0, -1], s: [0, 1], arrowdown: [0, 1] };
const start = nearestFree(arrival ?? L.start ?? { x: 768, y: 668 });
const me: Actor = { ...start, path: [], target: start, dir: 0, walking: false, id: "you" };
const myPos = shallowRef<Pt>({ ...start });
const held = new Set<string>();
let meeting: AgentDef | undefined; // who you are walking over to
const town = ref<HTMLDivElement>();

const distanceTo = (a: AgentDef) => {
  const p = actors.get(a.label);
  return p ? Math.hypot(p.x - me.x, p.y - me.y) : Infinity;
};
function walkTo(p: Pt) {
  const to = nearestFree(p);
  if (reduced) {
    Object.assign(me, to, { path: [] });
    myPos.value = { ...to };
  } else me.path = findPath(me, to);
}
/** Walk over to an agent, then start talking. */
function goTalk(a: AgentDef) {
  if (a.helperOf) return;
  town.value?.focus({ preventScroll: true });
  meeting = a;
  const p = actors.get(a.label);
  if (p && distanceTo(a) > REACH) walkTo({ x: p.x, y: p.y + 48 });
  arrive();
}
function arrive() {
  if (!meeting || me.path.length) return;
  const a = meeting;
  if (distanceTo(a) <= REACH) {
    meeting = undefined;
    me.dir = 2; // face them
    emit("talk", a);
  } else {
    const p = actors.get(a.label);
    // they moved while you were on the way; follow once they stop
    if (p && !p.path.length) {
      walkTo({ x: p.x, y: p.y + 48 });
      if (!me.path.length) meeting = undefined;
    }
  }
}
function groundClick(e: MouseEvent) {
  const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
  meeting = undefined;
  town.value?.focus({ preventScroll: true });
  walkTo({ x: ((e.clientX - r.left) * L.w) / r.width, y: ((e.clientY - r.top) * L.h) / r.height });
}
function keydown(e: KeyboardEvent) {
  if (e.ctrlKey || e.metaKey || e.altKey) return;
  const k = e.key.toLowerCase();
  if (k in KEYS) {
    e.preventDefault();
    held.add(k);
  } else if (k === "h" && !e.repeat) {
    e.preventDefault();
    harvest();
  } else if (k === "f" && !e.repeat) {
    e.preventDefault();
    feed();
  } else if (k === "g" && !e.repeat) {
    e.preventDefault();
    greet();
  } else if (k === "e" && nearby.value) {
    e.preventDefault();
    held.clear();
    emit("talk", nearby.value);
  }
}
const keyup = (e: KeyboardEvent) => held.delete(e.key.toLowerCase());
function stepMe(dt: number): boolean {
  let dx = 0;
  let dy = 0;
  for (const k of held) {
    dx += KEYS[k][0];
    dy += KEYS[k][1];
  }
  if (dx || dy) {
    me.path = [];
    meeting = undefined;
    const k = (MY_SPEED * dt) / Math.hypot(dx, dy);
    me.dir = dy > 0 ? 0 : dy < 0 ? 2 : dx > 0 ? 1 : 3;
    if (canStand(me.x + dx * k, me.y)) me.x += dx * k;
    if (canStand(me.x, me.y + dy * k)) me.y += dy * k;
    me.walking = true;
    return true;
  }
  return follow(me, MY_SPEED * dt);
}
/** The agent close enough to talk to. */
const nearby = computed(() => {
  let best: AgentDef | undefined;
  let bestD = REACH;
  for (const a of props.agents) {
    const p = live.value[a.label];
    if (!p || a.helperOf) continue;
    const d = Math.hypot(p.x - myPos.value.x, p.y - myPos.value.y);
    if (d <= bestD) {
      best = a;
      bestD = d;
    }
  }
  return best;
});

/** How far from home an idle agent strolls. */
const STROLL = 300;
const life = createLife();
const forage = createForage();
const fishing = createFishing(() => forage.add("fish"));
const basket = shallowRef(forage.basket());
/** What you can do where you stand, for the buttons by your villager. */
const chores = shallowRef<{ harvest?: string; feed?: string }>({});
function lookAround() {
  const plant = forage.ripe(me);
  const animal = life.nearest(me);
  const harvest = plant ? forage.cropOf(plant) : undefined;
  const feed = animal && forage.offer(animal) ? (animal.kind === "bird" ? "birds" : animal.kind) : undefined;
  if (harvest !== chores.value.harvest || feed !== chores.value.feed) chores.value = { harvest, feed };
  const next = forage.basket();
  if (JSON.stringify(next) !== JSON.stringify(basket.value)) basket.value = next;
}
function harvest() {
  if (forage.harvest(me)) lookAround();
}
function feed() {
  const animal = life.nearest(me);
  if (!animal || !forage.give(me, animal)) return;
  life.feed(animal, me);
  lookAround();
}
const greetings = createGreetings();
/** Wave at whoever is closest: an agent or a neighbour. No model is asked. */
function greet() {
  let them: Walker | undefined;
  let best = REACH;
  for (const w of [...actors.values(), ...life.walkers]) {
    const d = Math.hypot(w.x - me.x, w.y - me.y);
    if (d <= best) {
      them = w;
      best = d;
    }
  }
  greetings.wave(me, them);
}
/** Over the bridge to the next place. */
function crossOver() {
  const e = L.exits.find((x) => me.x >= x.x && me.x < x.x + x.w && me.y >= x.y && me.y < x.y + x.h);
  if (e) towns.travel(e.to, { x: e.arriveX, y: e.arriveY ?? me.y, full: full.value });
  return !!e;
}
function leaveFor(e: Exit) {
  meeting = undefined;
  town.value?.focus({ preventScroll: true });
  if (e.at) return walkTo(e.at);
  // the closer of the two bridges
  const ys = L.bridges.filter((b) => b.dir === "h").map((b) => b.y + b.h / 2);
  walkTo({ x: e.x + e.w / 2, y: ys.reduce((a, b) => (Math.abs(b - me.y) < Math.abs(a - me.y) ? b : a)) });
}
onMounted(async () => {
  if (!arrival) return;
  await nextTick();
  town.value?.focus({ preventScroll: true });
  // a town's map lies further down its page than the capital's
  if (!full.value) town.value?.scrollIntoView({ block: "center" });
});
function step(dt: number): boolean {
  let moved = false;
  for (const agent of props.agents) {
    const a = actors.get(agent.label);
    if (!a) continue;
    const phase = props.notes[agent.label]?.phase;
    const busy = phase === "working" || phase === "waiting" || phase === "paused" || !!agent.helperOf;
    if (busy) life.hobbies.stop(a);
    if (busy && a.roaming) {
      // back to work
      a.roaming = false;
      a.path = findPath(a, a.target);
    } else if (!busy && !reduced) {
      const doing = life.hobbies.active(a);
      if (doing) life.hobbies.step(dt, a);
      // stop for a chat when you come near, but never put down the fishing rod for it
      if (Math.hypot(a.x - me.x, a.y - me.y) <= REACH * 1.3) {
        if (a.roaming && a.path.length) {
          a.path = [];
          a.walking = false;
          a.dir = 0;
          life.hobbies.stop(a);
        }
        a.rest = 3;
      } else if (!a.path.length && !doing) {
        a.rest = (a.rest ?? 2 + Math.random() * 8) - dt;
        if (a.rest <= 0) {
          a.rest = 4 + Math.random() * 10;
          a.roaming = true;
          // now and then they go back to their own door
          if (!life.hobbies.start(a)) a.path = findPath(a, Math.random() < 0.3 ? a.target : roadSpot(a.target, STROLL), true);
        }
      }
    }
    if (follow(a, (a.roaming ? SPEED * 0.4 : SPEED) * dt)) moved = true;
  }
  return moved;
}

// ---------------------------------------------------------------- drawing

/** The control mill turns while an agent's command or a dev server started in ServerApp is running. */
const mill = createMill();
const terminals = useTerminalsStore();
const commandRunning = computed(() => !!team?.commandsRunning || terminals.tabs.some((t) => t.command && !t.exited));

const canvas = ref<HTMLCanvasElement>();
const loadError = ref<string>();
let scene: ReturnType<typeof createScene> | undefined;
let raf = 0;
let last = 0;
let gone = false;
function frame(ts: number) {
  raf = requestAnimationFrame(frame);
  // about 30 pictures a second is plenty for walking, but slow turning needs every one the screen can show
  if (ts - last < (mill.turning() ? 12 : 33)) return;
  const dt = Math.min(0.1, (ts - last) / 1000);
  last = ts;
  if (step(dt)) publish();
  if (stepMe(dt)) myPos.value = { x: me.x, y: me.y };
  else if (!held.size) me.walking = false;
  if (crossOver()) return cancelAnimationFrame(raf);
  arrive();
  if (!reduced) {
    life.step(dt, me);
    fishing.step(dt, me);
    mill.step(dt, commandRunning.value);
  }
  greetings.step(dt, [...actors.values()]);
  forage.step(dt);
  lookAround();
  setPoses();
  draw(reduced ? 0 : ts / 1000);
}
/** Waving, talking, picking and feeding show in how people stand. */
function setPoses() {
  for (const w of life.walkers) w.pose = greetings.waving(w) ? "wave" : life.hobbies.pose(w);
  for (const [label, a] of actors) a.pose = greetings.waving(a) ? "wave" : props.visit && (label === props.visit.who || label === props.visit.to) ? "talk" : life.hobbies.pose(a);
  me.pose = forage.doing() ?? (greetings.waving(me) ? "wave" : undefined);
}
let animalSheet: HTMLImageElement; // set before the scene is
const draw = (t: number) => scene?.(t, [...actors.values(), ...life.walkers, me], lit.value, [...life.extras(t, animalSheet), ...fishing.extras(), ...greetings.extras(t), ...forage.extras()]);
onMounted(async () => {
  try {
    const imgs = await loadSprites();
    const ctx = canvas.value?.getContext("2d");
    if (gone || !ctx) return;
    animalSheet = imgs.animals;
    scene = createScene(imgs, ctx, mill.angle);
    draw(0);
    raf = requestAnimationFrame(frame);
  } catch (e) {
    loadError.value = e instanceof Error ? e.message : String(e);
  }
});
onUnmounted(() => {
  gone = true;
  cancelAnimationFrame(raf);
});

// ---------------------------------------------------------------- overlay (text stays crisp)

const BADGE: Record<Phase, { glyph: string; cls: string } | undefined> = {
  queued: { glyph: "z", cls: "bg-text-secondary text-app-bg" },
  working: undefined,
  waiting: { glyph: "!", cls: "bg-warning text-app-bg" },
  paused: { glyph: "II", cls: "bg-warning text-app-bg" },
  done: { glyph: "✓", cls: "bg-accent-lime text-app-bg" },
  error: { glyph: "×", cls: "bg-danger text-app-bg" },
};
/** A tick or cross is news: it goes away once you have looked, or after a while. */
const BADGE_MS = 30_000;
const now = ref(Date.now());
const checked = ref<Record<string, number>>({}); // agent label -> the note you have seen
watch(
  () => [props.chatting, props.notes] as const,
  () => {
    const a = props.agents.find((x) => x.id === props.chatting);
    const n = a && props.notes[a.label];
    if (a && n && checked.value[a.label] !== n.since) checked.value = { ...checked.value, [a.label]: n.since };
  },
  { immediate: true },
);
let clock = 0;
onMounted(() => (clock = window.setInterval(() => (now.value = Date.now()), 1000)));
onUnmounted(() => window.clearInterval(clock));
function phaseOf(label: string): Phase | "idle" {
  const n = props.notes[label];
  if (!n) return "idle";
  const news = n.phase === "done" || n.phase === "error";
  return news && (checked.value[label] === n.since || now.value - n.since > BADGE_MS) ? "idle" : n.phase;
}
const figures = computed(() =>
  props.agents.flatMap((a) => {
    const p = live.value[a.label];
    if (!p) return [];
    const n = props.notes[a.label];
    return [{ agent: a, x: p.x, y: p.y, phase: phaseOf(a.label), text: n && phaseOf(a.label) !== "idle" && n.phase !== "done" && n.phase !== "queued" ? n.text : undefined }];
  }),
);
const pct = (v: number, of: number) => `${(v / of) * 100}%`;
const u = (n: number) => `calc(var(--u) * ${n})`;
const boxStyle = (o: VillageObject) => {
  const b = boxOf(o);
  return { left: pct(b.x, L.w), top: pct(b.y, L.h), width: pct(b.w, L.w), height: pct(b.h, L.h) };
};
/** A sign sits on the roof of its building; the mill's goes above the sails so it does not hide them turning. */
const signStyle = (s: Site) => {
  const b = s.object ? boxOf(s.object) : undefined;
  // the gate is the south bridge, so its sign stands beside it
  const x = b ? s.spot.x : s.spot.x - 130;
  const roof = b && (L.sails && s.object![0] === L.sails.on ? L.sails.y - L.sails.size / 2 - 36 : b.y + b.h * 0.14);
  const y = roof === undefined ? s.spot.y - 24 : Math.max(6, roof);
  return { left: pct(x, L.w), top: pct(y, L.h), fontSize: `max(9px, ${u(20)})` };
};
const hall = team && PLACES.hall.object;
const hallDoor = hall ? { left: pct(boxOf(hall).x + boxOf(hall).w / 2, L.w), top: pct(boxOf(hall).y + boxOf(hall).h * 0.72, L.h) } : undefined;
const exitStyle = (e: Exit) => ({
  position: "absolute" as const,
  ...(e.sign ? { left: pct(e.sign.x, L.w), top: pct(e.sign.y, L.h), transform: "translate(-50%, -50%)" } : { [e.side]: "0.5%", top: pct(514, L.h) }),
  zIndex: 25,
  fontSize: `max(9px, ${u(18)})`,
});
const exitLabel = (e: Exit) => (e.side === "left" ? `← ${towns.names[e.to]}` : `${towns.names[e.to]} ${e.side === "right" ? "→" : "↓"}`);
/** Where to hang something on a building of this map, for whoever fills the `map` slot. */
function building(sprite: string) {
  const o = L.objects.find((x) => x[0] === sprite)!;
  const b = boxOf(o);
  const at = (y: number) => ({ left: pct(b.x + b.w / 2, L.w), top: pct(b.y + b.h * y, L.h) });
  return { box: boxStyle(o), roof: { ...at(0.1), fontSize: `max(9px, ${u(24)})` }, door: { ...at(0.93), fontSize: `max(9px, ${u(22)})` } };
}
function go(to: PlaceId) {
  const e = L.exits.find((x) => x.to === to);
  if (e) leaveFor(e);
}
defineExpose({ go });
const summary = computed(() => figures.value.map((f) => `${f.agent.label}: ${f.phase}${f.text ? `, ${f.text}` : ""}`).join(". "));
</script>

<template>
  <Teleport to="body" :disabled="!full">
  <div :class="full ? 'fixed inset-0 z-30 overflow-auto bg-app-bg p-3' : 'rounded-card border border-border-subtle bg-panel-bg p-3'">
    <div class="mb-2 flex items-center justify-end gap-2">
      <div v-if="full && team?.approval" class="mr-auto flex min-w-0 items-center gap-2 text-xs" role="alertdialog" aria-label="Approval needed">
        <span class="truncate" :title="team.approval.detail"><b>{{ team.approval.agent }}</b> needs your approval: <code class="font-mono">{{ team.approval.detail }}</code></span>
        <button type="button" class="size-button bg-accent-lime text-app-bg" @click="team.decide(true)">Allow</button>
        <button type="button" class="size-button border border-border-subtle" @click="team.decide(false)">Deny</button>
      </div>
      <slot name="bar" />
      <button v-if="team" type="button" class="size-button flex items-center gap-1.5 border border-accent-lime text-accent-lime" @click="team.meetingOpen = true">
        <Users :size="13" aria-hidden="true" /> Town hall meeting
      </button>
      <button type="button" class="size-button flex items-center gap-1.5 border border-border-subtle text-text-secondary hover:text-text-primary" :aria-pressed="full" @click="toggleFull">
        <component :is="full ? Minimize2 : Maximize2" :size="13" aria-hidden="true" />
        {{ full ? "Exit full screen (Esc)" : "Full screen" }}
      </button>
    </div>
    <p v-if="loadError" class="px-2 py-1 text-xs text-danger">{{ loadError }}</p>
    <div class="town-frame" :class="{ full }" :style="{ '--shape': L.w / L.h }">
      <div ref="town" class="town" tabindex="0" role="application" aria-label="Village map. Walk with WASD or the arrow keys, press E to talk." @keydown="keydown" @keyup="keyup" @focusout="held.clear()" :style="{ aspectRatio: `${L.w} / ${L.h}`, '--u': `calc(100cqw / ${L.w})` }">
        <canvas ref="canvas" :width="L.w" :height="L.h" class="canvas" aria-hidden="true" @click="groundClick" />

        <template v-for="s in signs" :key="s.key">
          <button v-if="s.agent && s.object" type="button" class="spot" :style="boxStyle(s.object)" :aria-label="`Visit and talk to ${s.agent.label}`" :title="`Visit ${s.agent.label}`" @click="goTalk(s.agent)" />
          <span class="plaque" :style="signStyle(s)" aria-hidden="true">
            {{ s.label }}<small v-if="s.sub" :style="{ fontSize: `max(8px, ${u(16)})` }">{{ s.sub }}</small>
          </span>
        </template>

        <!-- the hall's door: step inside to the meeting table -->
        <button v-if="team && hallDoor" type="button" class="tag" :style="{ position: 'absolute', ...hallDoor, transform: 'translate(-50%, -50%)', zIndex: 25, fontSize: `max(9px, ${u(18)})` }" @click="team.meetingOpen = true">Enter hall</button>

        <button v-for="e in L.exits" :key="e.to" type="button" class="tag" :style="exitStyle(e)" @click="leaveFor(e)">{{ exitLabel(e) }}</button>
        <slot name="map" :building="building" />

        <div class="figure me" :style="{ left: pct(myPos.x, L.w), top: pct(myPos.y, L.h), zIndex: 30 }">
          <span class="tag you" :style="{ fontSize: `max(9px, ${u(18)})` }">You</span>
        </div>
        <button v-if="nearby && live[nearby.label]" type="button" class="talk" :style="{ left: pct(live[nearby.label].x, L.w), top: pct(live[nearby.label].y - 88, L.h), fontSize: `max(9px, ${u(15)})` }" @click="goTalk(nearby)">
          Talk to {{ nearby.label }} (E)
        </button>
        <button v-if="nearby && live[nearby.label]" type="button" class="talk" :style="{ left: pct(live[nearby.label].x, L.w), top: pct(live[nearby.label].y - 116, L.h), fontSize: `max(9px, ${u(15)})` }" @click="greet">
          👋 Greet (G)
        </button>

        <button v-if="chores.harvest" type="button" class="talk" :style="{ left: pct(myPos.x, L.w), top: pct(myPos.y + 52, L.h), fontSize: `max(9px, ${u(15)})` }" @click="harvest">Harvest {{ chores.harvest }} (H)</button>
        <button v-if="chores.feed" type="button" class="talk" :style="{ left: pct(myPos.x, L.w), top: pct(myPos.y + (chores.harvest ? 76 : 52), L.h), fontSize: `max(9px, ${u(15)})` }" @click="feed">Feed the {{ chores.feed }} (F)</button>
        <p v-if="basket.length" class="basket" :style="{ fontSize: `max(10px, ${u(20)})` }" :aria-label="`Your basket: ${basket.map((b) => `${b.count} ${b.name}`).join(', ')}`">
          🧺 <span v-for="b in basket" :key="b.name">{{ b.icon }} {{ b.count }}</span>
        </p>

        <div
          v-for="f in figures"
          :key="f.agent.id"
          class="figure"
          :style="{ left: pct(f.x, L.w), top: pct(f.y, L.h), zIndex: f.phase === 'working' || f.phase === 'waiting' ? 20 : 10 }"
          :title="f.text ? `${f.agent.label}: ${f.text}` : f.agent.label"
        >
          <span v-if="f.phase !== 'idle' && BADGE[f.phase]" class="badge" :class="BADGE[f.phase]!.cls" :style="{ fontSize: `max(8px, ${u(17)})` }" aria-hidden="true">{{ BADGE[f.phase]!.glyph }}</span>
          <button type="button" class="tag" :style="{ fontSize: `max(9px, ${u(18)})` }" :aria-label="`Talk to ${f.agent.label}`" @click="goTalk(f.agent)">{{ f.agent.label }}</button>
          <!-- near the bottom edge the bubble goes above the agent's head instead -->
          <span v-if="f.text" class="bubble" :class="{ above: f.y > L.h - 130 }" :style="{ fontSize: `max(10px, ${u(20)})`, width: u(300) }">{{ f.text }}</span>
        </div>
      </div>
    </div>
    <p v-if="!full && !team" class="mt-2 text-xs text-text-secondary"><slot name="help" /></p>
    <p v-else-if="!full" class="mt-2 text-xs text-text-secondary">Agents walk to the Library to read, the Workshop to write, the Control mill to run commands (its sails turn while a command or dev server is running), the Gate to check sites, and the Town Hall when they need your approval. Move your villager with WASD, the arrow keys or a click, then press E to talk or G to wave hello. Press H by a tree, bush or garden patch to harvest, and F near the cats, dog, hens, squirrels or birds to feed them. Waving, harvesting and feeding are free: they ask no model. Clicking an agent or their house walks you there. Teammates walk over to each other to talk. Cross a bridge at the edge of the map to walk to the other town, or south to the capital. Agents and neighbours with nothing to do stroll, fish from the bridges or feed the animals; agents stop when you come near.</p>
    <p class="sr-only" role="status" aria-live="polite">{{ summary }}</p>
  </div>
  </Teleport>
</template>

<style scoped>
.town-frame {
  container-type: inline-size;
}
/* as large as the window allows, keeping the map's shape */
.town-frame.full {
  width: min(100%, calc((100vh - 120px) * var(--shape)));
  margin: 0 auto;
}
.size-button {
  flex-shrink: 0;
  padding: 4px 10px;
  border-radius: 6px;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.town {
  position: relative;
  width: 100%;
  overflow: hidden;
  border-radius: 8px;
  background: #44763a;
}
.canvas {
  position: absolute;
  inset: 0;
  width: 100%;
  height: 100%;
}
.spot {
  position: absolute;
  padding: 0;
  border: 0;
  background: none;
  cursor: pointer;
}
.spot:hover,
.spot:focus-visible {
  outline: 2px solid rgba(255, 226, 122, 0.9);
  border-radius: 6px;
}
.plaque {
  position: absolute;
  display: flex;
  flex-direction: column;
  align-items: center;
  transform: translateX(-50%);
  padding: 1px 5px 2px;
  border: 1px solid #8a6a3e;
  border-radius: 3px;
  background: #3b2a1a;
  color: #f3e6c4;
  font-weight: 700;
  line-height: 1.15;
  white-space: nowrap;
  pointer-events: none;
}
.plaque small {
  font-weight: 500;
  color: #cdb88a;
}
.tag.you {
  background: #b4e04a;
  color: #16210a;
  font-weight: 700;
  cursor: default;
}
.talk {
  position: absolute;
  z-index: 50;
  transform: translate(-50%, -100%);
  padding: 0 6px;
  opacity: 0.65;
  border: 1px solid #16210a;
  border-radius: 999px;
  background: #b4e04a;
  color: #16210a;
  font-weight: 700;
  white-space: nowrap;
  cursor: pointer;
}
.talk:hover,
.talk:focus-visible {
  opacity: 1;
}
.basket {
  position: absolute;
  right: 1%;
  bottom: 1%;
  z-index: 40;
  display: flex;
  gap: 8px;
  margin: 0;
  padding: 2px 8px;
  border-radius: 6px;
  background: rgba(20, 14, 8, 0.75);
  color: #fff;
  font-weight: 600;
}
.town:focus-visible {
  outline: 2px solid #b4e04a;
}
.figure {
  position: absolute;
  transform: translateX(-50%);
  display: flex;
  flex-direction: column;
  align-items: center;
  pointer-events: none;
}
.badge {
  position: absolute;
  top: calc(var(--u) * -92);
  left: calc(50% + var(--u) * 10);
  display: grid;
  place-items: center;
  min-width: calc(var(--u) * 26);
  height: calc(var(--u) * 26);
  padding: 0 2px;
  border-radius: 9999px;
  font-weight: 700;
  line-height: 1;
}
.tag {
  padding: 0 4px;
  border: 0;
  border-radius: 3px;
  background: rgba(20, 14, 8, 0.78);
  color: #f3e6c4;
  line-height: 1.3;
  white-space: nowrap;
  cursor: pointer;
  pointer-events: auto;
}
.bubble {
  margin-top: 2px;
  padding: 2px 5px;
  border: 1px solid #8a6a3e;
  border-radius: 4px;
  background: #f3e6c4;
  color: #2a1c0e;
  text-align: center;
  line-height: 1.25;
  overflow-wrap: anywhere;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}
.bubble.above {
  position: absolute;
  bottom: calc(var(--u) * 96);
}
</style>
