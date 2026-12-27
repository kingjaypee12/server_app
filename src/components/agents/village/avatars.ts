/**
 * Each agent's avatar is made from the one villager sprite: hair, clothes and skin are
 * recoloured and a piece of gear for the job is drawn on. No extra image files needed.
 */
type Gear = "crown" | "beret" | "headphones" | "hardhat" | "glasses" | "cap" | "none";
type RGB = [number, number, number];
interface Look {
  hair: RGB;
  vest: RGB;
  sleeve: RGB;
  pants: RGB;
  skin: number; // brightness of the original skin
  gear: Gear;
  gearColor: string;
}

/** The sheet is 4 directions (down, right, up, left) by 2 rows (idle, walk). */
export const CELL_W = 36;
export const CELL_H = 57;

const LOOKS: Record<string, Look> = {
  lead: { hair: [190, 190, 196], vest: [150, 40, 52], sleeve: [240, 222, 190], pants: [60, 48, 74], skin: 1, gear: "crown", gearColor: "#f6c945" },
  frontend: { hair: [220, 110, 170], vest: [126, 82, 190], sleeve: [250, 232, 240], pants: [64, 74, 112], skin: 1.04, gear: "beret", gearColor: "#d8437a" },
  backend: { hair: [52, 46, 58], vest: [38, 122, 98], sleeve: [70, 90, 96], pants: [46, 52, 66], skin: 0.78, gear: "headphones", gearColor: "#3fd0c9" },
  devops: { hair: [96, 62, 38], vest: [232, 120, 34], sleeve: [70, 108, 168], pants: [52, 68, 104], skin: 0.9, gear: "hardhat", gearColor: "#f7d038" },
  testing: { hair: [214, 172, 84], vest: [224, 230, 236], sleeve: [238, 242, 246], pants: [80, 86, 98], skin: 1.02, gear: "glasses", gearColor: "#20242c" },
  security: { hair: [34, 30, 34], vest: [40, 56, 104], sleeve: [58, 76, 128], pants: [30, 36, 58], skin: 0.68, gear: "cap", gearColor: "#27396e" },
};
const HAIR: RGB[] = [[200, 80, 40], [40, 36, 44], [228, 196, 120], [110, 160, 220], [130, 80, 48], [160, 90, 180]];
const VEST: RGB[] = [[60, 140, 70], [50, 120, 180], [180, 60, 60], [190, 150, 40], [100, 100, 116], [40, 150, 150]];
const GEAR: [Gear, string][] = [["cap", "#8a3b3b"], ["beret", "#3f7f4a"], ["glasses", "#6a3b1c"], ["headphones", "#e0624f"], ["hardhat", "#e9eef2"], ["none", "#000"]];

/** Built-in positions have a fixed look; a custom agent always gets the same one for its id. */
function lookFor(id: string): Look {
  if (LOOKS[id]) return LOOKS[id];
  let h = 2166136261;
  for (let i = 0; i < id.length; i++) h = Math.imul(h ^ id.charCodeAt(i), 16777619) >>> 0;
  const [gear, gearColor] = GEAR[(h >>> 8) % GEAR.length];
  return { hair: HAIR[h % HAIR.length], vest: VEST[(h >>> 4) % VEST.length], sleeve: [236, 224, 200], pants: [66, 68, 80], skin: [1, 0.85, 0.7][(h >>> 12) % 3], gear, gearColor };
}

function recolour(data: Uint8ClampedArray, width: number, look: Look) {
  for (let i = 0; i < data.length; i += 4) {
    if (data[i + 3] === 0) continue;
    const r = data[i];
    const g = data[i + 1];
    const b = data[i + 2];
    const lum = 0.3 * r + 0.59 * g + 0.11 * b;
    if (lum < 28) continue; // outline and eyes
    const y = Math.floor(i / 4 / width) % CELL_H;
    // above the neck, hair highlights are as warm as skin but darker
    const skin = r > (y < 31 ? 188 : 150) && r - b > 45 && g / r > 0.55 && g / r < 0.84;
    const cream = r > 130 && g / r >= 0.84 && b / r > 0.6;
    let to: RGB | undefined;
    let ref = 80;
    if (skin) {
      data[i] = Math.min(255, r * look.skin);
      data[i + 1] = Math.min(255, g * look.skin);
      data[i + 2] = Math.min(255, b * look.skin);
      continue;
    } else if (y < 31) {
      if (r > g && g >= b && !cream) to = look.hair;
    } else if (y < 50) {
      if (cream) {
        if (y < 45) {
          to = look.sleeve;
          ref = 200;
        }
      } else if (y >= 41 && g >= r * 0.82) {
        to = look.pants;
        ref = 58;
      } else if (y < 45 && r > g) to = look.vest;
    }
    if (!to) continue;
    const k = lum / ref;
    data[i] = Math.min(255, to[0] * k);
    data[i + 1] = Math.min(255, to[1] * k);
    data[i + 2] = Math.min(255, to[2] * k);
  }
}

