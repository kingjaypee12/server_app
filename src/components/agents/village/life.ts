/**
 * Everyone in the village who is not working: some neighbours, two cats, a dog, two hens, two squirrels and some birds.
 * The animals come from a painted sheet.
 */
import { createHobbies } from "./hobbies";
import { createGait } from "./avatars";
import { findPath, follow, L, nearestFree, onRoad, type Extra, type Pt, type Walker } from "./engine";

/** A random spot on a road, optionally close to somewhere. */
export function roadSpot(near?: Pt, radius = Infinity): Pt {
  for (let i = 0; i < 100; i++) {
    const [x, y, w, h] = L.roads[Math.floor(Math.random() * L.roads.length)];
    const p = { x: x + Math.random() * w, y: y + Math.random() * h };
    if (!onRoad(p.x, p.y) && (L.lanes || L.paved)) continue;
    if (!near || Math.hypot(p.x - near.x, p.y - near.y) <= radius) return nearestFree(p);
  }
  return nearestFree(near ?? { x: L.w / 2, y: L.h / 2 });
}

type Kind = "folk" | "cat" | "dog" | "hen" | "squirrel";
interface Roamer extends Walker {
  kind: Kind;
  path: Pt[];
  speed: number;
  /** Seconds left standing still. */
  rest: number;
  /** Seconds left enjoying a treat from you. */
  fed: number;
  /** Seconds since it last lowered its head to eat. */
  peck: number;
}
/** An animal close enough to be given something. */
export interface Animal {
  kind: "cat" | "dog" | "hen" | "squirrel" | "bird";
  pos: Pt;
}
interface Bird extends Pt {
  from: Pt;
  to: Pt;
  /** 0 to 1 while flying, 1 when on the ground. */
  flight: number;
  wait: number;
  side: number;
  /** Seconds left pecking at your food, during which nothing scares it off. */
  fed: number;
  /** Seconds since it last lowered its head to eat. */
  peck: number;
  /** Seconds the current flight takes. */
  airtime: number;
}

const rest = (kind: Kind) => (kind === "cat" ? 5 + Math.random() * 12 : kind === "dog" ? 1 + Math.random() * 4 : 2 + Math.random() * 7);

function roamer(kind: Kind, id: string, speed: number): Roamer {
  const p = roadSpot();
  return { ...p, kind, id, speed, path: [], dir: 0, walking: false, rest: Math.random() * 3, fed: 0, peck: BOW + Math.random() * 3 };
}

/** The painted sheet: square cells, everyone facing right. Animals stand and swing their tail (0 to 3), walk (4 to 11) or bow to eat (12 to 17); birds stand (0), beat their wings (2 to 4) or bow (12 to 17). */
const CELL = 120;
const ROWS: Record<string, number> = { dog: 0, "cat-2": 1, "cat-1": 2, "hen-1": 6, "hen-2": 7, "squirrel-1": 8, "squirrel-2": 9 };
const DUCK = 3;
const BLUEBIRD = 4;
const MALLARD = 5;
const FLOCK = [DUCK, BLUEBIRD, MALLARD];
const SIZE: Record<string, number> = { dog: 58, cat: 52, hen: 42, squirrel: 38 };
/** The ground an animal covers in one full walk, or a squirrel in one leap. */
const STRIDE: Record<string, number> = { dog: 46, cat: 30, hen: 20, squirrel: 42 };
/** How far an animal wanders in one go; the others go further. */
const RANGE: Record<string, number> = { cat: 180, hen: 130, squirrel: 220 };
function paint(ctx: CanvasRenderingContext2D, sheet: HTMLImageElement, col: number, row: number, x: number, y: number, size: number, left: boolean) {
  ctx.save();
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = "high";
  ctx.translate(x, y);
  if (left) ctx.scale(-1, 1);
  ctx.drawImage(sheet, col * CELL, row * CELL, CELL, CELL, -size / 2, -size, size, size);
  ctx.restore();
}
/**
 * How far down a head is, from 0 to 6, by the seconds since it last started down. It passes through every picture in
 * between, because swapping two different ones looks like blinking.
 */
const BOW = 0.8;
const bowing = (peck: number) => (peck < BOW ? Math.round(6 * Math.sin((Math.PI * peck) / BOW)) : 0);
/** Count on while they stand; someone who moves starts again with their head up. */
function countPeck(a: { peck: number; fed: number }, dt: number, standing: boolean, every: number) {
  a.peck = standing ? a.peck + dt : BOW;
  if (a.peck >= (a.fed > 0 ? BOW + 0.1 : every)) a.peck = 0;
}
function groundShadow(ctx: CanvasRenderingContext2D, x: number, y: number, r: number, alpha: number) {
  ctx.fillStyle = `rgba(0,0,0,${alpha})`;
  ctx.beginPath();
  ctx.ellipse(x, y - 1, r, r * 0.3, 0, 0, 7);
  ctx.fill();
}

