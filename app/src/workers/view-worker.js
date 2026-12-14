// The picture of a run: the orbitals at the positions the dynamics has reached, computed in a
// thread of its own, so that the run never spends time on what is drawn.
//
// The dynamics worker sends its frames here through a port: { meta, request }, where meta is
// the frame for the page (time, energies, world positions, running, ...) and request the
// calculation of the orbitals at those positions (null for frames with nothing to draw: an
// error). This worker posts the frames to the page in the order they came, each with
// `result`: the orbitals, or null if they could not be computed. While it computes, the
// frames that arrive pile up and only the newest is drawn: the picture skips frames when the
// orbitals take longer than the steps, the run does not wait for it.
import { createXtbEngine } from '../../engine/src/xtb.js';

const calculator = fetch(new URL('../../engine/xtb_wasm.wasm', import.meta.url))
  .then((r) => { if (!r.ok) throw new Error(`xtb_wasm.wasm: HTTP ${r.status}`); return r.arrayBuffer(); })
  .then(createXtbEngine);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let pending = null, draining = false;

// a frame that carries what the page must not miss (the atoms left out of the run, a new set
// of atoms) hands it on to a newer frame that replaces it
const MUST = ['kept', 'charge', 'unpaired'];
function take(msg) {
  if (!msg.request) { pending = null; postMessage(msg.meta); return; } // nothing to compute; older frames are stale now
  if (pending?.meta.kept && !msg.meta.kept && pending.meta.session === msg.meta.session) for (const k of MUST) msg.meta[k] = pending.meta[k];
  // so does one that carries a new set of atoms (an agent's add or remove)
  if (pending?.meta.scene && !msg.meta.scene && pending.meta.session === msg.meta.session) msg.meta.scene = pending.meta.scene;
  pending = msg;
  drain();
}

async function drain() {
  if (draining) return;
  draining = true;
  while (pending) {
    const { meta, request } = pending;
    pending = null;
    let result;
    try {
      const r = (await calculator).compute(request);
      result = r.ok ? r : null;
    } catch {
      result = null;
    }
    postMessage({ ...meta, result });
    await sleep(0); // lets the frames that came meanwhile replace `pending`
  }
  draining = false;
}

onmessage = (e) => {
  if (e.data.type === 'port') e.data.port.onmessage = (m) => take(m.data);
};