type Part = [x: number, y: number, w: number, h: number, colour?: string];
/** Pixel rectangles for one direction. dir: 0 down, 1 right, 2 up, 3 left. */
function gearParts(gear: Gear, dir: number): Part[] {
  const facing = dir === 1 ? 1 : dir === 3 ? -1 : 0;
  switch (gear) {
    case "crown":
      return [[11, 6, 14, 4], [11, 2, 3, 4], [16.5, 1, 3, 5], [22, 2, 3, 4], [17, 7, 2, 2, "#d8334a"]];
    case "beret":
      return [[12 - facing * 3, 4, 12, 2], [8 - facing * 3, 6, 20, 4], [10, 10, 17, 2, "#5a1c36"], [17 - facing * 3, 2, 2, 2]];
    case "hardhat":
      return [[12, 3, 12, 3], [8, 6, 20, 4], [6, 10, 24, 6], [4 + Math.min(0, facing) * 3, 15, 28 + Math.abs(facing) * 3, 2], [16, 4, 4, 11, "#fff0a0"]];
    case "cap": {
      const parts: Part[] = [[11, 3, 14, 3], [8, 6, 20, 8], [8, 13, 20, 2, "#141d3c"]];
      if (dir === 0) parts.push([10, 15, 16, 2, "#141d3c"], [16, 8, 4, 4, "#f6c945"]);
      if (facing) parts.push([facing > 0 ? 24 : 1, 13, 11, 3, "#141d3c"]);
      return parts;
    }
    case "headphones":
      return facing
        ? [[14 + facing, 5, 3, 15, "#2a2e36"], [facing > 0 ? 11 : 19, 20, 6, 9], [facing > 0 ? 13 : 21, 23, 2, 3, "#1c2026"]]
        : [[10, 4, 16, 2, "#2a2e36"], [7, 6, 3, 14, "#2a2e36"], [26, 6, 3, 14, "#2a2e36"], [5, 20, 4, 9], [27, 20, 4, 9]];
    default:
      return [];
  }
}

function drawGear(ctx: CanvasRenderingContext2D, look: Look) {
  for (let row = 0; row < 2; row++)
    for (let dir = 0; dir < 4; dir++) {
      const ox = dir * CELL_W;
      const oy = row * CELL_H - row * 2; // the head sits a little higher while walking
      if (look.gear === "glasses") {
        if (dir === 2) continue;
        ctx.strokeStyle = look.gearColor;
        ctx.lineWidth = 1;
        for (const x of dir === 0 ? [11, 20] : [dir === 1 ? 20 : 10]) ctx.strokeRect(ox + x + 0.5, oy + 22.5, 5, 6);
        if (dir === 0) {
          ctx.fillStyle = look.gearColor;
          ctx.fillRect(ox + 17, oy + 24, 3, 1);
        }
        continue;
      }
      const parts = gearParts(look.gear, dir);
      ctx.fillStyle = "#140d08";
      for (const [x, y, w, h] of parts) ctx.fillRect(ox + Math.round(x) - 1, Math.max(row * CELL_H, oy + y - 1), w + 2, h + 2);
      for (const [x, y, w, h, colour] of parts) {
        ctx.fillStyle = colour ?? look.gearColor;
        ctx.fillRect(ox + Math.round(x), Math.max(row * CELL_H, oy + y), w, h);
      }
    }
}

/** A sprite sheet for one agent, laid out like the original. */
export function makeAvatar(base: HTMLImageElement, id: string): HTMLCanvasElement {
  const look = lookFor(id);
  const sheet = document.createElement("canvas");
  sheet.width = base.width;
  sheet.height = base.height;
  const ctx = sheet.getContext("2d", { willReadFrequently: true })!;
  ctx.drawImage(base, 0, 0);
  if (id === "you") return sheet; // your own villager keeps the original look
  const img = ctx.getImageData(0, 0, sheet.width, sheet.height);
  recolour(img.data, sheet.width, look);
  ctx.putImageData(img, 0, 0);
  drawGear(ctx, look);
  return sheet;
}

let villager: Promise<HTMLImageElement> | undefined;
const portraits = new Map<string, string>();
/** The front-facing avatar as a data URL, for use outside the village. */
export async function portraitFor(id: string): Promise<string> {
  const cached = portraits.get(id);
  if (cached) return cached;
  villager ??= new Promise((ok, no) => {
    const img = new Image();
    img.onload = () => ok(img);
    img.onerror = () => no(new Error("Could not load the villager sprite"));
    img.src = `${import.meta.env.BASE_URL}village/citizen.png`;
  });
  const sheet = makeAvatar(await villager, id);
  const one = document.createElement("canvas");
  one.width = CELL_W;
  one.height = CELL_H;
  one.getContext("2d")!.drawImage(sheet, 0, 0, CELL_W, CELL_H, 0, 0, CELL_W, CELL_H);
  const url = one.toDataURL();
  portraits.set(id, url);
  return url;
}
