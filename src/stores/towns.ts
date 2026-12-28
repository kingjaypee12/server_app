import { defineStore } from "pinia";
import { ref, watch } from "vue";

/** The ids are fixed, because saved chats and settings hang on them. Only the names can change. */
export type TownId = "dev" | "research";
/** The capital is a place to visit too, but no team works there. */
export type PlaceId = TownId | "capital";
export const TOWNS: { id: TownId; name: string }[] = [
  { id: "dev", name: "DevTown" },
  { id: "research", name: "Research Town" },
];
export const PLACES: { id: PlaceId; name: string }[] = [{ id: "capital", name: "Capital" }, ...TOWNS];
export const MAX_TOWN_NAME = 30;
const KEY = "serverapp.towns";

function load(): { active: PlaceId; names: Record<PlaceId, string> } {
  const names = Object.fromEntries(PLACES.map((t) => [t.id, t.name])) as Record<PlaceId, string>;
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
    for (const t of PLACES) {
      const name = saved.names?.[t.id];
      if (typeof name === "string" && name.trim()) names[t.id] = name.trim().slice(0, MAX_TOWN_NAME);
    }
    return { active: PLACES.some((t) => t.id === saved.active) ? saved.active : "dev", names };
  } catch {
    return { active: "dev", names };
  }
}

/** Which places there are, what they are called and which one you are looking at. */
export const useTownsStore = defineStore("towns", () => {
  const initial = load();
  const active = ref<PlaceId>(initial.active);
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
  function rename(id: PlaceId, to: string): string | undefined {
    const name = to.trim();
    if (!name) return "Give the town a name.";
    if (name.length > MAX_TOWN_NAME) return `A town name may use up to ${MAX_TOWN_NAME} characters.`;
    if (PLACES.some((t) => t.id !== id && names.value[t.id].toLowerCase() === name.toLowerCase())) return "Another place already has that name.";
    names.value = { ...names.value, [id]: name };
    return undefined;
  }

  /** Set while you walk from one place to the next: where you come in, and whether you were in full screen. */
  let arrival: { x: number; y: number; full: boolean } | undefined;
  function travel(to: PlaceId, at: { x: number; y: number; full: boolean }) {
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
