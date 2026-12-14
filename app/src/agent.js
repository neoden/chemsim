// The page's API for agents, and what the person sees of them.
// An agent that can run JavaScript in this page (Claude in Chrome, chrome-devtools-mcp,
// Playwright, ...) works with the world through window.chemsim: the requests of the session
// protocol (engine/docs/session.md), answered with JSON. The world is the run of the page:
// a molecule at rest is a run that is paused, started when an agent first asks. What an
// agent does is an action at the next boundary, journalled as 'ai', and the page shows it.
import { cameraBasis } from './render/fog.js';
import { composition } from './scene.js';
import { fromSMILES } from './smiles.js';
import { findCompound } from './pubchem.js';
import { BOHR_ANGSTROM, NUMBERS, VALENCE } from '../engine/src/units.js';

const AGENT_HELP = `chemsim: quantum molecular dynamics (GFN2-xTB) running in this page. You act on the same world the person sees.
Every function is async and resolves with JSON; a failure is { error } (and the world is unchanged).
Ask in bulk: observe and intervene take lists, and batch() makes a whole experiment one call.
The person watches, and chooses how (status() tells you):
- pace "slow" or "normal": your actions are shown one by one as movements with a pause after each, and your runs go at
  most 5 or 20 fs/s, so that they can follow; "fast": as quickly as you ask. The physics is the same.
- ask_first: true: whatever changes the world (intervene, run, step, batch) waits for them to allow it. Name your batches
  (batch(requests, { name })): they see the name and the steps, and allow it whole, go step by step, or refuse.
  Refused: { error, refused: true }. Say in the conversation what you propose and why before you ask.
A request that has not finished within wait_s (25 s by default) answers { awaiting_approval } or { still_running };
call wait() for its answer. One such request at a time.

  status()                       what is in the world: atom ids, fragments, composition, model, time, running
  observe(query | [queries])     answers at one boundary, e.g. ["distance","N1","B1"], ["interaction","nh3","bh3"],
                                 ["composition"], ["bonds"], ["contacts"], ["charges","all"], ["energy"], ["temperature"],
                                 ["angle",p,vertex,p], ["axis","nh3.lp","B1"], ["collision","nh3","bh3"], ["near","B1",3]
  intervene(action | [actions], { wait_s? })
                                 e.g. { op:"place", what:"bh3", at:{ from:"N1", along:"nh3.lp", distance_A:3 } }
                                 { op:"orient", what:"nh3", axis:"nh3.lp", toward:"B1" }
                                 { op:"push", what:"nh3", toward:"bh3", energy_kcal_mol:10, impact_A:0 }
                                 { op:"thermalize", temperature_K:300, seed:1 }
                                 { op:"set", thermostat:{ temperature_K:600 } }   { op:"set", wall:null }
                                 { op:"add", molecule:{ smiles:"CC(=O)O" } }   { op:"add", molecule:{ pubchem:"aspirin" } } (or a CID)
                                 { op:"add", molecule:"h2o" }   a key of the page's small library (molecules())
                                 { op:"add", molecule:{ atoms:[{ element, position_A }], charge?, unpaired? } }
                                 SMILES and PubChem molecules are relaxed with the engine first (relax:false to skip; name: to
                                 name it); optional: center_A (default: beside what is there, along +x), as (the fragment's
                                 name), ids, world_charge, world_unpaired
                                 { op:"remove", what:"h2o" }   world_charge and world_unpaired default to what is left
  run({ for_fs?, until_event?, speed?, wait_s? })
                                 runs the dynamics; with for_fs or until_event (a type: "bond-formed", "bond-broken",
                                 "composition", or { type, atoms }) it answers when the run stops, with the events of the
                                 way; without them, at once. speed: fs of simulation per second, 0 = as fast as it can
  wait({ wait_s? })              the answer of a request that has not finished, or waits for a run that is going
  pause()   step(n?, { wait_s? }) the clock
  events(since?)                 what the engine noticed: bonds formed and broken, compositions; next: the index to ask from
  journal()                      everything done to the world, by whom (user, ai, auto), as a scenario
  save_world()                   the world as a scenario: hand it on, or start from it again
  build(molecule)                a molecule as add would put it in, without adding it: formula, atoms, where it came from
  molecules()                    the page's small library: keys to add by

The person's camera (if they let you: view().agent_may_move). It is their view, not the world: nothing goes into the
journal, and whatever they do with it wins (view().moved_by_person). Say what to show, the page moves there by itself:
  look({ at?, along?, side?, from?, fit?, distance_A?, yaw_deg?, pitch_deg?, follow? })
                                 at: a point to look at ("N1", "mid N1 B1", "nh3", { position_A }); it is followed while the run
                                 goes unless follow:false. From where: along an axis ("nh3.lp": look along it), side (an axis or
                                 ["N1","B1"]: look across it), from a point, or yaw_deg/pitch_deg. fit: atoms that must be in the
                                 frame (sets the distance), or distance_A. What is not given stays. Answers when it has arrived.
                                 e.g. look({ at:"mid N1 B1", side:["N1","B1"], fit:["nh3","bh3"] })
  view()                         where it looks from, at what, how much is visible
  release()                      lets the camera go back to the middle of the scene
  batch([requests], { name?, keep_going?, wait_s? })
                                 several of the above in one call, in order, each seeing what the ones before did:
                                 [{ do:"intervene", action }, { do:"run", for_fs:200 }, { do:"observe", queries:[...] }]
                                 answers in the same order; the first failure ends the batch unless keep_going

Atoms are named by id (element + number: N1, B1, H3), fragments by the molecule they came as. Selectors: "N1", "nh3",
"H from nh3", "H bonded to N1", "nearest H to B1", "piece of N1", "all"; points: a selector (its centroid), "mid A B";
axes: "frag.lp" (lone pair), "frag.normal", { from, to }. Units are in the field names (_A, _fs, _K, _kcal_mol, _Eh).
The format: https://github.com/neoden/chemsim/blob/master/engine/docs/scenario-format.md`;

