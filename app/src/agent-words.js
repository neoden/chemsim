// What an agent does and learns, in words: for the feed and the caption the person reads,
// and for the card that asks them to allow it.
//
// The agent writes actions and queries as the engine reads them (engine/core/API.md). This
// only puts them into a sentence; it checks nothing. What it does not know how to say, it
// shows as it was written.

const UNIT_SAID = {
  A: 'Å', bohr: 'bohr',
  kcal_mol: 'kcal/mol', kJ_mol: 'kJ/mol', eV: 'eV', Eh: 'Eh',
  fs: 'fs', ps: 'ps', K: 'K', deg: '°', rad: 'rad',
  A_fs: 'Å/fs', A_ps: 'Å/ps', kcal_mol_A: 'kcal/mol/Å',
};

// A unit as it is written for a person.
export function unitSaid(unit) {
  return UNIT_SAID[unit] ?? unit;
}

// A number as short as it can be read: 1234, 12.3, 0.0012.
function rounded(value) {
  if (typeof value !== 'number') return String(value);
  if (Math.abs(value) >= 100) return value.toFixed(0);
  if (Math.abs(value) >= 1) return value.toFixed(2);
  return value.toPrecision(2);
}

const isQuantity = (thing) => thing && typeof thing === 'object' && typeof thing.unit === 'string' && 'amount' in thing;

function quantitySaid(quantity) {
  const unit = UNIT_SAID[quantity.unit] ?? quantity.unit;
  const amount = quantity.amount;
  if (Array.isArray(amount)) return `(${amount.map(rounded).join(', ')}) ${unit}`;
  if (typeof amount === 'number') return unit === '°' ? `${rounded(amount)}°` : `${rounded(amount)} ${unit}`;
  return JSON.stringify(quantity);
}

// A selector, a point, an axis or an amount, as the agent wrote it, in words.
export function said(thing) {
  if (thing === undefined) return '?';
  if (typeof thing === 'string') return thing;
  if (Array.isArray(thing)) return thing.map(said).join(', ');
  if (isQuantity(thing)) return quantitySaid(thing);
  if (thing && typeof thing === 'object') {
    if (thing.lone_pair_of !== undefined) return `the lone pair of ${said(thing.lone_pair_of)}`;
    if (thing.normal_of !== undefined) return `the normal of ${said(thing.normal_of)}`;
    if (thing.middle_of !== undefined) return `the middle of ${said(thing.middle_of[0])} and ${said(thing.middle_of[1])}`;
    if (thing.from !== undefined && thing.to !== undefined) return `${said(thing.from)}→${said(thing.to)}`;
    if (thing.fragment_of !== undefined) return `${thing.element ?? 'the fragment'} of ${said(thing.fragment_of)}`;
    if (thing.bonded_to !== undefined) return `${thing.element ?? 'atoms'} bonded to ${said(thing.bonded_to)}`;
    if (thing.nearest_to !== undefined) return `the ${thing.element ?? 'atom'} nearest to ${said(thing.nearest_to)}`;
    if (thing.all !== undefined) return 'all atoms';
  }
  return JSON.stringify(thing);
}

function placeSaid(action) {
  const where = action.at ?? {};
  const moved = said(action.what);
  if (where.distance !== undefined) {
    const along = where.along ? ` along ${said(where.along)}` : '';
    return `move ${moved}: ${said(action.anchor ?? action.what)} ${said(where.distance)} from ${said(where.from)}${along}`;
  }
  return `move ${moved} to ${said(where)}`;
}

function setSaid(action) {
  const changes = [];
  for (const [key, value] of Object.entries(action)) {
    if (key === 'action') continue;
    if (key === 'thermostat' || key === 'wall') {
      if (value === null) changes.push(`${key} off`);
      else if (value.temperature) changes.push(`thermostat ${said(value.temperature)}`);
      else if (value.radius) changes.push(`wall ${said(value.radius)}`);
      else changes.push(key);
    } else if (value && typeof value === 'object') {
      changes.push(`${key} ${JSON.stringify(value)}`);
    } else {
      changes.push(`${key.replace('world_', '')} ${value}`);
    }
  }
  return `set ${changes.join(', ')}`;
}

function addSaid(action) {
  const molecule = action.molecule;
  let name = '?';
  if (typeof molecule === 'string') name = molecule;
  else if (molecule?.name) name = molecule.name;
  else if (Array.isArray(molecule?.elements)) name = `${molecule.elements.length} atoms`;
  const asName = action.as && action.as !== name ? ` as ${action.as}` : '';
  const where = action.center ? ` at ${said(action.center)}` : '';
  return `add ${name}${asName}${where}`;
}

