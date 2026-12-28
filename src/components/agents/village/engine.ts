/**
 * Renderer and walking for the Agent Village. Each town is a painting, with pieces cut out of it
 * drawn over it in place so people can walk behind them. The pictures live in public/village.
 */
import { createGait, FISHING, fishingRow, PAINTED, paintedCell, type Pose } from "./avatars";
import type { PlaceId } from "../../../stores/towns";
import assetsCapital from "./assetsCapital.json";
import assetsResearch from "./assetsResearch.json";
import assetsDev from "./assetsDev.json";
import { layoutCapital } from "./layoutCapital";
import { layoutDev } from "./layoutDev";
import { layoutResearch } from "./layoutResearch";

export interface Asset {
  width: number;
  height: number;
  footprint?: { x: number; y: number; w: number; h: number };
  /** Already in the painted backdrop, and never in front of anyone: it only takes up room. */
  painted?: boolean;
  /** A lamp: how far below its top the light sits. */
  glow?: number;
  /** How far above its lowest point it meets the ground, for a building whose front runs aslant. */
  lift?: number;
}
/** [asset, centreX, footY, scale] */
export type VillageObject = [string, number, number, number];
interface Bridge {
  x: number;
  y: number;
  w: number;
  h: number;
  dir: string;
}
/** A strip that leads to another place, usually at the edge of the map. */
export interface Exit {
  to: PlaceId;
  x: number;
  y: number;
  w: number;
  h: number;
  /** Where you come out over there. Without `arriveY` you keep your height on the map. */
  arriveX: number;
  arriveY?: number;
  /** Where to walk to leave; by default the closest bridge on that side. */
  at?: Pt;
  /** Where its sign stands; by default at that side of the map. */
  sign?: Pt;
  side: "left" | "right" | "down";
}
export interface Layout {
  w: number;
  h: number;
  /** A painting of the whole town. */
  backdrop: string;
  /** A sheet of painted animals. */
  animals: string;
  objects: VillageObject[];
  /** The windmill's sails: the building they belong to, their picture, its size on the map and the hub they turn on. */
  sails?: { on: string; file: string; size: number; x: number; y: number };
  /** Where you stand when you did not walk in from another place. */
  start?: Pt;
  roads: number[][];
  /** Grass inside the roads: x, y, w, h and, for a garden block that is not walked over, a corner radius. */
  beds: number[][];
  /** Narrow paths across the garden blocks. */
  lanes?: number[][];
  /** Outlines of the paved ground, on a map whose paths do not run straight. They replace roads, beds and lanes. */
  paved?: number[][][];
  water: number[][][];
  cliffs: number[][];
  /** Outlines nobody can walk through. */
  walls?: number[][][];
  bridges: Bridge[];
  /** Outlines of bridges that run aslant. */
  decks?: number[][][];
  exits: Exit[];
}
export interface Pt {
  x: number;
  y: number;
}
type Ctx = CanvasRenderingContext2D;
type Images = Record<string, HTMLImageElement>;

export const ASSETS = { ...assetsDev, ...assetsResearch, ...assetsCapital } as unknown as Record<string, Asset>;
const MAPS: Record<PlaceId, Layout> = {
  capital: layoutCapital,
  dev: layoutDev,
  research: layoutResearch,
};
/** The map you are on. Only one is on screen at a time; `useMap` changes it. */
export let L = MAPS.dev;
export function useMap(place: PlaceId) {
  if (L === MAPS[place]) return;
  L = MAPS[place];
  COLS = Math.floor(L.w / CELL);
  ROWS = Math.floor(L.h / CELL);
  feet = solidFeet();
  grid = undefined;
}

