/**
 * Everyone in the village who is not working: a few neighbours, two cats, a dog and some birds.
 * The animals are drawn here pixel by pixel, so they need no image files.
 */
import { findPath, follow, L, nearestFree, type Extra, type Pt, type Walker } from "./engine";

/** A random spot on a road, optionally close to somewhere. */
export function roadSpot(near?: Pt, radius = Infinity): Pt {
  for (let i = 0; i < 30; i++) {
    const [x, y, w, h] = L.roads[Math.floor(Math.random() * L.roads.length)];
    const p = { x: x + Math.random() * w, y: y + Math.random() * h };
    if (!near || Math.hypot(p.x - near.x, p.y - near.y) <= radius) return nearestFree(p);
  }
  return nearestFree(near ?? { x: L.w / 2, y: L.h / 2 });
}

type Kind = "folk" | "cat" | "dog";
interface Roamer extends Walker {
  kind: Kind;
  path: Pt[];
  speed: number;
  /** Seconds left standing still. */
  rest: number;
  coat: [string, string];
}
interface Bird extends Pt {
  from: Pt;
  to: Pt;
  /** 0 to 1 while flying, 1 when on the ground. */
  flight: number;
  wait: number;
  side: number;
  /** Seconds the current flight takes. */
  airtime: number;
}

const rest = (kind: Kind) => (kind === "cat" ? 5 + Math.random() * 12 : kind === "dog" ? 1 + Math.random() * 4 : 2 + Math.random() * 7);

function roamer(kind: Kind, id: string, speed: number, coat: [string, string] = ["", ""]): Roamer {
  const p = roadSpot();
  return { ...p, kind, id, speed, coat, path: [], dir: 0, walking: false, rest: Math.random() * 3 };
}

/** Side view, facing right; mirrored when walking left. */
function drawAnimal(ctx: CanvasRenderingContext2D, a: Roamer, t: number) {
  const [body, dark] = a.coat;
  const s = 3; // one art pixel
  const step = a.walking && Math.floor(t * 8) % 2 ? 1 : 0;
  const sitting = !a.walking && a.kind === "cat";
  const size = a.kind === "dog" ? 1.8 : 1.55;
  ctx.save();
  ctx.translate(Math.round(a.x), Math.round(a.y));
  ctx.scale(size, size);
  ctx.fillStyle = "rgba(0,0,0,.22)";
  ctx.beginPath();
  ctx.ellipse(0, -1, 14, 4, 0, 0, 7);
  ctx.fill();
  if (a.dir === 3) ctx.scale(-1, 1);
  const px = (x: number, y: number, w: number, h: number, colour: string) => {
    ctx.fillStyle = colour;
    ctx.fillRect(x * s, y * s, w * s, h * s);
  };
  const outline = "#2a1a10";
  if (sitting) {
    px(-4, -6, 6, 6, outline);
    px(-3, -5, 4, 5, body);
    px(-6, -2, 3, 1, dark); // tail on the ground
    px(-1, -10, 6, 5, outline);
    px(0, -9, 4, 3, body);
  } else {
    px(-5, -6, 9, 5, outline);
    px(-4, -5, 7, 3, body);
    px(-2, -5, 2, 3, dark);
    px(-4 + step, -2, 1, 2, dark);
    px(-2 - step, -2, 1, 2, body);
    px(1 + step, -2, 1, 2, dark);
    px(3 - step, -2, 1, 2, body);
    px(2, -9, 6, 5, outline);
    px(3, -8, 4, 3, body);
    const wag = a.kind === "dog" && Math.floor(t * 9) % 2 ? 1 : 0;
    px(-6, -8 + wag, 1, 3, dark); // tail
  }
  const headX = sitting ? 0 : 3;
  const headY = sitting ? -9 : -8;
  if (a.kind === "cat") {
    px(headX, headY - 2, 1, 2, dark);
    px(headX + 3, headY - 2, 1, 2, dark);
  } else {
    px(headX - 1, headY, 1, 3, dark); // floppy ear
    px(headX + 4, headY + 1, 2, 2, body); // muzzle
    px(headX + 5, headY + 1, 1, 1, outline);
  }
  px(headX + 2, headY + 1, 1, 1, outline); // eye
  ctx.restore();
}

/** How fast a bird crosses the town, in pixels a second. */
const BIRD_SPEED = 130;

/** Take off, stay level, come down: 0 on the ground, 1 at cruising height. */
function altitude(flight: number): number {
  const k = Math.max(0, Math.min(1, flight / 0.22, (1 - flight) / 0.3));
  return k * k * (3 - 2 * k);
}

