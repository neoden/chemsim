// A world shared as a link. Everything is in the link itself, after the "#" of the address:
// a browser sends that part to no server, so nothing is uploaded and nothing is stored
// anywhere but in the link.
//
// What a link holds is a scenario of the engine, the same document a saved experiment goes
// out as in a file (saved.js): written as JSON, packed (deflate) and spelled in the letters
// an address may have (base64url).
//
//   https://…/index.html#s=<the packed scenario>
//
// The person chooses how much the link carries:
//   'view'        the atoms where they stand on the screen, to a ten-thousandth of an
//                 angstrom, and nothing of how they move: whoever opens it gets a new world
//                 at time zero with thermal velocities of its own
//   'moment'      the world exactly as it is now, with its velocities: it goes on from
//                 here, and how it got here is left out. Whoever opens it computes the
//                 electrons afresh, so the run from here is the same for everyone who
//                 opens the link, and is the run of the world it was shared from to the
//                 accuracy of the calculation, not to the last digit
//   'experiment'  how the world was set up and everything done in it since, with the
//                 notes: its run goes the same way again
//
// The page's own part of the scenario (`meta.page`, saved.js) says which of them it is
// (`shared`) and how the world was looked at when it was shared (`view`).
//
// No DOM: this works in Node as well.
import { BOHR_ANGSTROM } from '../engine/src/units.js';
import { SCENARIO_FORMAT, pagePartOf, withPagePart } from './saved.js';

export const SHARED_KINDS = ['view', 'moment', 'experiment'];

// What the part of an address after "#" begins with when it is a shared world.
const MARK = 's=';

// A link that unpacks to more than this is not read, bytes: no world of the page comes
// near it, and a short link can be made to unpack to any size.
const LARGEST_UNPACKED = 8 * 1024 * 1024;

// The positions of a 'view' are written in angstrom with this many digits after the point.
const DIGITS_OF_A_VIEW = 4;

const DAMAGED = 'The link is damaged: it may have been cut short where it was copied or sent.';

// ---- packing

// Sends bytes through a stream that packs or unpacks them. atMost: more than this many
// bytes coming out is an error.
async function through(stream, bytes, atMost = Infinity) {
  const writer = stream.writable.getWriter();
  // (what goes wrong while writing is told by the reading end as well)
  writer.write(bytes).catch(() => {});
  writer.close().catch(() => {});
  const reader = stream.readable.getReader();
  const chunks = [];
  let length = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    length += value.length;
    if (length > atMost) {
      await reader.cancel();
      throw new Error('too large');
    }
    chunks.push(value);
  }
  const whole = new Uint8Array(length);
  let place = 0;
  for (const chunk of chunks) {
    whole.set(chunk, place);
    place += chunk.length;
  }
  return whole;
}

function base64urlOf(bytes) {
  let binary = '';
  for (const byte of bytes) {
    binary += String.fromCharCode(byte);
  }
  return btoa(binary).replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '');
}

function bytesOfBase64url(text) {
  const binary = atob(text.replaceAll('-', '+').replaceAll('_', '/'));
  return Uint8Array.from(binary, (letter) => letter.charCodeAt(0));
}

// A text packed into the letters an address may have.
export async function packed(text) {
  const bytes = new TextEncoder().encode(text);
  return base64urlOf(await through(new CompressionStream('deflate-raw'), bytes));
}

// The text that was packed. Throws if these letters are no packed text.
export async function unpacked(letters) {
  if (!/^[A-Za-z0-9_-]+$/.test(letters)) throw new Error('not base64url');
  const bytes = bytesOfBase64url(letters);
  const whole = await through(new DecompressionStream('deflate-raw'), bytes, LARGEST_UNPACKED);
  return new TextDecoder('utf-8', { fatal: true }).decode(whole);
}

// ---- the link

// The link that holds a scenario. page: the address of the page; what it has after "?" and
// "#" is left out.
export async function linkOf(page, scenario) {
  const address = new URL(page);
  address.search = '';
  address.hash = '';
  return `${address.href}#${MARK}${await packed(JSON.stringify(scenario))}`;
}

// The scenario a link holds. fragment: the part of the address from "#" on.
// Answers null for an address that shares nothing. Throws an Error with words for the
// person if it shares what cannot be read.
export async function scenarioOfFragment(fragment) {
  const written = fragment.startsWith('#') ? fragment.slice(1) : fragment;
  if (!written.startsWith(MARK)) return null;
  let scenario = null;
  try {
    scenario = JSON.parse(await unpacked(written.slice(MARK.length)));
  } catch {
    throw new Error(DAMAGED);
  }
  const isScenario = Boolean(scenario) && typeof scenario === 'object' && scenario.format === SCENARIO_FORMAT;
  if (!isScenario) {
    throw new Error(`The link does not hold a scenario of the engine: its "format" is not "${SCENARIO_FORMAT}".`);
  }
  const part = pagePartOf(scenario);
  const hasName = typeof part.name === 'string' && part.name.trim() !== '';
  if (hasName) return scenario;
  return withPagePart(scenario, { ...part, name: 'Shared world' });
}