export function loadSprites(): Promise<Images> {
  const imgs: Images = {};
  const names = [...new Set(L.objects.map((o) => o[0]))];
  return Promise.all(
    names
      .filter((name) => !ASSETS[name].painted)
      .map((name) => [name, `${name}.png`])
      .concat([["backdrop", L.backdrop], ["people", PAINTED.file], ["fishing", FISHING.file], ["animals", L.animals]], L.sails ? [["sails", L.sails.file]] : [])
      .map(
      ([name, file]) =>
        new Promise<void>((ok, no) => {
          const img = new Image();
          img.onload = () => {
            imgs[name] = img;
            ok();
          };
          img.onerror = () => no(new Error(`Could not load sprite ${name}`));
          img.src = `${import.meta.env.BASE_URL}village/${file}`;
        }),
    ),
  ).then(() => imgs);
}

/** The box a sprite covers. x is its centre and y its foot. */
export function boxOf(o: VillageObject) {
  const a = ASSETS[o[0]];
  const w = a.width * o[3];
  const h = a.height * o[3];
  return { x: o[1] - w / 2, y: o[2] - h, w, h };
}
/** The part of an object nobody can walk through. */
function footOf(o: VillageObject) {
  const b = boxOf(o);
  const f = ASSETS[o[0]].footprint;
  return f && { x: b.x + f.x * o[3], y: b.y + f.y * o[3], w: f.w * o[3], h: f.h * o[3] };
}

function inPoly(x: number, y: number, p: number[][]) {
  let inside = false;
  for (let i = 0, j = p.length - 1; i < p.length; j = i++) {
    const [xi, yi] = p[i];
    const [xj, yj] = p[j];
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) inside = !inside;
  }
  return inside;
}
const onDeck = (x: number, y: number) => !!L.decks?.some((p) => inPoly(x, y, p));
const onBridge = (x: number, y: number) =>
  onDeck(x, y) ||
  L.bridges.some((r) =>
    r.dir === "v"
      ? x > r.x + 8 && x < r.x + r.w - 8 && y >= r.y - 12 && y <= r.y + r.h
      : r.dir === "stone"
        ? x > r.x && x < r.x + r.w && y >= r.y - 12 && y <= r.y + r.h
        : x >= r.x - 14 && x <= r.x + r.w && y > r.y + 12 && y < r.y + r.h - 4,
  );
const inWater = (x: number, y: number) => L.water.some((p) => inPoly(x, y, p));

/** Boxes around every bridge. */
export const bridgeBoxes = () => [
  ...L.bridges,
  ...(L.decks ?? []).map((p) => {
    const xs = p.map((c) => c[0]);
    const ys = p.map((c) => c[1]);
    const x = Math.min(...xs);
    const y = Math.min(...ys);
    return { x, y, w: Math.max(...xs) - x, h: Math.max(...ys) - y };
  }),
];

/** If p is on a bridge, somewhere in the water within casting distance, and the way to face it (0 down, 1 right, 2 up, 3 left). */
export function fishingSpot(p: Pt): (Pt & { dir: number }) | undefined {
  if (!onBridge(p.x, p.y)) return undefined;
  // a float under a tree or behind a roof could not be seen
  const hidden = (x: number, y: number) => L.objects.some((o) => { const b = boxOf(o); return x > b.x - 6 && x < b.x + b.w + 6 && y > b.y - 6 && y < b.y + b.h + 6; });
  const clear = (x: number, y: number) => x >= 8 && x < L.w - 8 && y >= 8 && y < L.h - 8 && inWater(x, y) && !hidden(x, y) && ![-6, 6].some((d) => onDeck(x + d, y) || onDeck(x, y + d)) && !L.bridges.some((r) => x > r.x - 6 && x < r.x + r.w + 6 && y > r.y - 6 && y < r.y + r.h + 6);
  for (let far = 60; far <= 120; far += 10)
    for (const [dir, x, y] of [[1, p.x + far, p.y - 4], [3, p.x - far, p.y - 4], [0, p.x + 46, p.y + far], [0, p.x - 46, p.y + far], [2, p.x + 46, p.y - far], [2, p.x - 46, p.y - far], [0, p.x + 14, p.y + far], [2, p.x + 14, p.y - far]])
      if (clear(x, y)) return { x, y, dir };
  return undefined;
}

