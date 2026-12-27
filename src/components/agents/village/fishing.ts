/**
 * A bit of fun: stand still on a bridge for a moment and your villager goes fishing.
 * Everything is drawn here, so it needs no image files.
 */
import { fishingSpot, type Extra, type Pt, type Walker } from "./engine";

/** Seconds of standing still before the rod comes out. */
const PATIENCE = 2.5;
const CAST = 0.7;
const REEL = 0.9;
const SHOW = 1.2;

type Stage = "cast" | "wait" | "bite" | "reel" | "show";

export function createFishing(onCatch: () => void = () => {}) {
  let still = 0;
  let at: Pt | undefined; // where you stood last frame
  let spot: ReturnType<typeof fishingSpot>;
  let angler: Walker | undefined;
  let stage: Stage = "cast";
  let time = 0; // seconds into this stage
  let wait = 0;
  let caught = 0;

  function go(next: Stage) {
    stage = next;
    time = 0;
    if (next === "wait") wait = 3 + Math.random() * 6;
  }

  function step(dt: number, you: Walker) {
    const moved = you.walking || !at || Math.hypot(you.x - at.x, you.y - at.y) > 0.5;
    at = { x: you.x, y: you.y };
    if (moved) {
      still = 0;
      angler = undefined;
      return;
    }
    if (!angler) {
      still += dt;
      if (still < PATIENCE) return;
      spot = fishingSpot(you);
      if (!spot) return;
      angler = you;
      go("cast");
    }
    you.dir = spot!.dir;
    time += dt;
    if (stage === "cast" && time >= CAST) go("wait");
    else if (stage === "wait" && time >= wait) go("bite");
    else if (stage === "bite" && time >= 0.9) go("reel");
    else if (stage === "reel" && time >= REEL) {
      caught++;
      onCatch();
      go("show");
    } else if (stage === "show" && time >= SHOW) go("cast");
  }

  function fish(ctx: CanvasRenderingContext2D, x: number, y: number, flip: number) {
    ctx.fillStyle = "#ff9a3c";
    ctx.fillRect(x - 8, y - 5, 16, 10);
    ctx.fillRect(x + (flip > 0 ? -14 : 8), y - 8, 6, 16); // tail
    ctx.fillStyle = "#ffd9a8";
    ctx.fillRect(x - 5, y + 1, 10, 3);
    ctx.fillStyle = "#1d2230";
    ctx.fillRect(x + (flip > 0 ? 3 : -6), y - 3, 3, 3);
  }

  function splash(ctx: CanvasRenderingContext2D, x: number, y: number, k: number) {
    ctx.fillStyle = "#e8fbff";
    for (let i = -2; i <= 2; i++) ctx.fillRect(Math.round(x + i * 9 * (0.5 + k)) - 2, Math.round(y - Math.sin(Math.PI * k) * (18 - Math.abs(i) * 4)), 4, 4);
  }

  function draw(ctx: CanvasRenderingContext2D, you: Walker, target: NonNullable<typeof spot>) {
    const side = target.dir === 3 ? -1 : 1;
    const hand = { x: you.x + side * 10, y: you.y - 30 };
    const reach = { 0: [18, -22], 1: [36, -34], 2: [16, -56], 3: [-36, -34] }[target.dir]!;
    const casting = stage === "cast" ? time / CAST : 1;
    // the rod swings back and then forward as the line goes out
    const swing = stage === "cast" ? Math.sin(Math.PI * Math.min(1, casting * 1.6)) * -24 : stage === "reel" ? -14 : stage === "bite" ? Math.sin(time * 30) * 3 : 0;
    const tip = { x: hand.x + reach[0] + side * swing * 0.6, y: hand.y + reach[1] + swing };

    ctx.lineCap = "round";
    ctx.strokeStyle = "#3a2412";
    ctx.lineWidth = 5;
    ctx.beginPath();
    ctx.moveTo(hand.x, hand.y);
    ctx.lineTo(tip.x, tip.y);
    ctx.stroke();
    ctx.strokeStyle = "#b8823f";
    ctx.lineWidth = 2;
    ctx.stroke();

    // where the end of the line is
    let end = { x: target.x, y: target.y };
    if (stage === "cast") {
      const k = Math.max(0, (casting - 0.35) / 0.65);
      end = { x: tip.x + (target.x - tip.x) * k, y: tip.y + (target.y - tip.y) * k - Math.sin(Math.PI * k) * 40 };
    } else if (stage === "wait") end.y += Math.sin(time * 3) * 2;
    else if (stage === "bite") end.y += Math.floor(time * 10) % 2 ? 6 : 1;
    else if (stage === "reel") {
      const k = time / REEL;
      end = { x: target.x + (hand.x - target.x) * k, y: target.y + (hand.y - target.y) * k - Math.sin(Math.PI * k) * 70 };
    } else end = { x: tip.x, y: tip.y + 26 };

    ctx.strokeStyle = "rgba(255,255,255,.85)";
    ctx.lineWidth = 1.5;
    ctx.beginPath();
    ctx.moveTo(tip.x, tip.y);
    ctx.lineTo(end.x, end.y);
    ctx.stroke();

    if (stage === "reel") {
      if (time < 0.4) splash(ctx, target.x, target.y, time / 0.4);
      fish(ctx, Math.round(end.x), Math.round(end.y), side);
    } else if (stage === "show") fish(ctx, Math.round(end.x), Math.round(end.y + 4), side);
    else {
      if (stage !== "cast") {
        // rings on the water
        const k = (time * (stage === "bite" ? 2.5 : 0.7)) % 1;
        ctx.strokeStyle = `rgba(230,250,255,${0.8 - k * 0.8})`;
        ctx.lineWidth = 2;
        ctx.beginPath();
        ctx.ellipse(target.x, target.y + 3, 6 + k * 18, 2 + k * 7, 0, 0, 7);
        ctx.stroke();
      }
      ctx.fillStyle = "#f4f6fb";
      ctx.fillRect(Math.round(end.x) - 4, Math.round(end.y) - 1, 8, 5);
      ctx.fillStyle = "#e8453c";
      ctx.fillRect(Math.round(end.x) - 4, Math.round(end.y) - 6, 8, 5);
    }

    const word = stage === "bite" ? "!" : stage === "show" ? `Got one! (${caught})` : "";
    if (word) {
      ctx.font = "bold 22px sans-serif";
      ctx.textAlign = "center";
      ctx.lineWidth = 4;
      ctx.strokeStyle = "#2a1a10";
      ctx.strokeText(word, you.x, you.y - 108);
      ctx.fillStyle = "#ffe27a";
      ctx.fillText(word, you.x, you.y - 108);
    }
  }

  return {
    step,
    extras(): Extra[] {
      const you = angler;
      const target = spot;
      if (!you || !target) return [];
      // behind you when you face away from the screen
      return [{ y: you.y + (target.dir === 2 ? -1 : 1), draw: (ctx) => draw(ctx, you, target) }];
    },
  };
}
