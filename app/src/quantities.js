// Amounts as the engine writes them: every one comes with its unit,
// { unit: 'A', amount: 3.2 }. The page works in bohr, hartree, femtoseconds and kelvin; this
// reads the engine's quantities into those and writes the page's numbers as quantities.
//
// Only the units the engine has for each kind are read; anything else is an error, loudly,
// and not a number in the wrong unit.
import { BOHR_ANGSTROM } from '../engine/src/units.js';

function refuseUnit(quantity, kind) {
  throw new Error(`${JSON.stringify(quantity)} is not ${kind} the page can read`);
}

// Applies `convert` to an amount, which is a number, a list of numbers or a list of lists.
function converted(amount, convert) {
  if (Array.isArray(amount)) return amount.map((part) => converted(part, convert));
  return convert(amount);
}

// A length, a position or a list of positions, in bohr.
export function inBohr(length) {
  if (length?.unit === 'bohr') return length.amount;
  if (length?.unit === 'A') return converted(length.amount, (angstrom) => angstrom / BOHR_ANGSTROM);
  return refuseUnit(length, 'a length');
}

export function inFemtoseconds(time) {
  if (time?.unit === 'fs') return time.amount;
  if (time?.unit === 'ps') return time.amount * 1000;
  return refuseUnit(time, 'a time');
}

export function inKelvin(temperature) {
  if (temperature?.unit === 'K') return temperature.amount;
  return refuseUnit(temperature, 'a temperature');
}

// The engine answers the energy of the world in hartree, and frames have it so.
export function inHartree(energy) {
  if (energy?.unit === 'Eh') return energy.amount;
  return refuseUnit(energy, 'an energy in hartree');
}

export function inRadians(angle) {
  if (angle?.unit === 'rad') return angle.amount;
  if (angle?.unit === 'deg') return angle.amount * Math.PI / 180;
  return refuseUnit(angle, 'an angle');
}

// The page's numbers as the engine reads them. Lists are copied into plain ones, so that a
// typed array is written as a list and not as an object.
const plain = (amount) => (typeof amount === 'number' ? amount : Array.from(amount, plain));
export const bohr = (amount) => ({ unit: 'bohr', amount: plain(amount) });
export const femtoseconds = (amount) => ({ unit: 'fs', amount });
export const kelvin = (amount) => ({ unit: 'K', amount });
export const radians = (amount) => ({ unit: 'rad', amount });
