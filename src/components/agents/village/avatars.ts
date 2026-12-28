function hash(id: string): number {
  let h = 2166136261;
  for (let i = 0; i < id.length; i++) h = Math.imul(h ^ id.charCodeAt(i), 16777619) >>> 0;
  return h;
}

/**
 * Everyone comes from one painted sheet, a row per person. Left is right, mirrored.
 * Columns: 0 stand, 1-8 walk down, 9-16 right, 17-24 up, 25-26 talk (either hand), 27-28 wave (hand up, hand lower),
 * 29 stand right, 30 stand up, 31 pick, 32-33 feed.
 */
export const PAINTED = { w: 108, h: 126, file: "people.webp" };
/** Everyone with a rod, facing right, in the same rows: holding still, waiting, pulling up. */
export const FISHING = { w: 216, h: 150, file: "fishing.png" };
/** The end of the rod on the map in each of those pictures, from the feet. Yours is a rod of its own. */
const TIPS: Record<string, number[][]> = {
  you: [[43, -52], [43, -54], [30, -69]],
};
const TIP = [[46, -53], [48, -59], [35, -69]];
export const rodTip = (id: string, frame: number) => (TIPS[id] ?? TIP)[frame];
export const fishingRow = (id: string) => rowOf(id) * FISHING.h;
export type Pose = "talk" | "wave" | "pick" | "feed";
const PEOPLE = ["lead", "researcher", "fact-checker", "writer", "analyst", "frontend", "backend", "devops", "security", "testing", "you", "neighbour-anna", "neighbour-bo", "neighbour-cleo", "neighbour-dan"];
/** The rows after those are for agents you add yourself. */
const SPARE = 3;
function rowOf(id: string): number {
  const known = PEOPLE.indexOf(id);
  return known >= 0 ? known : PEOPLE.length + (hash(id) % SPARE);
}

/** Pictures in one full walk, left foot and right. */
export const STEPS = 8;
/**
 * How far along their walk everyone is, in steps. It follows the ground they covered instead of the clock, so feet
 * stay put on the road at any speed. `stride` is the distance covered by one full walk.
 */
export function createGait() {
  const seen = new WeakMap<object, { x: number; y: number; far: number }>();
  return (who: { x: number; y: number }, stride: number): number => {
    const at = seen.get(who) ?? { x: who.x, y: who.y, far: 0 };
    const moved = Math.hypot(who.x - at.x, who.y - at.y);
    // a big jump is someone put down elsewhere, not a step
    if (moved < 60) at.far += moved;
    at.x = who.x;
    at.y = who.y;
    seen.set(who, at);
    return Math.floor((at.far / stride) * STEPS) % STEPS;
  };
}

/** Where someone's picture starts on the sheet, and whether to mirror it. `step` comes from their gait. */
export function paintedCell(who: { id: string; dir: number; walking: boolean; pose?: Pose }, t: number, step = 0): { x: number; y: number; flip: boolean } {
  const row = rowOf(who.id);
  const side = who.dir % 2 === 1;
  let col = side ? 29 : who.dir === 2 ? 30 : 0;
  if (who.walking) col = (side ? 9 : who.dir === 2 ? 17 : 1) + step;
  // someone talking uses one hand, then the other, and rests in between
  else if (who.pose === "talk") col = [25, 25, 0, 26, 26, 0][Math.floor(t * 1.6 + row) % 6];
  else if (who.pose === "wave") col = 27 + (Math.floor(t * 5) % 2);
  else if (who.pose === "pick") col = 31;
  else if (who.pose === "feed") col = 32 + (Math.floor(t * 2.5) % 2);
  return { x: col * PAINTED.w, y: row * PAINTED.h, flip: who.dir === 3 };
}

let sheet: Promise<HTMLImageElement> | undefined;
const portraits = new Map<string, string>();
/** The front-facing avatar as a data URL, for use outside the village. */
export async function portraitFor(id: string): Promise<string> {
  const cached = portraits.get(id);
  if (cached) return cached;
  sheet ??= new Promise((ok, no) => {
    const img = new Image();
    img.onload = () => ok(img);
    img.onerror = () => no(new Error("Could not load the people"));
    img.src = `${import.meta.env.BASE_URL}village/${PAINTED.file}`;
  });
  const { x, y } = paintedCell({ id, dir: 0, walking: false }, 0);
  const one = document.createElement("canvas");
  one.width = 80; // without the empty sides
  one.height = PAINTED.h;
  one.getContext("2d")!.drawImage(await sheet, x + (PAINTED.w - one.width) / 2, y, one.width, one.height, 0, 0, one.width, one.height);
  const url = one.toDataURL();
  portraits.set(id, url);
  return url;
}
