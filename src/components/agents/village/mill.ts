/** The windmill's sails: they turn while a command runs, and coast to a stop when it ends. */

/** Radians a second at full speed: one turn takes about four seconds. */
const FULL = 1.55;
/** Seconds to get up to speed. */
const SPIN_UP = 2.2;
/** Four equal blades, so the sails look the same after every quarter turn. */
const QUARTER = Math.PI / 2;

export function createMill() {
  let angle = 0;
  let speed = 0;
  /** While stopping: how hard to brake so the sails end up exactly as they are painted at rest. */
  let brake = 0;

  function step(dt: number, running: boolean) {
    // even a very short command gets a proper turn: braking from a crawl would take minutes to reach the next rest
    if (running || (speed && !brake && speed < FULL * 0.6)) {
      brake = 0;
      const was = speed;
      speed = Math.min(FULL, speed + (FULL / SPIN_UP) * dt);
      angle = (angle + ((was + speed) / 2) * dt) % QUARTER;
      return;
    }
    if (!speed) return;
    if (!brake) {
      // the first resting place that leaves time to slow down gently
      let left = QUARTER - angle;
      while (left < speed * 0.8) left += QUARTER;
      brake = (speed * speed) / (2 * left);
    }
    const time = Math.min(dt, speed / brake);
    angle = (angle + speed * time - (brake * time * time) / 2) % QUARTER;
    speed -= brake * time;
    if (speed < 1e-6) speed = brake = angle = 0;
  }

  return { step, angle: () => angle, turning: () => speed > 0 };
}
