/**
 * Pick fruit and vegetables, then share them with the animals. All local and just for fun.
 */
import { boxOf, L, type Extra, type Pt, type Walker, type VillageObject } from "./engine";
import type { Animal } from "./life";

export type Food = "apple" | "carrot" | "berry" | "fish";
export const FOOD_ICON: Record<Food, string> = { apple: "🍎", carrot: "🥕", berry: "🫐", fish: "🐟" };

/** What grows on what. */
const CROPS: Record<string, Food> = { garden: "carrot", tree_round: "apple", tree_small: "apple", bush: "berry" };
/** The pieces of a town carry its name and a number, such as research/bush_2. */
const cropOf = (o: VillageObject): Food | undefined => CROPS[o[0].replace(/^.*\//, "").split("_").slice(0, o[0].includes("tree") ? 2 : 1).join("_")];
const PICKING = 0.9;
const REGROW = 40;
const FULL = 20; // the most of one food the basket holds
/** What each animal would like best, first choice first. */
const TASTE: Record<Animal["kind"], Food[]> = { cat: ["fish", "berry", "apple", "carrot"], dog: ["apple", "fish", "carrot", "berry"], hen: ["berry", "carrot", "apple", "fish"], squirrel: ["apple", "berry", "carrot", "fish"], bird: ["berry", "apple", "carrot", "fish"] };

/** Kept while the app is open, so leaving the page does not empty it. */
const basket: Record<Food, number> = { apple: 0, carrot: 0, berry: 0, fish: 0 };

interface Floating {
  age: number;
  life: number;
  icon: string;
  at: () => Pt;
  to?: () => Pt;
}

export function createForage() {
  let clock = 0;
  const picked = new Map<VillageObject, number>(); // when it was last picked
  let picking: { object: VillageObject; food: Food; left: number } | undefined;
  let feeding = 0; // seconds left holding out food
  let floating: Floating[] = [];

  /** A ripe plant within arm's reach. */
  function ripe(you: Pt): VillageObject | undefined {
    let best: VillageObject | undefined;
    let bestD = 46;
    for (const o of L.objects) {
      if (!cropOf(o) || clock - (picked.get(o) ?? -REGROW) < REGROW) continue;
      const half = boxOf(o).w * 0.3;
      const d = Math.hypot(Math.max(0, Math.abs(you.x - o[1]) - half), you.y - (o[2] - 6));
      if (d < bestD) {
        best = o;
        bestD = d;
      }
    }
    return best;
  }

  /** The food this animal would get, if the basket has any. */
  const offer = (animal: Animal): Food | undefined => TASTE[animal.kind].find((f) => basket[f] > 0);

  return {
    ripe,
    offer,
    basket: () => (Object.keys(basket) as Food[]).filter((f) => basket[f] > 0).map((f) => ({ icon: FOOD_ICON[f], name: f, count: basket[f] })),
    cropOf,
    add(food: Food) {
      basket[food] = Math.min(FULL, basket[food] + 1);
    },
    /** What you are busy with, for how your villager stands. */
    doing: (): "pick" | "feed" | undefined => (picking ? "pick" : feeding > 0 ? "feed" : undefined),
    /** Start picking; it lands in the basket a moment later. */
    harvest(you: Walker): boolean {
      const object = ripe(you);
      if (!object || picking) return false;
      picked.set(object, clock);
      const food = cropOf(object)!;
      picking = { object, food, left: PICKING };
      you.dir = Math.abs(object[1] - you.x) > 30 ? (object[1] > you.x ? 1 : 3) : 2;
      const top = { x: object[1], y: object[2] - boxOf(object).h * 0.6 };
      floating.push({ age: 0, life: PICKING, icon: FOOD_ICON[food], at: () => top, to: () => ({ x: you.x, y: you.y - 50 }) });
      return true;
    },
    /** Take one piece out of the basket for an animal. */
    give(you: Walker, animal: Animal): boolean {
      const food = offer(animal);
      if (!food) return false;
      basket[food]--;
      feeding = 1;
      you.dir = animal.pos.x < you.x ? 3 : 1;
      floating.push({ age: 0, life: 0.6, icon: FOOD_ICON[food], at: () => ({ x: you.x, y: you.y - 50 }), to: () => ({ x: animal.pos.x, y: animal.pos.y - 14 }) });
      for (let i = 0; i < 3; i++) floating.push({ age: -0.8 - i * 0.45, life: 1.6, icon: "❤️", at: () => ({ x: animal.pos.x + (i - 1) * 16, y: animal.pos.y - 34 }) });
      return true;
    },
    step(dt: number) {
      clock += dt;
      feeding = Math.max(0, feeding - dt);
      floating = floating.filter((f) => (f.age += dt) < f.life);
      if (picking && (picking.left -= dt) <= 0) {
        this.add(picking.food);
        const object = picking.object;
        floating.push({ age: 0, life: 1, icon: `+1 ${FOOD_ICON[picking.food]}`, at: () => ({ x: object[1], y: object[2] - boxOf(object).h * 0.5 }) });
        picking = undefined;
      }
    },
    extras(): Extra[] {
      return floating
        .filter((f) => f.age >= 0)
        .map((f) => ({
          y: 100_001,
          draw: (ctx) => {
            const k = f.age / f.life;
            const a = f.at();
            const b = f.to?.();
            // thrown in an arc, or drifting upwards
            const x = b ? a.x + (b.x - a.x) * k : a.x;
            const y = b ? a.y + (b.y - a.y) * k - Math.sin(Math.PI * k) * 40 : a.y - k * 34;
            ctx.save();
            ctx.globalAlpha = b ? 1 : Math.min(1, (1 - k) * 2);
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.font = "bold 24px 'Segoe UI Emoji', sans-serif";
            ctx.lineWidth = 4;
            ctx.strokeStyle = "#2a1a10";
            if (f.icon.startsWith("+")) ctx.strokeText(f.icon, x, y);
            ctx.fillStyle = "#fff";
            ctx.fillText(f.icon, x, y);
            ctx.restore();
          },
        }));
    },
  };
}
