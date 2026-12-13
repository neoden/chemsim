// One time step of the nuclei on the engine's forces: the same scheme as md.js (velocity
// Verlet, BAOAB Langevin with the thermostat on), as functions over the world's plain data.
// The random numbers come from world.rng, a mulberry32 state that is saved with the world.
import { FS, KB } from '../units.js';
import { numbersOf, massesOf } from './world.js';

export function uniform(w) {
  w.rng = (w.rng + 0x6d2b79f5) >>> 0;
  let t = w.rng;
  t = Math.imul(t ^ (t >>> 15), t | 1);
  t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
  return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
}
export function gaussian(w) {
  let u = 0;
  while (u === 0) u = uniform(w);
  return Math.sqrt(-2 * Math.log(u)) * Math.cos(2 * Math.PI * uniform(w));
}

// engine request for the world at positions x
export const request = (w, x, accuracy, orbitals = false) => ({
  numbers: numbersOf(w), positions: x, charge: w.charge, etemp: w.params.etemp, unpaired: w.unpaired, forces: true, orbitals, accuracy,
});

// forces of the engine plus the wall at w.x; sets w.f, w.epot. Returns the engine result.
export async function evaluate(w, engine, accuracy, orbitals = false) {
  const r = await engine.compute(request(w, w.x, accuracy, orbitals));
  if (!r.ok) return r;
  const f = Float64Array.from(r.forces), n = w.atoms.length, { radius: R, center: c, k } = w.params.wall;
  let wall = 0;
  if (R !== null) for (let i = 0; i < n; i++) {
    const d0 = w.x[3 * i] - c[0], d1 = w.x[3 * i + 1] - c[1], d2 = w.x[3 * i + 2] - c[2], d = Math.hypot(d0, d1, d2);
    if (d > R) {
      wall += 0.5 * k * (d - R) ** 2;
      f[3 * i] -= k * (d - R) * d0 / d; f[3 * i + 1] -= k * (d - R) * d1 / d; f[3 * i + 2] -= k * (d - R) * d2 / d;
    }
  }
  w.f = f;
  w.epot = r.energy + wall;
  return r;
}

export function removeDrift(w, mass) {
  const n = w.atoms.length, p = [0, 0, 0];
  let m = 0;
  for (let i = 0; i < n; i++) { m += mass[i]; for (let c = 0; c < 3; c++) p[c] += mass[i] * w.v[3 * i + c]; }
  for (let i = 0; i < n; i++) for (let c = 0; c < 3; c++) w.v[3 * i + c] -= p[c] / m;
}

export const dof = (w) => Math.max(1, 3 * w.atoms.length - 3);
export function ekin(w, mass = massesOf(w)) {
  let e = 0;
  for (let i = 0; i < w.atoms.length; i++) e += 0.5 * mass[i] * (w.v[3 * i] ** 2 + w.v[3 * i + 1] ** 2 + w.v[3 * i + 2] ** 2);
  return e;
}
export const temperature = (w, mass) => 2 * ekin(w, mass) / (KB * dof(w));

// Maxwell–Boltzmann velocities without drift, scaled to exactly `kelvin`
export function thermalize(w, kelvin) {
  const mass = massesOf(w), n = w.atoms.length;
  for (let i = 0; i < n; i++) {
    const s = Math.sqrt(KB * Math.max(kelvin, 0) / mass[i]);
    for (let c = 0; c < 3; c++) w.v[3 * i + c] = s * gaussian(w);
  }
  removeDrift(w, mass);
  const t = temperature(w, mass);
  if (t > 0) { const k = Math.sqrt(kelvin / t); for (let i = 0; i < w.v.length; i++) w.v[i] *= k; }
}

// One step; w.f must hold the forces at w.x. On an engine failure the world is left as it
// was and the failed result is returned; otherwise the engine result.
export async function step(w, engine, accuracy, mass = massesOf(w)) {
  const { dt, thermostat, temperature: T, tau } = w.params, h = dt * FS, n = w.atoms.length;
  const x0 = w.x.slice(), v0 = w.v.slice(), f0 = w.f, e0 = w.epot, rng0 = w.rng;
  for (let i = 0; i < n; i++) {
    const a = 0.5 * h / mass[i];
    for (let c = 0; c < 3; c++) { const k = 3 * i + c; w.v[k] += a * w.f[k]; w.x[k] += 0.5 * h * w.v[k]; }
  }
  if (thermostat) {
    const c1 = Math.exp(-dt / tau), c2 = Math.sqrt(1 - c1 * c1);
    for (let i = 0; i < n; i++) {
      const s = c2 * Math.sqrt(KB * T / mass[i]);
      for (let c = 0; c < 3; c++) w.v[3 * i + c] = c1 * w.v[3 * i + c] + s * gaussian(w);
    }
    removeDrift(w, mass); // the random kicks do not conserve momentum
  }
  for (let k = 0; k < 3 * n; k++) w.x[k] += 0.5 * h * w.v[k];
  const r = await evaluate(w, engine, accuracy);
  if (!r.ok) {
    w.x = x0; w.v = v0; w.f = f0; w.epot = e0; w.rng = rng0;
    return r;
  }
  for (let i = 0; i < n; i++) {
    const a = 0.5 * h / mass[i];
    for (let c = 0; c < 3; c++) w.v[3 * i + c] += a * w.f[3 * i + c];
  }
  w.time += dt;
  w.steps++;
  return r;
}