const solidPoint = (x: number, y: number) =>
  x < 0 ||
  x >= L.w ||
  y < 8 ||
  y >= L.h ||
  (!onBridge(x, y) && (inWater(x, y) || L.walls?.some((p) => inPoly(x, y, p)) || L.cliffs.some(([cx, cy, w, h]) => x >= cx && x < cx + w && y >= cy && y < cy + h)));
const solidFeet = () => L.objects.map(footOf).filter((f): f is NonNullable<typeof f> => !!f);
let feet = solidFeet();
function blocked(x: number, y: number) {
  const l = x - 10;
  const r = x + 10;
  const t = y - 8;
  if (solidPoint(l, t) || solidPoint(r, t) || solidPoint(l, y) || solidPoint(r, y) || solidPoint(x, y)) return true;
  return feet.some((f) => r > f.x && l < f.x + f.w && y > f.y && t < f.y + f.h);
}

// ---------------------------------------------------------------- path finding

const CELL = 16;
const within = (x: number, y: number) => ([rx, ry, w, h]: number[]) => x >= rx && x < rx + w && y >= ry && y < ry + h;
/** Paved ground, as opposed to grass. */
export const onRoad = (x: number, y: number) => {
  if (L.paved) return L.paved.some((p) => inPoly(x, y, p));
  const here = within(x, y);
  return !!L.lanes?.some(here) || (L.roads.some(here) && !L.beds.some((b) => b[4] && here(b)));
};
let COLS = Math.floor(L.w / CELL);
let ROWS = Math.floor(L.h / CELL);
let grid: Float32Array | undefined; // cost of stepping on a cell, 0 when blocked
const centre = (i: number): Pt => ({ x: (i % COLS) * CELL + CELL / 2, y: Math.floor(i / COLS) * CELL + CELL / 2 });
function costs() {
  if (grid) return grid;
  grid = new Float32Array(COLS * ROWS);
  for (let i = 0; i < grid.length; i++) {
    const { x, y } = centre(i);
    if (blocked(x, y)) continue;
    // roads are cheap, so agents keep to them and only cross grass to reach a door
    grid[i] = onRoad(x, y) ? 1 : 3;
  }
  return grid;
}
const cellAt = (p: Pt) => Math.min(ROWS - 1, Math.max(0, Math.floor(p.y / CELL))) * COLS + Math.min(COLS - 1, Math.max(0, Math.floor(p.x / CELL)));

export const canStand = (x: number, y: number) => !blocked(x, y);

/** The closest point to p that an agent can stand on. */
export function nearestFree(p: Pt): Pt {
  const g = costs();
  if (g[cellAt(p)] && !blocked(p.x, p.y)) return p;
  let best = -1;
  let bestD = Infinity;
  for (let i = 0; i < g.length; i++) {
    if (!g[i]) continue;
    const c = centre(i);
    const d = (c.x - p.x) ** 2 + (c.y - p.y) ** 2;
    if (d < bestD) {
      best = i;
      bestD = d;
    }
  }
  return centre(best);
}

/** Walk a path for `budget` units. Returns whether the walker moved. */
export function follow(a: Walker & { path: Pt[] }, budget: number): boolean {
  let moved = false;
  while (a.path.length && budget > 0) {
    const p = a.path[0];
    const dx = p.x - a.x;
    const dy = p.y - a.y;
    const d = Math.hypot(dx, dy);
    if (d > 0.5) a.dir = Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? 1 : 3) : dy > 0 ? 0 : 2;
    if (d <= budget) {
      a.x = p.x;
      a.y = p.y;
      budget -= d;
      a.path.shift();
    } else {
      a.x += (dx / d) * budget;
      a.y += (dy / d) * budget;
      budget = 0;
    }
    moved = true;
  }
  a.walking = a.path.length > 0;
  if (!a.walking && moved) a.dir = 0;
  return moved;
}

/** A* over the walkable grid. Returns the points to walk through, ending at `to`.
 *  `strict` returns no path at all when `to` cannot be reached. */
