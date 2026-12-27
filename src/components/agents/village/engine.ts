/**
 * Renderer and walking for the Agent Village. The drawing code is ported from the
 * village editor's village.html; layout.json and assets.json come from the same place,
 * and the sprites live in public/village.
 */
import assetsJson from "./assets.json";
import { makeAvatar } from "./avatars";
import layoutJson from "./layout.json";

export interface Asset {
  width: number;
  height: number;
  footprint?: { x: number; y: number; w: number; h: number };
  frames?: { cellW: number; cellH: number };
}
/** [asset, centreX, footY, scale] or ['fence', x1, y1, 1, x2, y2]. */
export type VillageObject = [string, number, number, number, number?, number?];
interface Bridge {
  x: number;
  y: number;
  w: number;
  h: number;
  dir: string;
}
interface Layout {
  w: number;
  h: number;
  objects: VillageObject[];
  sails: { x: number; y: number; scale: number };
  roads: number[][];
  beds: number[][];
  water: number[][][];
  shores: number[][];
  cliffs: number[][];
  waterfall: number[];
  bridges: Bridge[];
}
export interface Pt {
  x: number;
  y: number;
}
type Ctx = CanvasRenderingContext2D;
type Images = Record<string, HTMLImageElement>;

export const ASSETS = assetsJson as unknown as Record<string, Asset>;
export const L = layoutJson as unknown as Layout;

export function loadSprites(): Promise<Images> {
  const imgs: Images = {};
  return Promise.all(
    Object.keys(ASSETS).map(
      (name) =>
        new Promise<void>((ok, no) => {
          const img = new Image();
          img.onload = () => {
            imgs[name] = img;
            ok();
          };
          img.onerror = () => no(new Error(`Could not load sprite ${name}`));
          img.src = `${import.meta.env.BASE_URL}village/${name}.png`;
        }),
    ),
  ).then(() => imgs);
}

