// One time step of the nuclei on the calculator's forces: the scheme of md.js (velocity
// Verlet; BAOAB Langevin with the thermostat on), as functions over the world's plain data.
// The thermostat's random numbers come from model.dynamics.thermostat.rng_state, which is
// saved with the world, so a loaded world goes on with the same stream.
import { FS, KB } from '../units.js';
import { numbersOf, massesOf } from './world.js';
import { gaussian } from './rng.js';

// calculator request for the world's atoms idx (default: all) at positions x
export function request(w, { idx = null, x = w.x, charge = w.charge, unpaired = w.unpaired, orbitals = false } = {}) {
  const numbers = numbersOf(w);
  const pick = idx ?? numbers.map((_, i) => i);
  return {
    numbers: pick.map((i) => numbers[i]),
    positions: idx ? Float64Array.from({ length: 3 * idx.length }, (_, k) => x[3 * idx[(k / 3) | 0] + k % 3]) : x,
    charge, unpaired, etemp: w.model.engine.electronic_temperature_K, accuracy: w.model.engine.scf_accuracy,
    forces: true, orbitals,
  };
}

// energy and forces of the soft wall at x, added onto f; returns the energy
export function wallTerm(model, x, f, n) {
  const wall = model.wall;
  if (!wall) return 0;
  const { center_bohr: c, radius_bohr: R, k_Eh_per_bohr2: k } = wall;
  let e = 0;
  for (let i = 0; i < n; i++) {
    const d0 = x[3 * i] - c[0], d1 = x[3 * i + 1] - c[1], d2 = x[3 * i + 2] - c[2], d = Math.hypot(d0, d1, d2);
    if (d > R) {
      e += 0.5 * k * (d - R) ** 2;
      f[3 * i] -= k * (d - R) * d0 / d; f[3 * i + 1] -= k * (d - R) * d1 / d; f[3 * i + 2] -= k * (d - R) * d2 / d;
    }
  }
  return e;
}

// forces of the calculator plus the wall at w.x; sets w.f and w.epot. Returns the result.
// fresh: the SCF starts from scratch, not from the calculator's previous electrons.
export async function evaluate(w, calc, fresh = false) {
  const r = await calc.compute(fresh ? { ...request(w), fresh } : request(w));
  if (!r.ok) return r;
  const f = Float64Array.from(r.forces);
  w.f = f;
  w.epot = r.energy + wallTerm(w.model, w.x, f, w.atoms.length);
  return r;
}

export function removeDrift(v, mass, idx = null) {
  const list = idx ?? Array.from(mass, (_, i) => i), p = [0, 0, 0];
  let m = 0;
  for (const i of list) { m += mass[i]; for (let c = 0; c < 3; c++) p[c] += mass[i] * v[3 * i + c]; }
  for (const i of list) for (let c = 0; c < 3; c++) v[3 * i + c] -= p[c] / m;
}

export const dof = (n) => Math.max(1, 3 * n - 3);
export function ekin(v, mass, idx = null) {
  let e = 0;
  for (const i of idx ?? Array.from(mass, (_, k) => k)) e += 0.5 * mass[i] * (v[3 * i] ** 2 + v[3 * i + 1] ** 2 + v[3 * i + 2] ** 2);
  return e;
}
export const temperature = (v, mass, idx = null) => 2 * ekin(v, mass, idx) / (KB * dof(idx ? idx.length : mass.length));

// Maxwell–Boltzmann velocities for the atoms idx, without drift, scaled to exactly `kelvin`;
// written into v. Draws from the stream r.
export function maxwell(v, mass, idx, kelvin, r) {
  for (const i of idx) {
    const s = Math.sqrt(KB * Math.max(kelvin, 0) / mass[i]);
    for (let c = 0; c < 3; c++) v[3 * i + c] = s * gaussian(r);
  }
  removeDrift(v, mass, idx);
  const t = temperature(v, mass, idx);
  if (t > 0) { const k = Math.sqrt(kelvin / t); for (const i of idx) for (let c = 0; c < 3; c++) v[3 * i + c] *= k; }
}

// One step; w.f must hold the forces at w.x. On a calculator failure the world is left as
// it was and the failed result is returned; otherwise the calculator's result.
export async function step(w, calc, mass = massesOf(w)) {
  const { dt_fs: dt, thermostat: th } = w.model.dynamics, h = dt * FS, n = w.atoms.length;
  const x0 = w.x.slice(), v0 = w.v.slice(), f0 = w.f, e0 = w.epot, rng0 = th?.rng_state;
  for (let i = 0; i < n; i++) {
    const a = 0.5 * h / mass[i];
    for (let c = 0; c < 3; c++) { const k = 3 * i + c; w.v[k] += a * w.f[k]; w.x[k] += 0.5 * h * w.v[k]; }
  }
  if (th) {
    const c1 = Math.exp(-dt / th.tau_fs), c2 = Math.sqrt(1 - c1 * c1), r = { state: th.rng_state };
    for (let i = 0; i < n; i++) {
      const s = c2 * Math.sqrt(KB * th.temperature_K / mass[i]);
      for (let c = 0; c < 3; c++) w.v[3 * i + c] = c1 * w.v[3 * i + c] + s * gaussian(r);
    }
    th.rng_state = r.state;
    if (th.remove_drift) removeDrift(w.v, mass); // the random kicks do not conserve momentum
  }
  for (let k = 0; k < 3 * n; k++) w.x[k] += 0.5 * h * w.v[k];
  const r = await evaluate(w, calc);
  if (!r.ok) {
    w.x = x0; w.v = v0; w.f = f0; w.epot = e0;
    if (th) th.rng_state = rng0;
    return r;
  }
  for (let i = 0; i < n; i++) {
    const a = 0.5 * h / mass[i];
    for (let c = 0; c < 3; c++) w.v[3 * i + c] += a * w.f[3 * i + c];
  }
  w.time_fs += dt;
  w.step++;
  return r;
}
