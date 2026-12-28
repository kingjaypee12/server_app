function hash(id: string): number {
  let h = 2166136261;
  for (let i = 0; i < id.length; i++) h = Math.imul(h ^ id.charCodeAt(i), 16777619) >>> 0;
  return h;
}

/**
 * Everyone comes from one painted sheet, a row per person. Left is right, mirrored.
 * Columns: 0 stand, 1-4 walk down, 5-8 right, 9-12 up, 13 talk, 14 wave, 15 stand right, 16 stand up, 17 pick, 18 feed.
 */
export const PAINTED = { w: 108, h: 126, file: "people.png" };
/** Everyone with a rod, facing right, in the same rows: holding still, waiting, pulling up. */
export const FISHING = { w: 216, h: 150, file: "fishing.png" };
/** The end of the rod on the map in each of those pictures, from the feet. Three people have a rod of their own. */
const TIPS: Record<string, number[][]> = {
  you: [[48, -59], [47, -59], [35, -69]],
  "neighbour-cleo": [[41, -49], [37, -52], [27, -58]],
  "neighbour-dan": [[38, -50], [34, -52], [23, -58]],
};
const TIP = [[46, -53], [48, -59], [35, -69]];
export const rodTip = (id: string, frame: number) => (TIPS[id] ?? TIP)[frame];
export const fishingRow = (id: string) => rowOf(id) * FISHING.h;
export type Pose = "talk" | "wave" | "pick" | "feed";
const POSES: Record<Pose, number> = { talk: 13, wave: 14, pick: 17, feed: 18 };
const PEOPLE = ["lead", "researcher", "fact-checker", "writer", "analyst", "frontend", "backend", "devops", "security", "testing", "you", "neighbour-anna", "neighbour-bo", "neighbour-cleo", "neighbour-dan"];
/** The rows after those are for agents you add yourself. */
const SPARE = 3;
function rowOf(id: string): number {
  const known = PEOPLE.indexOf(id);
  return known >= 0 ? known : PEOPLE.length + (hash(id) % SPARE);
}
/** Where someone's picture starts on the sheet, and whether to mirror it. */
export function paintedCell(who: { id: string; dir: number; walking: boolean; pose?: Pose }, t: number): { x: number; y: number; flip: boolean } {
  const row = rowOf(who.id);
  const side = who.dir % 2 === 1;
  let col = side ? 15 : who.dir === 2 ? 16 : 0;
  if (who.walking) col = (side ? 5 : who.dir === 2 ? 9 : 1) + (Math.floor(t * 8) % 4);
  // someone talking moves their hand now and then
  else if (who.pose === "talk") col = Math.floor(t * 1.6 + row) % 3 ? POSES.talk : 0;
  else if (who.pose) col = POSES[who.pose];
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