// actions, questions and answers in words
const said = (x) => (typeof x === 'string' ? x : Array.isArray(x) ? x.map(said).join(', ')
  : x?.from !== undefined && x?.to !== undefined ? `${said(x.from)}→${said(x.to)}`
  : x?.position_A ? `(${x.position_A.map((v) => (+v).toFixed(1)).join(', ')}) Å` : JSON.stringify(x));
function describe(a) {
  switch (a?.op) {
    case 'orient': return `turn ${said(a.what)} so that ${said(a.axis)} points at ${said(a.toward)}`;
    case 'place': {
      const t = a.at ?? {};
      return t.distance_A !== undefined ? `move ${said(a.what)}: ${said(a.anchor ?? a.what)} ${t.distance_A} Å from ${said(t.from)}${t.along ? ` along ${said(t.along)}` : ''}` : `move ${said(a.what)} to ${said(t)}`;
    }
    case 'push': return `push ${said(a.what)} at ${said(a.toward)} with ${a.energy_kcal_mol} kcal/mol${a.impact_A ? `, ${a.impact_A} Å off centre` : ', head on'}`;
    case 'thermalize': return `thermal velocities for ${a.what ? said(a.what) : 'all atoms'}, ${a.temperature_K} K`;
    case 'shake': return `shake ${said(a.what)} at ${a.temperature_K} K for ${a.fs} fs`;
    case 'set': return 'set ' + Object.entries(a).filter(([k]) => k !== 'op').map(([k, v]) => (
      k === 'thermostat' ? (v === null ? 'thermostat off' : `thermostat${v.temperature_K !== undefined ? ` ${v.temperature_K} K` : ''}`)
        : k === 'wall' ? (v === null ? 'wall off' : 'wall') : `${k} ${typeof v === 'object' ? JSON.stringify(v) : v}`)).join(', ');
    case 'mark': return `mark “${a.name}”`;
    case 'add': {
      const mo = a.molecule, name = typeof mo === 'string' ? mo : mo?.name ?? (mo?.smiles ? `${mo.smiles} (SMILES)` : mo?.pubchem !== undefined ? `${mo.pubchem} from PubChem` : `${mo?.atoms?.length ?? '?'} atoms`);
      return `add ${name}${a.as && a.as !== name ? ` as ${a.as}` : ''}${a.center_A ? ` at ${said({ position_A: a.center_A })}` : ''}`;
    }
    case 'remove': return `remove ${said(a.what)}`;
    default: return String(a?.op ?? 'an action without op');
  }
}
const UNIT = { distance: ' Å', angle: '°', dihedral: '°', axis: '°', temperature: ' K' };
const round = (v) => (Math.abs(v) >= 100 ? v.toFixed(0) : Math.abs(v) >= 1 ? v.toFixed(2) : v.toPrecision(2));
function answerOf(q, r) {
  if (r.error) return `error: ${r.error}`;
  const v = r.answer;
  if (typeof v === 'number') return round(v) + (UNIT[q[0]] ?? '');
  if (typeof v === 'string') return v;
  if (typeof v === 'boolean') return v ? 'yes' : 'no';
  if (Array.isArray(v)) return `${v.length} found`;
  if (v && typeof v === 'object') {
    if (v.energy_kcal_mol !== undefined) return `${round(v.energy_kcal_mol)} kcal/mol`;
    if (v.bonded !== undefined) return v.bonded ? 'bonded' : 'not bonded';
    const k = Object.keys(v).find((x) => typeof v[x] === 'number');
    return k ? `${k} ${round(v[k])}` : '…';
  }
  return '—';
}
const asked = (q) => (Array.isArray(q) ? `${q[0]} ${q.slice(1).map(said).join(' ')}`.trim() : said(q));
function eventSaid(e) {
  const pair = e.atoms ? ` ${e.atoms.join('–')}` : '';
  return e.type === 'bond-formed' ? `bond${pair} forms` : e.type === 'bond-broken' ? `bond${pair} breaks` : e.type === 'composition' ? 'the composition changes' : e.type;
}
function happened(e) {
  const pair = e.atoms?.join('–'), when = `at ${round(e.at.time_fs)} fs`;
  return e.type === 'bond-formed' ? `bond ${pair} formed ${when}` : e.type === 'bond-broken' ? `bond ${pair} broke ${when}`
    : e.type === 'composition' ? `now ${e.to} (${when})` : e.type === 'engine-failed' ? `the calculation failed ${when}` : `${e.type} ${when}`;
}
const eventsOf = (until) => (until === undefined ? undefined : (Array.isArray(until) ? until : [until]).map((e) => (typeof e === 'string' ? { type: e } : e)));
function runSaid({ for_fs, until_event } = {}) {
  const events = eventsOf(until_event);
  return `run${events ? ` until ${events.map(eventSaid).join(' or ')}` : ''}${for_fs !== undefined ? `${events ? ', at most' : ' for'} ${for_fs} fs` : ''}`;
}