function drawBird(ctx: CanvasRenderingContext2D, b: Bird, t: number) {
  const flying = b.flight < 1;
  const high = flying ? altitude(b.flight) : 0;
  const x = Math.round(b.x);
  const bob = high > 0.9 ? Math.sin(t * 5 + b.side * 2) * 2 : 0;
  const y = Math.round(b.y - high * 42 + bob);
  const dir = b.side > 0 ? 1 : -1;
  ctx.save();
  ctx.translate(x, b.y);
  ctx.scale(1.6, 1.6);
  ctx.translate(-x, -b.y);
  // the shadow stays on the ground and fades as the bird climbs
  ctx.fillStyle = `rgba(0,0,0,${0.2 - high * 0.11})`;
  ctx.fillRect(x - 5, Math.round(b.y) - 1, 10, 3);
  /** A rectangle measured forwards from the bird's middle, mirrored when it faces left. */
  const part = (forward: number, top: number, w: number, h: number, colour: string) => {
    ctx.fillStyle = colour;
    ctx.fillRect(dir > 0 ? x + forward : x - forward - w, y + top, w, h);
  };
  const peck = !flying && Math.floor(t * 3 + b.side * 5) % 7 === 0 ? 3 : 0;
  // wing frames: raised, level, lowered
  const frame = flying ? [0, 1, 2, 1][Math.floor(t * 11 + b.side * 3) & 3] : -1;
  const wing = (colour: string, forward: number) => {
    if (frame === 0) {
      part(forward - 2, -12, 5, 5, colour);
      part(forward - 4, -16, 4, 4, colour);
    } else if (frame === 1) part(forward - 7, -8, 10, 3, colour);
    else {
      part(forward - 2, -4, 5, 4, colour);
      part(forward - 4, 0, 4, 4, colour);
    }
  };
  if (flying) wing("#8f9bb3", 3); // the far wing
  part(-5, -8, 9, 6, "#f4f6fb");
  part(-9, flying ? -8 : -10, 4, 3, "#dfe4ee"); // tail
  part(2, -12 + peck, 5, 5, "#f4f6fb");
  part(7, -10 + peck, 3, 2, "#f2a531");
  part(4, -11 + peck, 2, 2, "#1d2230");
  if (flying) wing("#b9c3d6", 0);
  else part(-3, -7, 5, 3, "#b9c3d6");
  ctx.restore();
}

export function createLife() {
  const folk = [roamer("folk", "neighbour-anna", 60), roamer("folk", "neighbour-bo", 48), roamer("folk", "neighbour-cleo", 72)];
  const animals = [roamer("cat", "cat-1", 55, ["#e8913a", "#b4601c"]), roamer("cat", "cat-2", 45, ["#8b8f9c", "#4d515e"]), roamer("dog", "dog", 115, ["#c79a63", "#6e4a28"])];
  const birds: Bird[] = Array.from({ length: 6 }, (_, i) => {
    const flock = i < 3 ? { x: 640, y: 420 } : { x: 900, y: 660 };
    const p = roadSpot(flock, 140);
    return { ...p, from: p, to: p, flight: 1, wait: Math.random() * 6, side: i % 2 ? 1 : -1, airtime: 1 };
  });

  function move(a: Roamer, dt: number, you: Pt) {
    if (follow(a, a.speed * dt)) {
      // animals are drawn side-on, so keep the last left or right they faced
      if (a.kind !== "folk" && a.path.length) a.dir = a.path[0].x < a.x ? 3 : 1;
      return;
    }
    a.rest -= dt;
    if (a.rest > 0) return;
    a.rest = rest(a.kind);
    // the dog likes your company
    const near = a.kind === "dog" && Math.random() < 0.6 ? nearestFree({ x: you.x - 40, y: you.y + 8 }) : roadSpot(a, a.kind === "cat" ? 180 : 420);
    a.path = findPath(a, near, true);
  }

  function fly(b: Bird, dt: number, scared: Pt[]) {
    if (b.flight < 1) {
      b.flight = Math.min(1, b.flight + dt / b.airtime);
      // gather speed leaving the ground and slow down to land
      const f = b.flight;
      const along = f * f * (3 - 2 * f) * 0.5 + f * 0.5;
      b.x = b.from.x + (b.to.x - b.from.x) * along;
      b.y = b.from.y + (b.to.y - b.from.y) * along;
      return;
    }
    b.wait -= dt;
    const startled = scared.some((p) => Math.hypot(p.x - b.x, p.y - b.y) < 60);
    if (b.wait > 0 && !startled) return;
    b.from = { x: b.x, y: b.y };
    // a flight worth taking: a short one looks like a hop
    let to = roadSpot(b, 600);
    for (let i = 0; i < 8 && Math.hypot(to.x - b.x, to.y - b.y) < 260; i++) to = roadSpot(b, 600);
    b.to = to;
    b.side = to.x > b.from.x ? 1 : -1;
    b.airtime = Math.max(1.8, Math.hypot(to.x - b.x, to.y - b.y) / BIRD_SPEED);
    b.flight = 0;
    b.wait = 7 + Math.random() * 14;
  }

  return {
    step(dt: number, you: Pt) {
      for (const a of [...folk, ...animals]) move(a, dt, you);
      const dog = animals[2];
      for (const b of birds) fly(b, dt, [you, dog, ...folk]);
    },
    /** The neighbours are drawn like any other villager. */
    walkers: folk as Walker[],
    extras(t: number): Extra[] {
      return [
        ...animals.map((a) => ({ y: a.y, draw: (ctx: CanvasRenderingContext2D) => drawAnimal(ctx, a, t) })),
        // birds in the air pass over the roofs
        ...birds.map((b) => ({ y: b.flight < 1 ? L.h + 1 : b.y, draw: (ctx: CanvasRenderingContext2D) => drawBird(ctx, b, t) })),
      ];
    },
  };
}