export function findPath(from: Pt, to: Pt, strict = false): Pt[] {
  const g = costs();
  const start = cellAt(nearestFree(from));
  const goal = cellAt(to);
  if (start === goal) return [to];
  const dist = new Float32Array(g.length).fill(Infinity);
  const prev = new Int32Array(g.length).fill(-1);
  const h = (i: number) => Math.hypot((i % COLS) - (goal % COLS), Math.floor(i / COLS) - Math.floor(goal / COLS));
  const open: [number, number][] = [[h(start), start]];
  const push = (f: number, i: number) => {
    let k = open.push([f, i]) - 1;
    while (k > 0) {
      const up = (k - 1) >> 1;
      if (open[up][0] <= open[k][0]) break;
      [open[up], open[k]] = [open[k], open[up]];
      k = up;
    }
  };
  const pop = () => {
    const top = open[0];
    const last = open.pop()!;
    if (open.length) {
      open[0] = last;
      let k = 0;
      for (;;) {
        let m = k;
        for (const c of [2 * k + 1, 2 * k + 2]) if (c < open.length && open[c][0] < open[m][0]) m = c;
        if (m === k) break;
        [open[m], open[k]] = [open[k], open[m]];
        k = m;
      }
    }
    return top[1];
  };
  dist[start] = 0;
  while (open.length) {
    const cur = pop();
    if (cur === goal) break;
    const cx = cur % COLS;
    const cy = Math.floor(cur / COLS);
    for (let dy = -1; dy <= 1; dy++)
      for (let dx = -1; dx <= 1; dx++) {
        const x = cx + dx;
        const y = cy + dy;
        if ((!dx && !dy) || x < 0 || y < 0 || x >= COLS || y >= ROWS) continue;
        const next = y * COLS + x;
        // no squeezing diagonally past a corner
        if (!g[next] || (dx && dy && (!g[cy * COLS + x] || !g[y * COLS + cx]))) continue;
        const d = dist[cur] + g[next] * (dx && dy ? Math.SQRT2 : 1);
        if (d < dist[next]) {
          dist[next] = d;
          prev[next] = cur;
          push(d + h(next), next);
        }
      }
  }
  if (prev[goal] < 0) return strict ? [] : [to]; // unreachable: go straight there rather than getting stuck
  const cells: number[] = [];
  for (let i = goal; i !== start && i >= 0; i = prev[i]) cells.push(i);
  cells.reverse();
  // keep only the turns
  const path = cells.filter((c, i) => i === cells.length - 1 || c - (i ? cells[i - 1] : start) !== cells[i + 1] - c).map(centre);
  path[path.length - 1] = to;
  return path;
}

// ---------------------------------------------------------------- drawing

export interface Walker extends Pt {
  dir: number; // 0 down, 1 right, 2 up, 3 left
  walking: boolean;
  id: string; // picks the avatar
  small?: boolean; // helpers are drawn smaller
  /** What they are doing while they stand still. */
  pose?: Pose;
  /** Set while fishing: which picture, and whether the rod points left. */
  fishing?: { frame: number; left: boolean };
}

/** Something else to draw, sorted into the scene by its foot. */
export interface Extra {
  y: number;
  draw: (ctx: Ctx) => void;
}

