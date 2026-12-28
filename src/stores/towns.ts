import { defineStore } from "pinia";
import { ref, watch } from "vue";

/** The ids are fixed, because saved chats and settings hang on them. Only the names can change. */
export type TownId = "dev" | "research";
export const TOWNS: { id: TownId; name: string }[] = [
  { id: "dev", name: "DevTown" },
  { id: "research", name: "Research Town" },
];
export const MAX_TOWN_NAME = 30;
const KEY = "serverapp.towns";

function load(): { active: TownId; names: Record<TownId, string> } {
  const names = Object.fromEntries(TOWNS.map((t) => [t.id, t.name])) as Record<TownId, string>;
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    for (const t of TOWNS) {
      const name = saved.names?.[t.id];
      if (typeof name === "string" && name.trim()) names[t.id] = name.trim().slice(0, MAX_TOWN_NAME);
    }
    return { active: TOWNS.some((t) => t.id === saved.active) ? saved.active : "dev", names };
  } catch {
    return { active: "dev", names };
  }
}

/** Which towns there are, what they are called and which one you are looking at. */
export const useTownsStore = defineStore("towns", () => {
  const initial = load();
  const active = ref<TownId>(initial.active);
  const names = ref(initial.names);

  watch(
    [active, names],
    () => {
      try {
        localStorage.setItem(KEY, JSON.stringify({ active: active.value, names: names.value }));
      } catch {
        /* a convenience only */
      }
    },
    { deep: true },
  );

  /** Returns an error message if the name cannot be used. */
  function rename(id: TownId, to: string): string | undefined {
    const name = to.trim();
    if (!name) return "Give the town a name.";
    if (name.length > MAX_TOWN_NAME) return `A town name may use up to ${MAX_TOWN_NAME} characters.`;
    if (TOWNS.some((t) => t.id !== id && names.value[t.id].toLowerCase() === name.toLowerCase())) return "Another town already has that name.";
    names.value = { ...names.value, [id]: name };
    return undefined;
  }

  /** Set while you walk from one town to the next: where you come in, and whether you were in full screen. */
  let arrival: { x: number; y: number; full: boolean } | undefined;
  function travel(to: TownId, at: { x: number; y: number; full: boolean }) {
    arrival = at;
    active.value = to;
  }
  function takeArrival() {
    const at = arrival;
    arrival = undefined;
    return at;
  }

  return { active, names, rename, travel, takeArrival };
});
