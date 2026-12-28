/**
 * Hellos in the village. They are only little animations, so they never call a model and cost no tokens.
 */
import type { Extra, Walker } from "./engine";

/** How close two villagers must come to greet, and how long before the same two greet again. */
const CLOSE = 70;
const AGAIN = 45;
const SHOWN = 2.2;

const HELLOS = ["Hi!", "Hello!", "Hey!", "Howdy!", "Yo!"];
const REPLIES: [string, string][] = [["👋", "Hi!"], ["😊", "Hello!"], ["👋", "Hey there!"], ["✨", "Good to see you!"], ["❤️", "Hi boss!"]];
const pick = <T>(list: T[]) => list[Math.floor(Math.random() * list.length)];

interface Greeting {
  who: Walker;
  icon: string;
  word: string;
  /** Negative while it waits for its turn. */
  age: number;
}

/** Turn to face someone, unless busy walking somewhere. */
function face(a: Walker, b: Walker) {
  if (a.walking) return;
  const dx = b.x - a.x;
  const dy = b.y - a.y;
  a.dir = Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? 1 : 3) : dy > 0 ? 0 : 2;
}

export function createGreetings() {
  let showing: Greeting[] = [];
  let clock = 0;
  const ids = new WeakMap<Walker, number>();
  let next = 0;
  const idOf = (w: Walker) => {
    if (!ids.has(w)) ids.set(w, next++);
    return ids.get(w)!;
  };
  const near = new Set<string>();
  const last = new Map<string, number>();
  let started = false;

  function say(who: Walker, icon: string, word: string, delay = 0) {
    showing = showing.filter((g) => g.who !== who);
    showing.push({ who, icon, word, age: -delay });
  }

  return {
    /** Agents who come close say hello to each other. */
    step(dt: number, agents: Walker[]) {
      clock += dt;
      showing = showing.filter((g) => (g.age += dt) < SHOWN);
      for (let i = 0; i < agents.length; i++)
        for (let j = i + 1; j < agents.length; j++) {
          const a = agents[i];
          const b = agents[j];
          const key = [idOf(a), idOf(b)].sort().join(":");
          if (Math.hypot(a.x - b.x, a.y - b.y) > CLOSE) {
            near.delete(key);
            continue;
          }
          if (near.has(key)) continue;
          near.add(key);
          // those already side by side when the town opens have met
          if (!started || clock - (last.get(key) ?? -AGAIN) < AGAIN) continue;
          last.set(key, clock);
          face(a, b);
          face(b, a);
          say(a, "👋", pick(HELLOS));
          say(b, "👋", pick(HELLOS), 0.5);
        }
      started = true;
    },
    /** Is this one waving right now? */
    waving: (w: Walker) => showing.some((g) => g.who === w && g.age >= 0),
    /** You wave; whoever is there waves back. */
    wave(you: Walker, them?: Walker) {
      say(you, "👋", pick(HELLOS));
      if (!them) return;
      face(you, them);
      face(them, you);
      say(them, ...pick(REPLIES), 0.6);
    },
    /** `t` is 0 when motion is reduced, which leaves the icons still. */
    extras(t: number): Extra[] {
      return showing
        .filter((g) => g.age >= 0)
        .map((g) => ({
          // above the roofs and trees
          y: 100_000,
          draw: (ctx) => {
            const pop = t ? Math.min(1, g.age / 0.18) : 1;
            const x = g.who.x + 30;
            const y = g.who.y - 82 - (t ? g.age * 8 : 0);
            ctx.save();
            ctx.globalAlpha = Math.min(1, (SHOWN - g.age) / 0.4);
            ctx.textAlign = "center";
            ctx.textBaseline = "middle";
            ctx.translate(x, y);
            ctx.scale(pop, pop);
            ctx.fillStyle = "#fdf6e3";
            ctx.strokeStyle = "#5b3a20";
            ctx.lineWidth = 3;
            ctx.beginPath();
            ctx.arc(0, 0, 22, 0, Math.PI * 2);
            ctx.fill();
            ctx.stroke();
            ctx.save();
            // a waving hand rocks; anything else bounces
            if (t && g.icon === "👋") ctx.rotate(Math.sin(g.age * 14) * 0.45);
            else if (t) ctx.translate(0, Math.sin(g.age * 9) * 3);
            ctx.font = "26px 'Segoe UI Emoji', sans-serif";
            ctx.fillStyle = "#000";
            ctx.fillText(g.icon, 0, 2);
            ctx.restore();
            ctx.font = "bold 18px sans-serif";
            ctx.lineWidth = 4;
            ctx.strokeStyle = "#2a1a10";
            ctx.strokeText(g.word, 0, -34);
            ctx.fillStyle = "#fff";
            ctx.fillText(g.word, 0, -34);
            ctx.restore();
          },
        }));
    },
  };
}