/** Side view, facing right; mirrored when walking left. */
function drawAnimal(ctx: CanvasRenderingContext2D, a: Roamer, t: number, sheet: HTMLImageElement, step: number) {
  const little = a.kind === "hen" || a.kind === "squirrel";
  // these peck or nibble now and then, and all the time while there is food
  const bow = little ? bowing(a.peck) : 0;
  // squirrels bound along
  const hop = a.kind === "squirrel" && a.walking ? Math.sin((Math.PI * step) / 8) * 8 : 0;
  // tails swing slowly, and a dog's faster, above all while it has your attention
  const swing = Math.floor(t * (a.kind === "dog" ? (a.fed > 0 ? 14 : 7) : 2.5) + ROWS[a.id]) % 4;
  groundShadow(ctx, a.x, a.y, little ? 9 : 14, 0.22);
  paint(ctx, sheet, a.walking ? 4 + step : bow ? 11 + bow : swing, ROWS[a.id], a.x, a.y - hop, SIZE[a.kind], a.dir === 3);
}

/** How fast a bird crosses the town, in pixels a second. */
const BIRD_SPEED = 130;

/** Take off, stay level, come down: 0 on the ground, 1 at cruising height. */
function altitude(flight: number): number {
  const k = Math.max(0, Math.min(1, flight / 0.22, (1 - flight) / 0.3));
  return k * k * (3 - 2 * k);
}

function drawBird(ctx: CanvasRenderingContext2D, b: Bird, t: number, sheet: HTMLImageElement, row: number) {
  const flying = b.flight < 1;
  const high = flying ? altitude(b.flight) : 0;
  const bob = high > 0.9 ? Math.sin(t * 5 + b.side * 2) * 2 : 0;
  const dir = b.side > 0 ? 1 : -1;
  // wing frames: raised, level, lowered
  const frame = flying ? [0, 1, 2, 1][Math.floor(t * 11 + b.side * 3) & 3] : -1;
  const bow = flying ? 0 : bowing(b.peck);
  groundShadow(ctx, b.x, b.y, row === BLUEBIRD ? 8 : 11, 0.2 - high * 0.11);
  paint(ctx, sheet, flying ? 2 + frame : bow ? 11 + bow : 0, row, b.x, b.y - high * 42 + bob, row === BLUEBIRD ? 36 : row === MALLARD ? 42 : 46, dir < 0);
}