// An action, as the engine's `act` takes it in `do`.
export function actionSaid(action) {
  switch (action?.action) {
    case 'orient':
      return `turn ${said(action.what)} so that ${said(action.axis)} points at ${said(action.toward)}`;
    case 'place':
      return placeSaid(action);
    case 'push': {
      const offCentre = action.impact ? `, ${said(action.impact)} off centre` : ', head on';
      return `push ${said(action.what)} at ${said(action.toward)} with ${said(action.energy)}${offCentre}`;
    }
    case 'thermalize':
      return `thermal velocities for ${action.what ? said(action.what) : 'all atoms'}, ${said(action.temperature)}`;
    case 'shake':
      return `shake ${said(action.molecules)} at ${said(action.temperature)} for ${said(action.duration)}`;
    case 'set':
      return setSaid(action);
    case 'add':
      return addSaid(action);
    case 'remove':
      return `remove ${said(action.what)}`;
    case 'translate':
      return `shift ${said(action.atoms)} by ${said(action.by)}`;
    case 'rotate':
      return `turn ${said(action.atoms)} by ${said(action.angle)}`;
    default:
      return String(action?.action ?? 'an action without a name');
  }
}

// A query, as the engine's `query` takes it in `ask`.
export function querySaid(query) {
  if (!query || typeof query !== 'object') return said(query);
  const rest = Object.entries(query).filter(([key]) => key !== 'query');
  return `${query.query} ${rest.map(([, value]) => said(value)).join(' ')}`.trim();
}

// What the engine answered to a query.
export function answerSaid(reply) {
  if (reply.error) return `refused: ${reply.error}`;
  const answer = reply.answer;
  if (typeof answer === 'number') return rounded(answer);
  if (typeof answer === 'string') return answer;
  if (typeof answer === 'boolean') return answer ? 'yes' : 'no';
  if (Array.isArray(answer)) return `${answer.length} found`;
  if (isQuantity(answer)) return typeof answer.amount === 'number' ? quantitySaid(answer) : 'found';
  if (answer && typeof answer === 'object') {
    if (isQuantity(answer.energy)) return quantitySaid(answer.energy);
    if (isQuantity(answer.total)) return quantitySaid(answer.total);
    if (answer.state !== undefined) return String(answer.state);
    return '…';
  }
  return '—';
}

// An event of a run, with when it happened.
export function eventSaid(event) {
  const pair = event.atoms?.join('–');
  const when = `at ${said(event.at.time)}`;
  switch (event.type) {
    case 'bond-formed': return `bond ${pair} formed ${when}`;
    case 'bond-broken': return `bond ${pair} broke ${when}`;
    case 'composition': return `now ${event.to} (${when})`;
    case 'named': return `“${event.name}” happened ${when}`;
    case 'engine-failed': return `the calculation failed ${when}`;
    case 'electrons-restarted': return `the electrons were started again ${when}: the energy was ${said(event.jump)} from what the forces say`;
    default: return `${event.type} ${when}`;
  }
}

// The arguments of the engine's `run`.
export function runSaid(runArguments) {
  if (runArguments?.for === undefined) return 'run';
  return `run for ${said(runArguments.for)}`;
}

// A scenario an agent wants to load, as far as a line can say it.
export function startSaid(startArguments) {
  const about = startArguments?.scenario?.meta?.about;
  return about ? `load a scenario: ${about}` : 'load a scenario';
}

// What the agent wants of the camera.
export function lookSaid(wanted) {
  const parts = [];
  if (wanted.at !== undefined) parts.push(`at ${said(wanted.at)}`);
  if (wanted.along !== undefined) parts.push(`along ${said(wanted.along)}`);
  if (wanted.side !== undefined) parts.push(`from the side of ${said(wanted.side)}`);
  if (wanted.from !== undefined) parts.push(`from ${said(wanted.from)}`);
  if (wanted.fit !== undefined) parts.push(`with ${said(wanted.fit)} in the frame`);
  if (wanted.distance !== undefined) parts.push(`from ${said(wanted.distance)}`);
  if (wanted.yaw !== undefined || wanted.pitch !== undefined) {
    parts.push(`yaw ${wanted.yaw ? said(wanted.yaw) : '·'}, pitch ${wanted.pitch ? said(wanted.pitch) : '·'}`);
  }
  return `look ${parts.join(', ') || 'as it is'}`;
}
