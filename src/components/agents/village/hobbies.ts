/**
 * What agents and neighbours do with their free time besides strolling: now and then someone
 * walks to a bridge to fish, or goes to feed an animal. Only animations, so no model is asked.
 */
import { createFishing } from "./fishing";
import { boxOf, bridgeBoxes, findPath, fishingSpot, L, nearestFree, type Extra, type Pt, type Walker } from "./engine";
import type { Animal } from "./life";

export type Hobbyist = Walker & { path: Pt[]; rest?: number };
interface Hobby {
  kind: "fish" | "feed";
  /** Seconds left once they have arrived; undefined on the way there. */
  left?: number;
  spot: Pt;
  animal?: Animal;
  fishing?: ReturnType<typeof createFishing>;
}

const ANGLERS = 3; // at most this many fish at once, and so on
const FEEDERS = 2;
/** How far someone walks to feed an animal, and how near it must still be when they get there. */
const FAR = 500;
const NEAR = 220;

/** Places on the bridges to fish from, away from the edge of the map. */
function banks(): Pt[] {
  const list: Pt[] = [];
  for (const r of bridgeBoxes())
    for (let y = r.y; y <= r.y + r.h; y += 16)
      for (let x = r.x; x <= r.x + r.w; x += 16) {
        const p = nearestFree({ x, y });
        if (p.x > 50 && p.x < L.w - 50 && p.y < L.h - 30 && Math.hypot(p.x - x, p.y - y) < 12 && fishingSpot(p)) list.push(p);
      }
  return list;
}

/** Would someone standing here be behind a roof or a tree? */
const hidden = (p: Pt) =>
  L.objects.some((o) => {
    const b = boxOf(o);
    return o[2] > p.y && p.x > b.x && p.x < b.x + b.w && p.y - 20 > b.y && p.y - 60 < b.y + b.h;
  });

export function createHobbies(animals: () => Animal[], feed: (animal: Animal, who: Pt) => void) {
  const busy = new Map<Hobbyist, Hobby>();
  let spots: Pt[] | undefined;
  const count = (kind: Hobby["kind"]) => [...busy.values()].filter((h) => h.kind === kind).length;
  const pick = <T>(list: T[]): T | undefined => list[Math.floor(Math.random() * list.length)];

  function stop(who: Hobbyist) {
    if (!busy.delete(who)) return;
    who.fishing = undefined;
    who.rest = 3 + Math.random() * 6;
  }

  function goFishing(who: Hobbyist): boolean {
    spots ??= banks();
    const taken = [...busy.values()].filter((h) => h.kind === "fish").map((h) => h.spot);
    const spot = pick(spots.filter((p) => taken.every((q) => Math.hypot(p.x - q.x, p.y - q.y) > 70)));
    const path = spot && findPath(who, spot, true);
    if (!spot || !path?.length) return false;
    who.path = path;
    busy.set(who, { kind: "fish", spot, fishing: createFishing() });
    return true;
  }

  function goFeeding(who: Hobbyist): boolean {
    const chosen = [...busy.values()].map((h) => h.animal?.pos);
    const animal = pick(animals().filter((a) => !chosen.includes(a.pos) && Math.hypot(a.pos.x - who.x, a.pos.y - who.y) < FAR));
    if (!animal) return false;
    // birds fly off when someone comes too close
    const gap = animal.kind === "bird" ? 90 : 56;
    const spot = nearestFree({ x: animal.pos.x + (who.x < animal.pos.x ? -gap : gap), y: animal.pos.y });
    if (hidden(spot)) return false;
    const path = findPath(who, spot, true);
    if (!path.length) return false;
    who.path = path;
    busy.set(who, { kind: "feed", spot, animal });
    return true;
  }

  return {
    active: (who: Hobbyist) => busy.has(who),
    stop,
    /** Perhaps begin something, and set off. False means they just stroll. */
    start(who: Hobbyist, keenOnFish = 0.2, keenOnAnimals = 0.2): boolean {
      const dice = Math.random();
      if (dice < keenOnFish) return count("fish") < ANGLERS && goFishing(who);
      if (dice < keenOnFish + keenOnAnimals) return count("feed") < FEEDERS && goFeeding(who);
      return false;
    },
    /** Call every frame for someone with a hobby, besides moving them along their path. */
    step(dt: number, who: Hobbyist) {
      const h = busy.get(who);
      if (!h) return;
      if (who.path.length || who.walking) {
        if (h.left !== undefined) stop(who); // called away
        return;
      }
      if (h.left === undefined) {
        if (Math.hypot(who.x - h.spot.x, who.y - h.spot.y) > 20) return stop(who); // stopped on the way
        if (h.animal) {
          const { pos } = h.animal;
          if (!animals().some((a) => a.pos === pos) || Math.hypot(pos.x - who.x, pos.y - who.y) > NEAR) return stop(who); // it left
          who.dir = pos.x < who.x ? 3 : 1;
          feed(h.animal, who);
          h.left = 6;
        } else h.left = 25 + Math.random() * 30;
      }
      h.left -= dt;
      if (h.left <= 0) return stop(who);
      h.fishing?.step(dt, who);
    },
    pose: (who: Hobbyist): "feed" | undefined => (busy.get(who)?.kind === "feed" && busy.get(who)!.left !== undefined ? "feed" : undefined),
    extras(): Extra[] {
      const list: Extra[] = [];
      for (const [who, h] of busy) {
        if (h.fishing) list.push(...h.fishing.extras());
        else if (h.left !== undefined)
          list.push({
            y: who.y - 20,
            draw: (ctx) => {
              // grain on the ground
              const side = who.dir === 3 ? -1 : 1;
              for (let i = 0; i < 9; i++) {
                ctx.fillStyle = i % 2 ? "#e0a93a" : "#b9762a";
                ctx.fillRect(Math.round(who.x + side * (20 + ((i * 7) % 26))) - 1, Math.round(who.y - 4 + ((i * 5) % 11)), 3, 2);
              }
            },
          });
      }
      return list;
    },
  };
}