/** The box a sprite covers. x is its centre and y its foot. */
export function boxOf(o: VillageObject) {
  if (o[0] === "fence") return { x: Math.min(o[1], o[4]!) - 6, y: Math.min(o[2], o[5]!) - 31, w: Math.abs(o[4]! - o[1]) + 12, h: Math.abs(o[5]! - o[2]) + 32 };
  const a = ASSETS[o[0]];
  const w = a.width * o[3];
  const h = a.height * o[3];
  return { x: o[1] - w / 2, y: o[2] - h, w, h };
}
/** The part of an object nobody can walk through. */
function footOf(o: VillageObject) {
  const b = boxOf(o);
  if (o[0] === "fence") return o[2] === o[5] ? { x: b.x, y: o[2] - 12, w: b.w, h: 12 } : { x: o[1] - 5, y: b.y + 20, w: 10, h: b.h - 20 };
  if (o[0] === "street_lamp" || o[0] === "banner_blue") return { x: o[1] - 8, y: o[2] - 10, w: 16, h: 10 };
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
const onBridge = (x: number, y: number) =>
  L.bridges.some((r) =>
    r.dir === "v"
      ? x > r.x + 8 && x < r.x + r.w - 8 && y >= r.y - 12 && y <= r.y + r.h
      : r.dir === "stone"
        ? x > r.x && x < r.x + r.w && y >= r.y - 12 && y <= r.y + r.h
        : x >= r.x - 14 && x <= r.x + r.w && y > r.y + 12 && y < r.y + r.h - 4,
  );
const inWater = (x: number, y: number) => L.water.some((p) => inPoly(x, y, p));

/** If p is on a bridge, somewhere in the water within casting distance, and the way to face it (0 down, 1 right, 2 up, 3 left). */
export function fishingSpot(p: Pt): (Pt & { dir: number }) | undefined {
  if (!onBridge(p.x, p.y)) return undefined;
  // a float under a tree or behind a roof could not be seen
  const hidden = (x: number, y: number) => L.objects.some((o) => { const b = boxOf(o); return x > b.x - 6 && x < b.x + b.w + 6 && y > b.y - 6 && y < b.y + b.h + 6; });
  const clear = (x: number, y: number) => x >= 8 && x < L.w - 8 && y >= 8 && y < L.h - 8 && inWater(x, y) && !hidden(x, y) && !L.bridges.some((r) => x > r.x - 6 && x < r.x + r.w + 6 && y > r.y - 6 && y < r.y + r.h + 6);
  for (let far = 60; far <= 120; far += 10)
    for (const [dir, x, y] of [[1, p.x + far, p.y - 4], [3, p.x - far, p.y - 4], [0, p.x + 14, p.y + far], [2, p.x + 14, p.y - far]])
      if (clear(x, y)) return { x, y, dir };
  return undefined;
}

const solidPoint = (x: number, y: number) =>
  x < 0 ||
  x >= L.w ||
  y < 8 ||
  y >= L.h ||
  (!onBridge(x, y) && (L.water.some((p) => inPoly(x, y, p)) || L.cliffs.some(([cx, cy, w, h]) => x >= cx && x < cx + w && y >= cy && y < cy + h)));
const feet = L.objects.map(footOf).filter((f): f is NonNullable<typeof f> => !!f);
function blocked(x: number, y: number) {
  const l = x - 10;
  const r = x + 10;
  const t = y - 8;
  if (solidPoint(l, t) || solidPoint(r, t) || solidPoint(l, y) || solidPoint(r, y) || solidPoint(x, y)) return true;
  return feet.some((f) => r > f.x && l < f.x + f.w && y > f.y && t < f.y + f.h);
}

// ---------------------------------------------------------------- path finding

const CELL = 16;
const COLS = Math.floor(L.w / CELL);
const ROWS = Math.floor(L.h / CELL);
let grid: Float32Array | undefined; // cost of stepping on a cell, 0 when blocked
const centre = (i: number): Pt => ({ x: (i % COLS) * CELL + CELL / 2, y: Math.floor(i / COLS) * CELL + CELL / 2 });
function costs() {
  if (grid) return grid;
  grid = new Float32Array(COLS * ROWS);
  for (let i = 0; i < grid.length; i++) {
    const { x, y } = centre(i);
    if (blocked(x, y)) continue;
    // roads are cheap, so agents keep to them and only cross grass to reach a door
    grid[i] = L.roads.some(([rx, ry, w, h]) => x >= rx && x < rx + w && y >= ry && y < ry + h) ? 1 : 3;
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
}

/** Something else to draw, sorted into the scene by its foot. */
export interface Extra {
  y: number;
  draw: (ctx: Ctx) => void;
}

export function createScene(imgs: Images, ctx: Ctx) {
  let seed = 7;
  const rand = () => (seed = (seed * 16807) % 2147483647) / 2147483647;
  const layer = () => {
    const c = document.createElement("canvas");
    c.width = L.w;
    c.height = L.h;
    const c2 = c.getContext("2d")!;
    c2.imageSmoothingEnabled = false;
    return [c, c2] as const;
  };

  const [ground, c] = layer();
  const grass = c.createPattern(imgs.grass_bright, "repeat")!;
  const cobble = c.createPattern(imgs.cobble_light, "repeat")!;
  c.fillStyle = grass;
  c.fillRect(0, 0, L.w, L.h);
  c.fillStyle = "#7a6a44";
  for (const [x, y, w, h] of L.roads) c.fillRect(x - 3, y - 3, w + 6, h + 6);
  c.fillStyle = cobble;
  for (const [x, y, w, h] of L.roads) c.fillRect(x, y, w, h);
  for (const [x, y, w, h] of L.beds) {
    c.fillStyle = "#7a6a44";
    c.fillRect(x - 3, y - 3, w + 6, h + 6);
    c.fillStyle = grass;
    c.fillRect(x, y, w, h);
  }
  const inRoad = (x: number, y: number) => L.roads.some((r) => x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]);
  for (const [x, y, w, h] of [...L.roads, ...L.beds]) {
    for (let i = 0; i < (w + h) / 5; i++) {
      const top = rand() < 0.5;
      const horiz = rand() < w / (w + h);
      const px = Math.round(horiz ? x + rand() * w : top ? x : x + w);
      const py = Math.round(horiz ? (top ? y : y + h) : y + rand() * h);
      if (inRoad(px - 6, py) && inRoad(px + 6, py) && inRoad(px, py - 6) && inRoad(px, py + 6)) continue;
      c.fillStyle = rand() < 0.5 ? "#5aa828" : "#8fdc38";
      c.fillRect(px - 2, py - 1, 4, 3);
      c.fillRect(px - 1, py - 3, 2, 2);
    }
  }
  const cliff = c.createPattern(imgs.cliff_wall, "repeat")!;
  for (const [x, y, w, h] of L.cliffs) {
    c.fillStyle = cliff;
    c.fillRect(x, y, w, h);
    c.fillStyle = "#4db436";
    c.fillRect(x, y, w, 8);
    c.fillStyle = "#4a2e1c";
    c.fillRect(x, y + h - 4, w, 4);
  }
  // cut the water out, then edge it with stones
  c.save();
  c.globalCompositeOperation = "destination-out";
  for (const poly of L.water) {
    c.beginPath();
    poly.forEach(([x, y], i) => (i ? c.lineTo(x, y) : c.moveTo(x, y)));
    c.closePath();
    c.fill();
  }
  c.restore();
  for (const poly of L.water)
    for (let i = 0; i < poly.length; i++) {
      const [ax, ay] = poly[i];
      const [bx, by] = poly[(i + 1) % poly.length];
      if ((ax === bx && (ax <= 0 || ax >= L.w)) || (ay === by && (ay <= 0 || ay >= L.h))) continue;
      const n = Math.ceil(Math.hypot(bx - ax, by - ay) / 11);
      for (let k = 0; k < n; k++) {
        const x = Math.round(ax + ((bx - ax) * k) / n);
        const y = Math.round(ay + ((by - ay) * k) / n);
        const r = 5 + Math.floor(rand() * 3);
        c.fillStyle = "#4a3424";
        c.fillRect(x - r, y - r + 2, r * 2, r * 2 - 2);
        c.fillStyle = "#a0764c";
        c.fillRect(x - r + 1, y - r + 2, r * 2 - 2, r * 2 - 5);
        c.fillStyle = "#c9a374";
        c.fillRect(x - r + 2, y - r + 2, r, 2);
        c.fillStyle = "#6fbf2c";
        c.fillRect(x - r, y - r - 1, r * 2, 4);
      }
    }
  for (const [x, y, w, h] of L.shores) {
    c.fillStyle = "#4a3424";
    c.fillRect(x, y - 5, w, h + 5);
    c.fillStyle = grass;
    c.fillRect(x, y, w, h);
  }

  const [bridges, b] = layer();
  for (const r of L.bridges) {
    if (r.dir === "stone") {
      b.fillStyle = "#7a6a44";
      b.fillRect(r.x - 3, r.y, r.w + 6, r.h);
      b.fillStyle = b.createPattern(imgs.cobble_light, "repeat")!;
      b.fillRect(r.x, r.y, r.w, r.h);
    } else b.drawImage(imgs[r.dir === "h" ? "wood_bridge_h" : "wood_bridge"], r.x, r.y, r.w, r.h);
  }

  const water = ctx.createPattern(imgs.water_0, "repeat")!;
  const avatars = new Map<string, HTMLCanvasElement>();
  function avatar(id: string) {
    let sheet = avatars.get(id);
    if (!sheet) avatars.set(id, (sheet = makeAvatar(imgs.citizen, id)));
    return sheet;
  }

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
  function fence(o: VillageObject) {
    const [, x1, y1, , x2, y2] = o as [string, number, number, number, number, number];
    if (y1 === y2) {
      const im = imgs.fence_long;
      for (let x = x1 - 6; x < x2; x += im.width - 6) {
        const w = Math.min(im.width, x2 + 6 - x);
        ctx.drawImage(im, 0, 0, w, im.height, x, y1 - im.height + 2, w, im.height);
      }
    } else {
      const im = imgs.fence_vertical;
      for (let y = y1 - 30; y < y2; y += im.height - 14) {
        const h = Math.min(im.height, y2 - y);
        ctx.drawImage(im, 0, 0, im.width, h, x1 - 10, y, im.width, h);
      }
    }
  }
  function object(o: VillageObject, t: number, lit: boolean) {
    const [name, x, y, s] = o;
    if (name === "fence") return fence(o);
    const box = boxOf(o);
    if (lit) glow(x, y - box.h * 0.4, box.w * 0.85, 0.75);
    sprite(name, x, y, s);
    if (lit) {
      // a second, fainter pass over the walls so the windows look lit
      ctx.globalCompositeOperation = "lighter";
      glow(x, y - box.h * 0.28, box.w * 0.4, 0.28);
      ctx.globalCompositeOperation = "source-over";
    }
    if (name === "fountain") {
      ctx.fillStyle = "#dffaff";
      for (let i = 0; i < 9; i++) {
        const k = (t * 1.4 + i / 9) % 1;
        const side = i % 2 ? 1 : -1;
        ctx.fillRect(Math.round(x + side * k * (14 + i * 2)), Math.round(y - 100 + k * k * 50), 3, 4);
      }
    }
    if (name === "street_lamp") glow(x, y - 92 * s - 5, 26 + Math.sin(t * 7 + x) * 3, 0.45);
    if (name === "windmill_tower") {
      const a = ASSETS.windmill_sails;
      const scale = L.sails.scale * s;
      ctx.save();
      ctx.translate(x + (L.sails.x - 165) * s, y - (232 - L.sails.y) * s);
      ctx.rotate((Math.floor((t / 12) * 96) / 96) * Math.PI * 2);
      ctx.drawImage(imgs.windmill_sails, (-a.width * scale) / 2, (-a.height * scale) / 2, a.width * scale, a.height * scale);
      ctx.restore();
    }
    if (name === "blacksmith" && lit) sprite("smoke_f" + (Math.floor(t * 5) % 4), x + box.w * 0.12, box.y + 8, 1.6);
  }
  function shadow(o: VillageObject) {
    const box = boxOf(o);
    for (const [rx, ry, al] of [[0.53, 17, 0.13], [0.47, 12, 0.17], [0.4, 7, 0.2]]) {
      ctx.fillStyle = `rgba(30,55,10,${al})`;
      ctx.beginPath();
      ctx.ellipse(o[1] + 6, o[2] - 7, box.w * rx, ry, 0, 0, 7);
      ctx.fill();
    }
  }
  function walker(w: Walker, t: number) {
    const fr = ASSETS.citizen.frames!;
    const k = w.small ? 1.05 : 1.4;
    const row = w.walking && Math.floor(t * 7) % 2 ? 1 : 0;
    ctx.fillStyle = "rgba(0,0,0,.25)";
    ctx.beginPath();
    ctx.ellipse(w.x, w.y - 1, 16, 6, 0, 0, 7);
    ctx.fill();
    ctx.drawImage(avatar(w.id), w.dir * fr.cellW, row * fr.cellH, fr.cellW, fr.cellH, Math.round(w.x - (fr.cellW * k) / 2), Math.round(w.y - fr.cellH * k), fr.cellW * k, fr.cellH * k);
  }

  const houses = L.objects.filter((o) => /^(house_|shop|inn|blacksmith|town_hall)/.test(o[0]));

  /** Draw one frame. `lit` holds the objects whose building has someone working in it. */
  return function draw(t: number, walkers: Walker[], lit: Set<VillageObject>, extras: Extra[] = []) {
    ctx.imageSmoothingEnabled = false;
    ctx.save();
    ctx.translate(0, Math.floor(t * 14) % 32);
    ctx.fillStyle = water;
    ctx.fillRect(0, -32, L.w, L.h + 32);
    ctx.restore();
    ctx.fillStyle = "#9ff0ff";
    for (let i = 0; i < 90; i++) {
      const side = i % 2;
      const x = side ? 1430 + ((i * 37) % 90) : (i * 131 + t * 22) % L.w;
      const y = side ? (i * 89 + t * 34) % L.h : 960 + ((i * 17) % 46);
      if ((t * 2 + i) % 5 < 3) ctx.fillRect(Math.round(x), Math.round(y), side ? 3 : 10, side ? 10 : 3);
    }
    ctx.drawImage(ground, 0, 0);
    const [wx, wy, ww, wh] = L.waterfall;
    ctx.drawImage(imgs.waterfall, wx, wy, ww, wh);
    ctx.fillStyle = "#f0ffff";
    for (let i = 0; i < 14; i++) ctx.fillRect(wx - 4 + ((i * 23) % (ww + 4)), wy + wh - 6 + ((Math.floor(t * 7) + i) % 3) * 3, 7, 4);
    ctx.drawImage(bridges, 0, 0);
    for (const o of houses) shadow(o);
    const list = L.objects.map((o) => ({ y: o[0] === "fence" ? Math.max(o[2], o[5]!) : o[2], f: () => object(o, t, lit.has(o)) }));
    for (const w of walkers) list.push({ y: w.y, f: () => walker(w, t) });
    for (const e of extras) list.push({ y: e.y, f: () => e.draw(ctx) });
    list.sort((p, q) => p.y - q.y).forEach((i) => i.f());
  };
}