/** `turn` says how far the windmill's sails have turned, in radians. */
export function createScene(imgs: Images, ctx: Ctx, turn: () => number = () => 0) {
  let seed = 7;
  const rand = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  function sprite(name: string, x: number, y: number, s: number) {
    const a = ASSETS[name];
    const w = Math.round(a.width * s);
    const h = Math.round(a.height * s);
    ctx.drawImage(imgs[name], Math.round(x - w / 2), Math.round(y - h), w, h);
  }
  function glow(x: number, y: number, r: number, alpha: number) {
    const gr = ctx.createRadialGradient(x, y, 2, x, y, r);
    gr.addColorStop(0, `rgba(255,220,110,${alpha})`);
    gr.addColorStop(1, "rgba(255,220,110,0)");
    ctx.fillStyle = gr;
    ctx.fillRect(x - r, y - r, r * 2, r * 2);
  }
  function sails() {
    if (!L.sails) return;
    const { x, y, size } = L.sails;
    ctx.save();
    // the turning edges are only smooth if nothing is rounded to whole pixels
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.translate(x, y);
    ctx.rotate(turn());
    ctx.drawImage(imgs.sails, -size / 2, -size / 2, size, size);
    ctx.restore();
  }
  function object(o: VillageObject, t: number, lit: boolean) {
    const [name, x, y, s] = o;
    if (ASSETS[name].painted) return;
    const box = boxOf(o);
    if (lit) glow(x, y - box.h * 0.4, box.w * 0.85, 0.75);
    sprite(name, x, y, s);
    if (lit) {
      // a second, fainter pass over the walls so the windows look lit
      ctx.globalCompositeOperation = "lighter";
      glow(x, y - box.h * 0.28, box.w * 0.4, 0.28);
      ctx.globalCompositeOperation = "source-over";
    }
    if (name === L.sails?.on) sails();
    if (ASSETS[name].glow) glow(x, y - box.h + ASSETS[name].glow!, 26 + Math.sin(t * 7 + x) * 3, 0.45);
  }
  const gait = createGait();
  function walker(w: Walker, t: number) {
    ctx.fillStyle = "rgba(0,0,0,.25)";
    ctx.beginPath();
    ctx.ellipse(w.x, w.y - 1, 16, 6, 0, 0, 7);
    ctx.fill();
    const h = w.small ? 50 : 66;
    const cell = paintedCell(w, t, gait(w, h * 0.8));
    const pw = (h * PAINTED.w) / PAINTED.h;
    // standing still they breathe, each at their own moment
    const breath = w.walking ? 1 : 1 + 0.012 * Math.sin(t * 2.3 + cell.y);
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "high";
    ctx.save();
    ctx.translate(w.x, w.y);
    ctx.scale((w.fishing ? w.fishing.left : cell.flip) ? -1 : 1, w.fishing ? 1 : breath);
    if (w.fishing) {
      const k = h / PAINTED.h;
      ctx.drawImage(imgs.fishing, w.fishing.frame * FISHING.w, fishingRow(w.id), FISHING.w, FISHING.h, (-FISHING.w * k) / 2, -FISHING.h * k, FISHING.w * k, FISHING.h * k);
    } else ctx.drawImage(imgs.people, cell.x, cell.y, PAINTED.w, PAINTED.h, -pw / 2, -h, pw, h);
    ctx.restore();
    ctx.imageSmoothingEnabled = false;
  }

  // glints on the painted water, away from the bridges and anything standing in front of it
  const glints: Pt[] = [];
  for (let i = 0; i < 4000 && glints.length < 70; i++) {
    const p = { x: rand() * L.w, y: rand() * L.h };
    if (inWater(p.x, p.y) && inWater(p.x + 12, p.y) && !onBridge(p.x, p.y) && !onBridge(p.x + 12, p.y)) glints.push(p);
  }
  function painting(t: number) {
    ctx.drawImage(imgs.backdrop, 0, 0, L.w, L.h);
    glints.forEach((p, i) => {
      const k = Math.sin(t * 1.3 + i * 2.4);
      if (k <= 0) return;
      ctx.fillStyle = `rgba(235,252,255,${k * 0.55})`;
      ctx.fillRect(p.x + Math.sin(t * 0.6 + i) * 4, p.y, 5 + (i % 3) * 3, 1.5);
    });
  }

  /** Draw one frame. `lit` holds the objects whose building has someone working in it. */
  return function draw(t: number, walkers: Walker[], lit: Set<VillageObject>, extras: Extra[] = []) {
    ctx.imageSmoothingEnabled = false;
    painting(t);
    const list = L.objects.map((o) => ({ y: o[2] - (ASSETS[o[0]].lift ?? 0), f: () => object(o, t, lit.has(o)) }));
    for (const w of walkers) list.push({ y: w.y, f: () => walker(w, t) });
    for (const e of extras) list.push({ y: e.y, f: () => e.draw(ctx) });
    list.sort((p, q) => p.y - q.y).forEach((i) => i.f());
  };
}
