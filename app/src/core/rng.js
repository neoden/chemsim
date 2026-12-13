// Random number streams: mulberry32, the algorithm the model names (model.rng.algorithm).
// A stream is { state }, a 32-bit integer; seeding a stream with s gives state s >>> 0, as
// md.js does. Every action with a seed starts a stream of its own from that seed; the
// thermostat's stream goes on from step to step, and its state is part of the world.
export const ALGORITHM = 'mulberry32';

export const stream = (seed) => ({ state: seed >>> 0 });

export function uniform(r) {
  r.state = (r.state + 0x6d2b79f5) >>> 0;
  let t = r.state;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}

export function gaussian(r) {
  let u = 0;
  while (u === 0) u = uniform(r);
  return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * uniform(r));
}