export function createLife() {
  const folk = [roamer("folk", "neighbour-anna", 60), roamer("folk", "neighbour-bo", 48), roamer("folk", "neighbour-cleo", 72), roamer("folk", "neighbour-dan", 54)];
  const animals = [roamer("cat", "cat-1", 55), roamer("cat", "cat-2", 45), roamer("dog", "dog", 115), roamer("hen", "hen-1", 38), roamer("hen", "hen-2", 34), roamer("squirrel", "squirrel-1", 130), roamer("squirrel", "squirrel-2", 145)];
  const gait = createGait();
  const birds: Bird[] = Array.from({ length: 8 }, (_, i) => {
    const flock = i < 4 ? { x: 640, y: 420 } : { x: 900, y: 660 };
    const p = roadSpot(flock, 140);
    return { ...p, from: p, to: p, flight: 1, wait: Math.random() * 6, side: i % 2 ? 1 : -1, airtime: 1, fed: 0, peck: BOW + Math.random() * 2.5 };
  });

  /** Head for a new place on the wing. */
  function takeOff(b: Bird, to: Pt) {
    b.from = { x: b.x, y: b.y };
    b.to = to;
    b.side = to.x > b.from.x ? 1 : -1;
    b.airtime = Math.max(1.8, Math.hypot(to.x - b.x, to.y - b.y) / BIRD_SPEED);
    b.flight = 0;
  }

  /** It comes over to you. Food for one bird brings the whole flock. */
  function feed(animal: Animal, you: Pt) {
    const pet = animals.find((a) => a === animal.pos);
    if (pet) {
      pet.fed = 9;
      pet.rest = 7;
      pet.path = findPath(pet, nearestFree({ x: you.x + (pet.x < you.x ? -40 : 40), y: you.y + 6 }), true);
      return;
    }
    birds.forEach((b, i) => {
      if (Math.hypot(b.x - you.x, b.y - you.y) > 600) return;
      const angle = (i / birds.length) * Math.PI * 2;
      takeOff(b, nearestFree({ x: you.x + Math.cos(angle) * 58, y: you.y + 14 + Math.sin(angle) * 30 }));
      b.fed = b.airtime + 7;
      b.wait = 3 + Math.random() * 5;
    });
  }
  const hungry = (): Animal[] => [
    ...animals.filter((a) => a.fed <= 0).map((a) => ({ kind: a.kind as Animal["kind"], pos: a })),
    ...birds.filter((b) => b.fed <= 0 && b.flight >= 1).map((b) => ({ kind: "bird" as const, pos: b })),
  ];
  const hobbies = createHobbies(hungry, feed);

  function move(a: Roamer, dt: number, you: Pt) {
    if (hobbies.active(a)) {
      follow(a, a.speed * dt);
      hobbies.step(dt, a);
      return;
    }
    a.fed = Math.max(0, a.fed - dt);
    if (follow(a, a.speed * dt)) {
      // animals are drawn side-on, so keep the last left or right they faced
      if (a.kind !== "folk" && a.path.length) a.dir = a.path[0].x < a.x ? 3 : 1;
      return;
    }
    if (a.fed > 0) a.dir = you.x < a.x ? 3 : 1; // looking at you, hoping for more
    a.rest -= dt;
    if (a.rest > 0 || a.peck < BOW) return; // head up before going anywhere
    a.rest = rest(a.kind);
    // Dan would rather fish than do anything else
    if (a.kind === "folk" && hobbies.start(a, a.id === "neighbour-dan" ? 0.6 : 0.2)) return;
    // the dog likes your company
    const near = a.kind === "dog" && Math.random() < 0.6 ? nearestFree({ x: you.x - 40, y: you.y + 8 }) : roadSpot(a, RANGE[a.kind] ?? 420);
    a.path = findPath(a, near, true);
  }

  function fly(b: Bird, dt: number, scared: Pt[]) {
    b.fed = Math.max(0, b.fed - dt);
    if (b.flight < 1) {
      b.flight = Math.min(1, b.flight + dt / b.airtime);
      // gather speed leaving the ground and slow down to land
      const f = b.flight;
      const along = f * f * (3 - 2 * f) * 0.5 + f * 0.5;
      b.x = b.from.x + (b.to.x - b.from.x) * along;
      b.y = b.from.y + (b.to.y - b.from.y) * along;
      return;
    }
    if (b.fed > 0) return;
    b.wait -= dt;
    const startled = scared.some((p) => Math.hypot(p.x - b.x, p.y - b.y) < 60);
    if ((b.wait > 0 || b.peck < BOW) && !startled) return;
    // a flight worth taking: a short one looks like a hop
    let to = roadSpot(b, 600);
    for (let i = 0; i < 8 && Math.hypot(to.x - b.x, to.y - b.y) < 260; i++) to = roadSpot(b, 600);
    takeOff(b, to);
    b.wait = 7 + Math.random() * 14;
  }

  return {
    step(dt: number, you: Pt) {
      for (const a of [...folk, ...animals]) {
        move(a, dt, you);
        countPeck(a, dt, !a.walking, 4);
      }
      const dog = animals[2];
      for (const b of birds) {
        fly(b, dt, [you, dog, ...folk]);
        countPeck(b, dt, b.flight >= 1, 3.5);
      }
    },
    /** The closest hungry animal: a cat, dog, hen or squirrel at your feet, or birds a short way off. */
    nearest(you: Pt): Animal | undefined {
      let best: Animal | undefined;
      let bestD = Infinity;
      const consider = (kind: Animal["kind"], pos: Pt & { fed: number }, reach: number) => {
        const d = Math.hypot(pos.x - you.x, pos.y - you.y);
        if (pos.fed <= 0 && d <= reach && d / reach < bestD) {
          best = { kind, pos };
          bestD = d / reach;
        }
      };
      for (const a of animals) consider(a.kind as Animal["kind"], a, 90);
      for (const b of birds) consider("bird", b, 190);
      return best;
    },
    feed,
    hobbies,
    /** The neighbours are drawn like any other villager. */
    walkers: folk,
    /** sheet: the painted animals. */
    extras(t: number, sheet: HTMLImageElement): Extra[] {
      return [
        ...hobbies.extras(),
        ...animals.map((a) => ({ y: a.y, draw: (ctx: CanvasRenderingContext2D) => drawAnimal(ctx, a, t, sheet, gait(a, STRIDE[a.kind])) })),
        // birds in the air pass over the roofs
        ...birds.map((b, i) => ({ y: b.flight < 1 ? L.h + 1 : b.y, draw: (ctx: CanvasRenderingContext2D) => drawBird(ctx, b, t, sheet, FLOCK[i % 3]) })),
      ];
    },
  };
}