// page: what the agent works through. ready (the first scene is computed), state (the world as
// the page has it), view (the page's view, view.js), engine (the client of the workers),
// canvas, edit (the editor), mdStart, mdCommand, refreshMd (the run and its controls),
// redraw() (the picture has to be drawn again), library() (the molecules the page has),
// pretty(formula) (a composition as people write it).
// Returns api (window.chemsim), and what the page tells the agent or asks of it: wake(frame)
// after every frame of the run (null when the run ends), releaseCamera(now), personTook() when
// the person turns or zooms, cameraTick(time) every animation frame (true if the camera moved),
// atomsRenumbered() when the atoms of the scene are numbered anew.
export function createAgent(page) {
  const { state, view, engine, canvas, edit, ready, mdStart, mdCommand, refreshMd, redraw, pretty } = page;
  const $ = (id) => document.getElementById(id);


  const waiters = new Set(); // (frame or null when the run ends) → true when done waiting
  const wake = (f) => { for (const w of [...waiters]) if (w(f)) waiters.delete(w); };
  // a frame of the session that answers the clock command `seq` or a later one, and stands still
  function settled(session, seq, ms) {
    return new Promise((resolve) => {
      const timer = setTimeout(() => { waiters.delete(check); resolve({ timeout: true }); }, ms);
      const check = (f) => {
        const done = !f ? { error: 'the run was reset or the scene changed' }
          : f.session === session && (f.error ? { error: f.error } : f.seq >= seq && !f.running ? { frame: f } : null);
        if (done) clearTimeout(timer), resolve(done);
        return !!done;
      };
      waiters.add(check);
    });
  }
  // the run an agent works with: the page's, started (paused) if there is none
  async function agentRun() {
    await ready;
    if (edit.active) return { error: 'the molecule editor is open; the person has to finish editing first' };
    if (!state.result) return { error: 'the scene has not been computed (see the status line of the page)' };
    if (!state.md) { mdStart(); refreshMd(); }
    return { session: state.md.session };
  }
  const asList = (x) => (Array.isArray(x) && (Array.isArray(x[0]) || x.length === 0) ? x : [x]);
  const ask = async (what, data = {}) => {
    const r = await agentRun();
    return r.error ? r : engine.api(what, { session: r.session, ...data });
  };
  // the model an agent may have changed, into the page's settings and controls
  function takeWorld({ model, charge, unpaired, scene_changed }) {
    const st = state.settings, md = state.md, d = model.dynamics, t = d.thermostat;
    st.dt = d.dt_fs;
    st.thermostat = !!t;
    if (t) { st.temperature = t.temperature_K; st.tau = t.tau_fs; }
    st.etemp = model.engine.electronic_temperature_K;
    st.wall = !!model.wall;
    if (model.wall && md) { md.wallRadius = model.wall.radius_bohr; md.wallCenter = [...model.wall.center_bohr]; md.extent = Math.max(md.extent, md.wallRadius + 1); }
    // a new set of atoms comes with its frame (applyScene), with its charge and spin
    if (scene_changed) { refreshMd(); redraw(); return; }
    state.unpaired = unpaired;
    const m = state.molecule;
    if (charge !== m.charge) state.molecule = { ...m, charge, electrons: m.electrons + m.charge - charge };
    refreshMd();
    redraw();
  }
  // ---- what the person sees of an agent, and what they allow it
  // A caption over the scene while it acts, a feed of its steps, a pace, and approval. At the
  // slow and normal paces every action is shown as a movement with a pause after it, and the
  // agent's runs go at most `speed`; fast, everything goes as quickly as the agent asks. With
  // "ask first", whatever changes the world waits for the person: a card over the scene says
  // what the agent proposes, and they allow it, refuse it, or go through a batch step by step.
  const PACES = {
    slow: { glide_ms: 1500, hold_ms: 1200, found_ms: 3000, speed: 5 },
    normal: { glide_ms: 700, hold_ms: 600, found_ms: 1500, speed: 20 },
    fast: null,
  };
  let agentPace = 'normal', askFirst = false, captionToken = 0;
  const pace = () => PACES[agentPace];
  function agentSeen() {
    $('agent-title').hidden = $('agent-panel').hidden = false;
    for (const b of $('agent-pace').children) b.setAttribute('aria-pressed', String(b.dataset.v === agentPace));
    $('agent-ask-first').checked = askFirst;
  }
  for (const b of $('agent-pace').children) b.addEventListener('click', () => { agentPace = b.dataset.v; agentSeen(); });
  $('agent-ask-first').addEventListener('change', (e) => { askFirst = e.target.checked; });
  function feed(text, kind = '') {
    agentSeen();
    const li = document.createElement('li'), list = $('agent-feed');
    li.textContent = text;
    if (kind) li.className = kind;
    list.append(li);
    while (list.children.length > 60) list.firstElementChild.remove();
    list.scrollTop = list.scrollHeight;
  }
  // the caption says what the agent is doing; it goes away `ms` after the last one
  function caption(text, ms = 2500) {
    const el = $('agent-caption'), token = ++captionToken;
    el.textContent = `Agent: ${text}`;
    el.hidden = false;
    setTimeout(() => { if (captionToken === token) el.hidden = true; }, ms);
  }
  const pauseFor = (key) => (pace() ? new Promise((r) => setTimeout(r, pace()[key])) : null);

  // ---- the requests themselves
  // the clock: run, pause and step through the page's own controls, then wait for the run to
  // stand; cmd null only waits for a run that is going
  async function clock(cmd, data, ms) {
    const r = await agentRun();
    if (r.error) return r;
    const before = await engine.api('status', { session: r.session });
    if (before.error) return before;
    if (cmd) mdCommand(cmd, data);
    if (cmd === 'run' && !data.stop) return { ...(await engine.api('status', { session: r.session })) };
    const w = !cmd && !state.md.running ? {} : await settled(r.session, state.md.seq, ms);
    if (w.error) return w;
    const after = await engine.api('status', { session: r.session });
    if (after.error) return after;
    const ev = await engine.api('events', { session: r.session, since: before.events });
    return { ...(w.timeout ? { still_running: true } : {}), ...(w.frame?.stopped ? { stopped: w.frame.stopped } : {}), events_on_the_way: ev.events ?? [], ...after };
  }
  // what a run or a step came to, in the feed; at a watching pace, a pause on what was found
  async function told(r, what) {
    if (r.error) { feed(`${what}: ${r.error}`, 'error'); return r; }
    for (const e of r.events_on_the_way ?? []) if (e.type !== 'composition' || !r.events_on_the_way.some((x) => x.type.startsWith('bond'))) feed(happened(e), 'found');
    const t = `${round(r.at.time_fs)} fs`;
    if (r.still_running) feed(`still running at ${t}`);
    else if (r.stopped?.why === 'event') { caption(happened(r.stopped.event), (pace()?.found_ms ?? 1500) + 1000); await pauseFor('found_ms'); }
    else feed(`stopped at ${t}${r.events_on_the_way?.length ? '' : ', nothing happened'}`);
    return r;
  }
  // ---- molecules an agent asks for: by a key of the library, from SMILES, from PubChem
  // What goes to the engine is the molecule itself (atoms with positions). A molecule built from
  // SMILES (a rough geometry) or taken from PubChem (a force-field one) is first relaxed with
  // the engine, so that it enters the world at rest at its own minimum. Built molecules are kept
  // for the page's lifetime, not under "My molecules".
  const built = new Map();
  const MOLECULE_FORMS = 'a key of the library (molecules()), { smiles: "CCO" }, { pubchem: "aspirin" or a CID }, or { atoms: [{ element, position_A }], charge?, unpaired? }';
  const electronCount = (elements, charge) => elements.reduce((e, el) => e + VALENCE[NUMBERS[el]], 0) - charge;
  async function buildMolecule(spec) {
    if (typeof spec === 'string') {
      const m = page.library().find((x) => x.key === spec);
      if (!m) throw new Error(`no molecule "${spec}" in the library; a molecule is ${MOLECULE_FORMS}`);
      return { name: m.key, atoms: m.elements.map((element, i) => ({ element, position_A: [0, 1, 2].map((k) => m.xyz[3 * i + k]) })), charge: m.charge || 0, ...(m.unpaired !== undefined ? { unpaired: m.unpaired } : {}), source: 'library' };
    }
    if (Array.isArray(spec?.atoms)) return spec;
    const smiles = typeof spec?.smiles === 'string' ? spec.smiles.trim() : null, query = spec?.pubchem !== undefined ? String(spec.pubchem).trim() : null;
    if (!smiles && !query) throw new Error(`a molecule is ${MOLECULE_FORMS}`);
    const key = `${smiles ? `smiles:${smiles}` : `pubchem:${query.toLowerCase()}`}|${spec.relax === false ? 'raw' : 'relaxed'}`;
    if (built.has(key)) return { ...built.get(key), ...(spec.name ? { name: spec.name } : {}) };
    let m, name, source;
    if (smiles) { m = fromSMILES(smiles); name = smiles; source = { smiles }; }
    else {
      feed(`asking PubChem for ${query}`);
      const found = await findCompound(query);
      m = found.molecule ?? (found.smiles ? fromSMILES(found.smiles) : null);
      if (!m) throw new Error(`PubChem has ${found.name}, but no structure for it`);
      name = found.name; source = { pubchem_cid: found.cid, name: found.name, smiles: found.smiles, geometry: found.molecule ? 'PubChem 3D' : 'built from its SMILES' };
    }
    const numbers = m.elements.map((el) => NUMBERS[el]), charge = m.charge || 0, unpaired = spec.unpaired ?? electronCount(m.elements, charge) % 2;
    let positions = Array.from(m.positions), relaxed = null;
    if (spec.relax !== false) {
      if (pace()) caption(`relaxing ${name} (${m.elements.length} atoms)`, 4000);
      const r = await engine.api('relax_molecule', { numbers, positions, charge, unpaired });
      if (r.error) throw new Error(r.error);
      positions = r.positions;
      relaxed = { converged: r.converged, steps: r.steps, energy_Eh: r.energy_Eh };
    }
    const mol = {
      name, charge, unpaired, source, relaxed,
      atoms: m.elements.map((element, i) => ({ element, position_A: [0, 1, 2].map((k) => positions[3 * i + k] * BOHR_ANGSTROM) })),
    };
    built.set(key, mol);
    return { ...mol, ...(spec.name ? { name: spec.name } : {}) };
  }
  // an add with its molecule built: the engine takes the atoms, the rest stays for the answer
  async function materialized(a) {
    if (a?.op !== 'add' || a.molecule === undefined) return { action: a };
    const { source, relaxed, ...molecule } = await buildMolecule(a.molecule);
    return { action: { ...a, molecule }, built: { name: molecule.name, atoms: molecule.atoms.length, charge: molecule.charge, source, ...(relaxed ? { relaxed } : {}) } };
  }
  const LONG = 600; // s: how long a request waits for a run inside an operation, which has its own wait_s
  const raw = {
    // at a watching pace the actions go one at a time: a caption, the movement, a pause
    async intervene(list) {
      const made = [];
      try {
        for (const a of list) made.push(await materialized(a));
      } catch (e) {
        const error = String(e?.message ?? e);
        feed(`could not build the molecule: ${error}`, 'error');
        return { results: [{ error }], applied: 0, error };
      }
      list = made.map((m) => m.action);
      const builtOf = new Map(made.map((m) => [m.action, m.built]));
      const parts = pace() ? list.map((a) => [a]) : [list], out = { results: [], applied: 0 };
      for (const part of parts) {
        for (const a of part) { feed(describe(a), 'act'); if (pace()) caption(describe(a)); }
        const r = await ask('intervene', { actions: part, glide_ms: pace()?.glide_ms ?? 0 });
        if (r.world) takeWorld(r.world);
        out.results.push(...(r.results ?? []).map((x, k) => (builtOf.get(part[k]) ? { built: builtOf.get(part[k]), ...x } : x)));
        out.applied += r.applied ?? 0;
        if (r.error) { feed(`refused by the engine: ${r.error}`, 'error'); out.error = r.error; break; }
        await pauseFor('hold_ms');
      }
      return out;
    },
    async run({ for_fs, until_event, speed, wait_s = LONG } = {}) {
      let v = speed !== undefined ? Math.max(0, +speed) : state.settings.speed;
      if (pace() && (v === 0 || v > pace().speed)) v = pace().speed;
      if (v !== state.settings.speed) { state.settings.speed = v; refreshMd(); if (state.md) engine.md('set', { session: state.md.session, speed: v }); }
      const events = eventsOf(until_event);
      const stop = for_fs !== undefined || events ? { ...(for_fs !== undefined ? { for_fs: +for_fs } : {}), ...(events ? { events } : {}) } : null;
      const what = runSaid({ for_fs, until_event });
      feed(`${what} (${v ? `${v} fs/s` : 'full speed'})`, 'act');
      caption(what, 4000);
      const r = await clock('run', stop ? { stop } : {}, wait_s * 1000);
      return stop ? told(r, what) : r;
    },
    async step(n = 1) { feed(`step ${n}`, 'act'); return told(await clock('step', { n: Math.max(1, n | 0) }, LONG * 1000), 'step'); },
  };
  // ---- the camera, for an agent: where the person's view looks, and from where
  // The agent says what it wants to show in the terms of the world (look at the middle of N1–B1,
  // from the side of the bond, with both molecules in the frame) and the page does the rest
  // here: one request, then the movement and the following of moving atoms run in the page by
  // themselves, so that nothing depends on how quickly the agent's messages travel. The camera
  // is the person's: they let the agent move it or not, and whatever they do with it wins.
  // Nothing of this is an action on the world or goes into the journal.
  const cam = { focus: null, anim: null, version: 0, personMoved: false };
  let agentCamera = true;
  $('agent-camera').addEventListener('change', (e) => { agentCamera = e.target.checked; });
  $('agent-release').addEventListener('click', () => releaseCamera());
  const unitv = (v) => { const n = Math.hypot(...v); return v.map((x) => x / n); };
  const crossv = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  const dotv = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  // where the focus is now, in the view's coordinates: the middle of its groups' centroids (they
  // move with the run), or a fixed point of the world
  function focusPoint() {
    const f = cam.focus;
    if (!f) return [0, 0, 0];
    if (f.groups) {
      const p = state.molecule.positions, c = [0, 0, 0];
      for (const g of f.groups) for (let k = 0; k < 3; k++) c[k] += g.reduce((s, i) => s + p[3 * i + k], 0) / g.length / f.groups.length;
      return c;
    }
    return f.world.map((v, k) => v - (state.md?.origin[k] ?? 0));
  }
  function setFocus(focus) {
    cam.focus = focus;
    $('agent-focus').hidden = !focus;
    if (focus) $('agent-focus-what').textContent = focus.label;
  }
  // the person turned or zoomed: the agent's movement stops, the focus stays to turn about
  function personTook() {
    if (cam.anim) { cam.anim.done(); cam.anim = null; }
    cam.personMoved = true;
    cam.version++;
  }
  function releaseCamera(now = false) {
    setFocus(null);
    if (now) { view.camera.target = [0, 0, 0]; if (cam.anim) { cam.anim.done(); cam.anim = null; } }
    cam.version++;
    redraw();
  }
  // a unit vector turned from a to b by the fraction e, along the great circle
  function slerp(a, b, e, spare) {
    const d = Math.max(-1, Math.min(1, dotv(a, b))), w = Math.acos(d);
    if (w < 1e-6) return b;
    if (Math.PI - w < 1e-3) { const r = unitv(crossv(a, spare)), q = e * Math.PI; return a.map((v, k) => v * Math.cos(q) + crossv(r, a)[k] * Math.sin(q)); }
    const s = Math.sin(w);
    return a.map((v, k) => (Math.sin((1 - e) * w) * v + Math.sin(e * w) * b[k]) / s);
  }
  const axesOf = (fw, upHint) => {
    let rt = crossv(fw, upHint);
    if (Math.hypot(...rt) < 1e-6) rt = crossv(fw, Math.abs(fw[1]) < 0.9 ? [0, 1, 0] : [1, 0, 0]);
    rt = unitv(rt);
    return { fw, rt, up: crossv(rt, fw) };
  };
  // every animation frame: the agent's movement, and the view following its focus; true if the
  // picture changed
  function cameraTick(now) {
    const c = view.camera, a = cam.anim, want = focusPoint(), t = c.target ?? [0, 0, 0];
    let changed = false;
    if (a) {
      const k = a.ms ? Math.min(1, (now - a.t0) / a.ms) : 1, e = 0.5 - 0.5 * Math.cos(Math.PI * k);
      const fw = unitv(slerp(a.from.fw, a.to.fw, e, a.from.up)), up = unitv(slerp(a.from.up, a.to.up, e, a.from.fw));
      const axes = axesOf(fw, up);
      Object.assign(c, { axes, distance: a.from.distance * (a.to.distance / a.from.distance) ** e, yaw: Math.atan2(-fw[0], -fw[2]), pitch: Math.asin(Math.max(-1, Math.min(1, -fw[1]))) });
      c.target = a.from.target.map((v, j) => v + e * (want[j] - v));
      changed = true;
      if (k >= 1) { cam.anim = null; a.done(); }
    } else if (Math.hypot(want[0] - t[0], want[1] - t[1], want[2] - t[2]) > 1e-4) {
      c.target = t.map((v, j) => v + 0.15 * (want[j] - v)); // glides after what it follows
      changed = true;
    }
    return changed;
  }
  const BOHR_A = BOHR_ANGSTROM, DEG_ = 180 / Math.PI;
  function viewNow() {
    const c = view.camera, b = cameraBasis(c), t = c.target ?? [0, 0, 0], o = state.md?.origin ?? [0, 0, 0];
    return {
      yaw_deg: c.yaw * DEG_, pitch_deg: c.pitch * DEG_, distance_A: c.distance * BOHR_A,
      looking_at: { position_A: t.map((v, k) => (v + o[k]) * BOHR_A), following: cam.focus?.groups ? cam.focus.label : null, ...(cam.focus && !cam.focus.groups ? { fixed: cam.focus.label } : {}) },
      direction: b.fw, up: b.up, visible_height_A: 2 * c.distance / 2.3 * BOHR_A,
      agent_may_move: agentCamera, moved_by_person: cam.personMoved, version: cam.version,
    };
  }
  function lookSaid(o) {
    const parts = [];
    if (o.at !== undefined) parts.push(`at ${said(o.at)}`);
    if (o.along !== undefined) parts.push(`along ${said(o.along)}`);
    if (o.side !== undefined) parts.push(`from the side of ${said(o.side)}`);
    if (o.from !== undefined) parts.push(`from ${said(o.from)}`);
    if (o.fit !== undefined) parts.push(`with ${said(o.fit)} in the frame`);
    if (o.distance_A !== undefined) parts.push(`from ${o.distance_A} Å`);
    if (o.yaw_deg !== undefined || o.pitch_deg !== undefined) parts.push(`yaw ${o.yaw_deg ?? '·'}°, pitch ${o.pitch_deg ?? '·'}°`);
    return `look ${parts.join(', ') || 'as it is'}`;
  }
  // The whole movement from one request: where to look (at), from where (along an axis, from
  // the side of an axis or a pair of points, from a point, or yaw and pitch), how far (fit these
  // atoms, or distance_A), and whether to follow `at` as it moves (follow, default true). What is
  // not said stays as it is. Answers when the camera has arrived, with the view.
  async function look(o = {}) {
    if (!agentCamera) return { error: 'the person has not let the agent move the camera ("Agent may move the camera" is off)' };
    const r = await agentRun();
    if (r.error) return r;
    const loc = await engine.api('locate', { session: r.session, at: o.at, along: o.along, side: o.side, from: o.from, fit: o.fit });
    if (loc.error) return loc;
    const origin = state.md.origin, toView = (p) => p.map((v, k) => v - origin[k]);
    const label = o.at !== undefined ? said(o.at) : o.fit !== undefined ? said(o.fit) : null;
    if (loc.at) setFocus(o.follow !== false && loc.at.groups ? { groups: loc.at.groups, label } : { world: loc.at.point, label });
    else if (loc.fit && !cam.focus) setFocus(o.follow !== false ? { groups: [loc.fit], label } : null);
    const target = focusPoint(), cur = cameraBasis(view.camera);
    let fw = cur.fw;
    if (o.yaw_deg !== undefined || o.pitch_deg !== undefined) {
      const yaw = (o.yaw_deg ?? view.camera.yaw * DEG_) / DEG_, pitch = Math.max(-89.9, Math.min(89.9, o.pitch_deg ?? view.camera.pitch * DEG_)) / DEG_, cp = Math.cos(pitch);
      fw = [-Math.sin(yaw) * cp, -Math.sin(pitch), -Math.cos(yaw) * cp];
    }
    if (loc.along) { const d = loc.along.dir; fw = loc.along.twoSided && dotv(d, cur.fw) < 0 ? d.map((v) => -v) : d; }
    if (loc.from) { const f = toView(loc.from), d = target.map((v, k) => v - f[k]); if (Math.hypot(...d) > 1e-6) fw = unitv(d); }
    if (loc.side) {
      const d = loc.side.dir, p = fw.map((v, k) => v - d[k] * dotv(fw, d));
      fw = Math.hypot(...p) > 1e-3 ? unitv(p) : unitv(crossv(d, cur.up));
    }
    let distance = view.camera.distance;
    if (o.distance_A !== undefined) distance = Math.max(1, +o.distance_A / BOHR_A);
    else if (loc.fit?.length) {
      // the farthest of them from the point looked at, with room for its cloud, inside 80 % of
      // the shorter side of the picture
      const p = state.molecule.positions, aspect = Math.min(1, canvas.clientWidth / Math.max(1, canvas.clientHeight));
      let R = 0;
      for (const i of loc.fit) R = Math.max(R, Math.hypot(p[3 * i] - target[0], p[3 * i + 1] - target[1], p[3 * i + 2] - target[2]));
      R += 2.5;
      distance = Math.max(4, 2.3 * R / (0.8 * aspect) + R);
    }
    const to = { ...axesOf(unitv(fw), cur.up), distance };
    const ms = pace() ? pace().glide_ms * 1.5 : 0;
    if (cam.anim) cam.anim.done();
    feed(lookSaid(o), 'act');
    if (pace()) caption(lookSaid(o), ms + 1500);
    await new Promise((done) => {
      cam.anim = { t0: performance.now(), ms, from: { fw: cur.fw, up: cur.up, distance: view.camera.distance, target: view.camera.target ?? [0, 0, 0] }, to: { fw: to.fw, up: to.up, distance }, done };
      redraw();
    });
    cam.personMoved = false;
    cam.version++;
    return viewNow();
  }

  // a request of the agent as a step of a proposal: what it says, whether it changes the world
  // (and so needs the person's yes), and what doing it is
  const GATED = new Set(['intervene', 'run', 'step']);
  function stepOf(what, args) {
    const actions = args.actions ?? args.action, queries = args.queries ?? args.query;
    const text = what === 'intervene' ? (Array.isArray(actions) ? actions : [actions]).map(describe).join('; ')
      : what === 'run' ? runSaid(args) : what === 'step' ? `step ${args.n ?? 1}`
      : what === 'observe' ? `look: ${Array.isArray(queries?.[0]) ? queries.map(asked).join('; ') : asked(queries)}` : what;
    const fn = BATCHED[what];
    return { text, gated: GATED.has(what), exec: fn ? () => fn(args) : async () => ({ error: `unknown request "${what}"; known: ${Object.keys(BATCHED).join(', ')}` }) };
  }

  // ---- the card: what the agent proposes, and the person's answer
  // Resolves choose(options) with the button pressed: 'all', 'step', 'refuse' for the whole
  // proposal; 'allow', 'rest', 'stop' for one step of it.
  function card(title, steps) {
    const el = $('agent-ask'), list = el.querySelector('ol'), buttons = el.querySelector('.buttons');
    el.querySelector('.title').textContent = title;
    list.textContent = '';
    for (const s of steps) {
      const li = document.createElement('li');
      li.textContent = s.text;
      if (!s.gated) li.className = 'look';
      list.append(li);
    }
    el.hidden = false;
    const LABEL = { all: steps.length > 1 ? 'Run all' : 'Allow', step: 'Step by step', refuse: 'Refuse', allow: 'Allow this step', rest: 'Run the rest', stop: 'Stop' };
    return {
      choose(options) {
        buttons.textContent = '';
        return new Promise((resolve) => {
          for (const o of options) {
            const b = document.createElement('button');
            b.type = 'button'; b.dataset.v = o; b.textContent = LABEL[o];
            if (o === 'all' || o === 'allow') b.className = 'yes';
            b.addEventListener('click', () => { buttons.textContent = ''; resolve(o); });
            buttons.append(b);
          }
          buttons.querySelector('.yes')?.focus();
        });
      },
      mark(i, how) { const li = list.children[i]; li.classList.remove('now'); if (how) li.classList.add(how); },
      at(i) { list.children[i].classList.add('now'); list.children[i].scrollIntoView({ block: 'nearest' }); },
      close() { el.hidden = true; buttons.textContent = ''; },
    };
  }
  // Does the steps, asking first if the person wants that; at most one proposal is open.
  // op.phase says what is being waited for: the person ('approval') or the work.
  async function perform(op, title, steps, keep_going = false) {
    const gated = steps.some((s) => s.gated), c = askFirst && gated ? card(title, steps) : null;
    let mode = 'all';
    if (c) {
      feed(`asks: ${title}`, 'now');
      op.phase = 'approval';
      mode = await c.choose(steps.length > 1 ? ['all', 'step', 'refuse'] : ['all', 'refuse']);
      op.phase = 'working';
      feed(mode === 'refuse' ? 'you refused' : mode === 'step' ? 'you go step by step' : 'you allowed it', mode === 'refuse' ? 'error' : '');
    }
    const answers = [];
    let failed = null;
    for (let i = 0; i < steps.length; i++) {
      const s = steps[i];
      if (mode === 'refuse' || failed) { answers.push({ skipped: true }); c?.mark(i, 'skipped'); continue; }
      if (mode === 'step' && s.gated) {
        c.at(i);
        op.phase = 'approval';
        const o = await c.choose(['allow', 'rest', 'stop']);
        op.phase = 'working';
        if (o === 'rest') mode = 'all';
        if (o === 'stop') { feed(`you stopped it before: ${s.text}`, 'error'); answers.push({ skipped: true, refused: true }); c.mark(i, 'refused'); failed = 'refused'; continue; }
      }
      c?.at(i);
      const a = await s.exec();
      answers.push(a);
      c?.mark(i, a.error ? 'failed' : 'done');
      if (a.error && !keep_going) failed = 'error';
    }
    c?.close();
    const refused = mode === 'refuse' || failed === 'refused';
    return { answers, ...(refused ? { refused: true, error: 'the person refused' } : failed ? { error: `request ${answers.findIndex((a) => a.error)} failed: ${answers.find((a) => a.error).error}` } : {}) };
  }

  // An operation: a request that may wait for the person or for a run. The agent gets its answer
  // within wait_s; if it is not done by then, it learns what is being waited for and asks wait().
  // An answer the agent has not had yet (it came after wait_s) stays for wait() to give.
  let current = null, unclaimed = null;
  function operation(fn, wait_s = 25) {
    if (current) return Promise.resolve({ error: 'the previous request has not finished (it waits for the person or for a run); call wait()' });
    const op = { phase: 'working', claimed: false };
    unclaimed = null;
    op.promise = fn(op).finally(() => {
      if (current === op) current = null;
      if (!op.claimed) unclaimed = op;
    });
    current = op;
    return within(op, wait_s);
  }
  async function within(op, wait_s) {
    let timer;
    const r = await Promise.race([op.promise, new Promise((res) => { timer = setTimeout(() => res(null), wait_s * 1000); })]);
    clearTimeout(timer);
    if (r) { op.claimed = true; if (unclaimed === op) unclaimed = null; return r; }
    if (op.phase === 'approval') return { awaiting_approval: true, note: 'the person has not decided yet; call wait() for the answer' };
    const st = state.md ? await engine.api('status', { session: state.md.session }) : {};
    return { still_running: true, note: 'not finished yet; call wait() for the answer', ...st };
  }
  const one = (r) => (r.refused ? { ...r.answers[0], error: r.error, refused: true } : r.answers[0]);

  const agentApi = {
    help: () => AGENT_HELP,
    async status() { const r = await ask('status'); return r.error ? r : { ...r, pace: agentPace, ask_first: askFirst, waiting: current ? current.phase : null }; },
    async observe(query) {
      if (!Array.isArray(query)) return { error: 'observe takes a query, ["distance", "N1", "B1"], or a list of them' };
      const list = asList(query), r = await ask('observe', { queries: list });
      if (r.answers) feed(list.map((q, k) => `${asked(q)} → ${answerOf(q, r.answers[k])}`).join('; '));
      return r.error || Array.isArray(query[0]) || !query.length ? r : r.answers[0];
    },
    intervene(action, { wait_s } = {}) {
      const list = Array.isArray(action) ? action : [action];
      return operation(async (op) => one(await perform(op, 'Agent wants to', [stepOf('intervene', { actions: list })])), wait_s);
    },
    run(o = {}) {
      return operation(async (op) => one(await perform(op, 'Agent wants to', [stepOf('run', o)])), o.wait_s);
    },
    step(n = 1, { wait_s } = {}) {
      return operation(async (op) => one(await perform(op, 'Agent wants to', [stepOf('step', { n })])), wait_s);
    },
    // the answer of the request that has not finished, or of a run that is going
    async wait({ wait_s = 25 } = {}) {
      if (current) return within(current, wait_s);
      if (unclaimed) return within(unclaimed, wait_s);
      if (state.md?.running) return told(await clock(null, {}, wait_s * 1000), 'wait');
      return { nothing_to_wait_for: true };
    },
    async pause() { feed('pause', 'act'); return clock('pause', {}, 10000); },
    events: (since = 0) => ask('events', { since }),
    journal: () => ask('journal'),
    save_world: () => ask('save_world'),
    // a molecule as add would put it in, without adding it: from a key, SMILES or PubChem
    async build(spec) {
      try {
        const { atoms, ...rest } = await buildMolecule(spec);
        return { ...rest, formula: pretty(composition({ elements: atoms.map((a) => a.element), positions: Float64Array.from(atoms.flatMap((a) => a.position_A.map((v) => v / BOHR_ANGSTROM))) })), atoms };
      } catch (e) { return { error: String(e?.message ?? e) }; }
    },
    // the person's camera: what it shows, and showing something (see look above)
    async view() { const r = await agentRun(); return r.error ? r : viewNow(); },
    look: (o) => look(o),
    async release() { releaseCamera(); feed('lets the camera go', 'act'); return viewNow(); },
    // the page's library, for add: key, name, formula, charge
    async molecules() {
      await ready;
      return { molecules: page.library().map((m) => ({ key: m.key, name: m.name, formula: pretty(composition({ elements: m.elements, positions: m.bohr })), ...(m.charge ? { charge: m.charge } : {}) })) };
    },
    // Several requests in one call, one after another, each seeing what the ones before it did:
    // [{ do: 'intervene', action }, { do: 'run', for_fs: 200 }, { do: 'observe', query }]. The
    // answers come in the same order, each with its `do`. The first that fails ends the batch
    // unless keep_going; the requests after it are not made (skipped: true). With "ask first"
    // the person sees the batch under its name and allows it whole or step by step.
    batch(requests, { name, keep_going = false, wait_s } = {}) {
      if (!Array.isArray(requests)) return Promise.resolve({ error: 'batch takes a list of requests: [{ do: "observe", query }, ...]' });
      const steps = requests.map((q) => { const { do: what, ...args } = q ?? {}; return stepOf(what, args); });
      return operation(async (op) => {
        const r = await perform(op, name ? `Agent proposes “${name}”` : 'Agent proposes', steps, keep_going);
        return { ...r, answers: r.answers.map((a, k) => ({ do: requests[k]?.do, ...a })) };
      }, wait_s);
    },
  };
  // a request of a batch, by its `do`: the same functions, their arguments as fields; inside an
  // operation a run waits as long as it takes, the operation answers the agent in time
  const BATCHED = {
    status: () => agentApi.status(),
    observe: ({ query, queries }) => agentApi.observe(queries ?? query),
    intervene: ({ action, actions }) => raw.intervene(Array.isArray(actions ?? action) ? (actions ?? action) : [actions ?? action]),
    run: ({ wait_s, ...o }) => raw.run(o), // the operation around it answers the agent in time
    pause: () => agentApi.pause(),
    step: ({ n }) => raw.step(n),
    events: ({ since }) => agentApi.events(since),
    journal: () => agentApi.journal(),
    save_world: () => agentApi.save_world(),
    molecules: () => agentApi.molecules(),
    build: ({ molecule }) => agentApi.build(molecule),
    view: () => agentApi.view(),
    look: (o) => look(o),
    release: () => agentApi.release(),
  };

  // the atoms the camera followed are numbered anew: it follows them no more
  const atomsRenumbered = () => { if (cam.focus?.groups) setFocus(null); };
  return { api: agentApi, wake, releaseCamera, personTook, cameraTick, atomsRenumbered };
}