// Which of the three a shared scenario is, or null for a scenario that does not say.
export function sharedKindOf(scenario) {
  const kind = pagePartOf(scenario).shared;
  return SHARED_KINDS.includes(kind) ? kind : null;
}

// How long a link is, as the page says it: "840", "3.2k".
export function lengthSaid(letters) {
  if (letters < 1000) return String(letters);
  return `${(letters / 1000).toFixed(1)}k`;
}

// ---- a 'view'

function roundedAngstrom(bohr) {
  const scale = 10 ** DIGITS_OF_A_VIEW;
  // (+ 0: a minus zero is written "-0")
  return Math.round(bohr * BOHR_ANGSTROM * scale) / scale + 0;
}

// The scenario of a 'view': a world built of these atoms where they stand, at rest, and
// given thermal velocities from a seed, as the page gives them to every world it begins.
//   model        how the world is computed, as the engine writes a model
//   atoms        [{ id, element, position }], position in bohr, in the world's coordinates
//   charge, unpaired   of the whole world
//   temperature  of the thermal velocities, K
//   seed         of the stream they are drawn from
export function scenarioOfView({ model, atoms, charge, unpaired, temperature, seed }) {
  const positions = atoms.map((atom) => atom.position.map(roundedAngstrom));
  const build = {
    action: 'add_atoms',
    atoms: atoms.map((atom) => ({ id: atom.id, element: atom.element })),
    positions: { unit: 'A', amount: positions },
    world_charge: charge,
    world_unpaired: unpaired,
  };
  const warm = {
    action: 'thermalize',
    temperature: { unit: 'K', amount: temperature },
    seed,
  };
  return { format: SCENARIO_FORMAT, model, setup: [build, warm] };
}

// ---- how the world was looked at

const isNumber = (value) => typeof value === 'number' && Number.isFinite(value);
const isId = (value) => typeof value === 'string' && value.length > 0 && value.length <= 16;

// The selection a link names, or null for anything that is no selection (selection.js).
function selectionRead(written) {
  if (!written || typeof written !== 'object') return null;
  if (isId(written.pieceOf)) return { pieceOf: written.pieceOf };
  const atoms = written.atoms;
  const areAtoms = Array.isArray(atoms) && (atoms.length === 1 || atoms.length === 2) && atoms.every(isId);
  return areAtoms ? { atoms: [...atoms] } : null;
}

// The view a link came with, as a note keeps a view (main.js, viewRemembered): every field
// of it, each taken from the link where the link has it right and from `otherwise` (the
// view of the page now) where it does not. A link is written by anyone: nothing of it goes
// into the view unread. Answers null for a link with no view.
export function viewRead(written, otherwise) {
  if (!written || typeof written !== 'object') return null;
  const flag = (name) => (typeof written[name] === 'boolean' ? written[name] : otherwise[name]);
  const oneOf = (name, allowed) => (allowed.includes(written[name]) ? written[name] : otherwise[name]);
  const camera = written.camera ?? {};
  const cut = written.cut ?? {};
  const levelIsRight = Number.isInteger(written.orbital) && written.orbital >= 0;
  const voltsAreRight = isNumber(written.equiVolts) && written.equiVolts >= 0.1 && written.equiVolts <= 10;
  return {
    camera: {
      yaw: isNumber(camera.yaw) ? camera.yaw : otherwise.camera.yaw,
      pitch: isNumber(camera.pitch) ? camera.pitch : otherwise.camera.pitch,
      distance: isNumber(camera.distance) && camera.distance > 0 ? camera.distance : otherwise.camera.distance,
    },
    cut: {
      on: typeof cut.on === 'boolean' ? cut.on : otherwise.cut.on,
      depth: isNumber(cut.depth) ? cut.depth : otherwise.cut.depth,
      field: ['psi', 'rho'].includes(cut.field) ? cut.field : otherwise.cut.field,
    },
    selection: selectionRead(written.selection),
    orbital: levelIsRight ? written.orbital : otherwise.orbital,
    mode: oneOf('mode', ['orbital', 'esp', 'equi', 'none']),
    body: flag('body'),
    names: flag('names'),
    charges: flag('charges'),
    skeleton: flag('skeleton'),
    wallRing: flag('wallRing'),
    equiVolts: voltsAreRight ? written.equiVolts : otherwise.equiVolts,
    espRange: oneOf('espRange', ['fixed', 'own']),
  };
}
