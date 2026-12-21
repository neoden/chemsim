// The person's camera, for an agent: where the view looks, and from where.
//
// The agent says what it wants to show in the terms of the world (look at the middle of N1
// and B1, from the side of the bond, with both molecules in the frame), written as the
// engine writes points, axes and selectors. The page asks the engine where those are (the
// queries `position` and `axis_direction`) and does the rest here: one request, then the movement and
// the following of moving atoms run in the page by themselves, so that nothing depends on
// how quickly the agent's messages travel.
//
// The camera is the person's: they let the agent move it or not, and whatever they do with
// it wins. Nothing of this is an action on the world or goes into the journal.
import { cameraBasis } from './render/fog.js';
import { BOHR_ANGSTROM } from '../engine/src/units.js';
import { inBohr, inRadians } from './quantities.js';
import { said, lookSaid } from './agent-words.js';

const DEGREES = 180 / Math.PI;

// ---- vectors
const unit = (vector) => {
  const length = Math.hypot(...vector);
  return vector.map((part) => part / length);
};
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
const distanceBetween = (a, b) => Math.hypot(a[0] - b[0], a[1] - b[1], a[2] - b[2]);

// A unit vector turned from `from` towards `to` by a fraction of the way, along the great
// circle. `spare` is any direction across `from`, used when the two are opposite and every
// great circle is as good.
function turnedTowards(from, to, fraction, spare) {
  const cosine = Math.max(-1, Math.min(1, dot(from, to)));
  const angle = Math.acos(cosine);
  if (angle < 1e-6) return to;
  if (Math.PI - angle < 1e-3) {
    const about = unit(cross(from, spare));
    const turn = fraction * Math.PI;
    const across = cross(about, from);
    return from.map((part, k) => part * Math.cos(turn) + across[k] * Math.sin(turn));
  }
  const sine = Math.sin(angle);
  return from.map((part, k) => (Math.sin((1 - fraction) * angle) * part + Math.sin(fraction * angle) * to[k]) / sine);
}

// The three axes of a camera that looks along `forward`, with `upHint` as near to up as it
// can be.
function axesOf(forward, upHint) {
  let right = cross(forward, upHint);
  if (Math.hypot(...right) < 1e-6) {
    const other = Math.abs(forward[1]) < 0.9 ? [0, 1, 0] : [1, 0, 0];
    right = cross(forward, other);
  }
  right = unit(right);
  return { fw: forward, rt: right, up: cross(right, forward) };
}

const isPosition = (point) => point && typeof point === 'object' && typeof point.unit === 'string' && Array.isArray(point.amount);

// page: state, view, canvas, redraw(); ask(query) asks the engine about the world of the
// page and resolves with its reply ({ answer } or a refusal); caption(text, ms) tells the
// person; pace() is the pace they watch at, or null; willMove() is called before the agent
// moves the view;
// lookingBack() says that the person looks at a past moment of the film: the view of the
// past is their own.
export function createAgentCamera(page) {
  const { state, view, canvas, redraw, ask, caption, pace, lookingBack, willMove } = page;
  const $ = (id) => document.getElementById(id);

  // focus: what the view looks at. { groups, label }: the middle of the centroids of these
  // groups of atoms (places in the page's scene), which move with the run; or
  // { world, label }: a fixed point of the world, bohr.
  // movement: the agent's movement that is going on, or null.
  const camera = { focus: null, movement: null, version: 0, movedByPerson: false };
  let allowed = true;
  $('agent-camera').addEventListener('change', (event) => { allowed = event.target.checked; });
  $('agent-release').addEventListener('click', () => release());

  const origin = () => state.md?.origin ?? [0, 0, 0];

  function centroid(places) {
    const positions = state.molecule.positions;
    const sum = [0, 0, 0];
    for (const place of places) {
      for (let axis = 0; axis < 3; axis++) sum[axis] += positions[3 * place + axis] / places.length;
    }
    return sum;
  }

  // Where the focus is now, in the view's coordinates.
  function focusPoint() {
    const focus = camera.focus;
    if (!focus) return [0, 0, 0];
    if (focus.groups) {
      const middle = [0, 0, 0];
      for (const group of focus.groups) {
        const centre = centroid(group);
        for (let axis = 0; axis < 3; axis++) middle[axis] += centre[axis] / focus.groups.length;
      }
      return middle;
    }
    return focus.world.map((part, axis) => part - origin()[axis]);
  }

  function setFocus(focus) {
    camera.focus = focus;
    $('agent-focus').hidden = !focus;
    if (focus) $('agent-focus-what').textContent = focus.label;
  }

  function endMovement() {
    if (!camera.movement) return;
    camera.movement.done();
    camera.movement = null;
  }

  // The person turned or zoomed: the agent's movement stops, the focus stays to turn about.
  function personTook() {
    endMovement();
    camera.movedByPerson = true;
    camera.version++;
  }

  // Lets the view look at the middle of the scene again. now: at once, without a glide.
  function release(now = false) {
    setFocus(null);
    if (now) {
      view.camera.target = [0, 0, 0];
      endMovement();
    }
    camera.version++;
    redraw();
  }

  // Every animation frame: the agent's movement, and the view following its focus. Answers
  // whether the picture changed.
  function tick(now) {
    const pageCamera = view.camera;
    const movement = camera.movement;
    const wanted = focusPoint();
    const target = pageCamera.target ?? [0, 0, 0];

    if (movement) {
      const fraction = movement.ms ? Math.min(1, (now - movement.startedAt) / movement.ms) : 1;
      const eased = 0.5 - 0.5 * Math.cos(Math.PI * fraction);
      const forward = unit(turnedTowards(movement.from.fw, movement.to.fw, eased, movement.from.up));
      const up = unit(turnedTowards(movement.from.up, movement.to.up, eased, movement.from.fw));
      pageCamera.axes = axesOf(forward, up);
      pageCamera.distance = movement.from.distance * (movement.to.distance / movement.from.distance) ** eased;
      pageCamera.yaw = Math.atan2(-forward[0], -forward[2]);
      pageCamera.pitch = Math.asin(Math.max(-1, Math.min(1, -forward[1])));
      pageCamera.target = movement.from.target.map((part, axis) => part + eased * (wanted[axis] - part));
      if (fraction >= 1) endMovement();
      return true;
    }
    if (distanceBetween(wanted, target) > 1e-4) {
      // The view glides after what it follows.
      pageCamera.target = target.map((part, axis) => part + 0.15 * (wanted[axis] - part));
      return true;
    }
    return false;
  }

  // Where the camera is, for the agent. Lengths in Å, angles in degrees, each with its unit.
  function viewNow() {
    const pageCamera = view.camera;
    const basis = cameraBasis(pageCamera);
    const target = pageCamera.target ?? [0, 0, 0];
    const lookingAt = {
      position: { unit: 'A', amount: target.map((part, axis) => (part + origin()[axis]) * BOHR_ANGSTROM) },
      following: camera.focus?.groups ? camera.focus.label : null,
    };
    if (camera.focus && !camera.focus.groups) lookingAt.fixed = camera.focus.label;
    return {
      yaw: { unit: 'deg', amount: pageCamera.yaw * DEGREES },
      pitch: { unit: 'deg', amount: pageCamera.pitch * DEGREES },
      distance: { unit: 'A', amount: pageCamera.distance * BOHR_ANGSTROM },
      looking_at: lookingAt,
      direction: basis.fw,
      up: basis.up,
      visible_height: { unit: 'A', amount: (2 * pageCamera.distance / 2.3) * BOHR_ANGSTROM },
      agent_may_move: allowed && !lookingBack(),
      moved_by_person: camera.movedByPerson,
      version: camera.version,
    };
  }

  // ---- where the things an agent names are
  // A refusal of the engine found on the way, thrown to end the request with it.
  class Refusal extends Error {
    constructor(reply) {
      super(reply.error);
      this.reply = reply;
    }
  }

  async function answerTo(query) {
    const reply = await ask(query);
    if (typeof reply.error === 'string') throw new Refusal(reply);
    return reply.answer;
  }

  // The places in the page's scene of the atoms a selector picks.
  async function placesOf(selector, placeOfId) {
    const positions = await answerTo({ query: 'position', of: selector });
    return Object.keys(positions.amount).map((id) => placeOfId.get(id));
  }

  // A point as the engine writes it: a selector (the centroid of its atoms), { middle_of:
  // [a, b] }, or a position. Answers { groups } for a point that moves with atoms, or
  // { world } (bohr) for a fixed one.
  async function located(point, placeOfId) {
    if (isPosition(point)) return { world: inBohr(point) };
    if (point && typeof point === 'object' && !Array.isArray(point) && point.middle_of !== undefined) {
      if (!Array.isArray(point.middle_of) || point.middle_of.length !== 2) {
        throw new Refusal({ error: 'look: middle_of takes two sets of atoms: { "middle_of": ["N1", "B1"] }', consequence: 'mistake' });
      }
      const first = await placesOf(point.middle_of[0], placeOfId);
      const second = await placesOf(point.middle_of[1], placeOfId);
      return { groups: [first, second] };
    }
    return { groups: [await placesOf(point, placeOfId)] };
  }

  // A located point in the view's coordinates, where it is now.
  function pointInView(place) {
    if (place.world) return place.world.map((part, axis) => part - origin()[axis]);
    const middle = [0, 0, 0];
    for (const group of place.groups) {
      const centre = centroid(group);
      for (let axis = 0; axis < 3; axis++) middle[axis] += centre[axis] / place.groups.length;
    }
    return middle;
  }

  const KNOWN = ['at', 'along', 'side', 'from', 'fit', 'distance', 'yaw', 'pitch', 'follow'];

  // The whole movement from one request: where to look (at), from where (along an axis, from
  // the side of an axis, from a point, or yaw and pitch), how far (fit these atoms, or a
  // distance), and whether to follow `at` as it moves (follow, true unless said otherwise).
  // What is not said stays as it is. Answers when the camera has arrived, with the view.
  async function look(wanted = {}) {
    if (!allowed) {
      return { error: 'look: the person has not let the agent move the camera ("Agent may move the camera" is off)', consequence: 'not_now' };
    }
    if (lookingBack()) {
      return { error: 'look: the person is looking at a past moment of the film, and the view of the past is their own; the camera can be moved again when they are back at now', consequence: 'not_now' };
    }
    const unknown = Object.keys(wanted).find((key) => !KNOWN.includes(key));
    if (unknown) {
      return { error: `look: unknown field \`${unknown}\`; it may have: ${KNOWN.join(', ')}`, consequence: 'mistake' };
    }

    let at = null;
    let along = null;
    let side = null;
    let from = null;
    let fit = null;
    let yaw = null;
    let pitch = null;
    let distance = null;
    try {
      const world = await answerTo({ query: 'world' });
      const placeOfId = new Map(world.atoms.map((atom, place) => [atom.id, place]));
      if (wanted.at !== undefined) at = await located(wanted.at, placeOfId);
      if (wanted.along !== undefined) along = await answerTo({ query: 'axis_direction', axis: wanted.along });
      if (wanted.side !== undefined) side = await answerTo({ query: 'axis_direction', axis: wanted.side });
      if (wanted.from !== undefined) from = await located(wanted.from, placeOfId);
      if (wanted.fit !== undefined) fit = await placesOf(wanted.fit, placeOfId);
      if (wanted.yaw !== undefined) yaw = inRadians(wanted.yaw);
      if (wanted.pitch !== undefined) pitch = inRadians(wanted.pitch);
      if (wanted.distance !== undefined) distance = inBohr(wanted.distance);
    } catch (error) {
      if (error instanceof Refusal) return error.reply;
      return { error: `look: ${error.message}`, consequence: 'mistake' };
    }

    // What to look at, and whether to follow it.
    const follow = wanted.follow !== false;
    const label = wanted.at !== undefined ? said(wanted.at) : wanted.fit !== undefined ? said(wanted.fit) : null;
    if (at) {
      if (follow && at.groups) setFocus({ groups: at.groups, label });
      else setFocus({ world: pointInView(at).map((part, axis) => part + origin()[axis]), label });
    } else if (fit && !camera.focus) {
      setFocus(follow ? { groups: [fit], label } : null);
    }
    const target = focusPoint();
    const current = cameraBasis(view.camera);

    // From where: the direction the camera looks in.
    let forward = current.fw;
    if (yaw !== null || pitch !== null) {
      const yawNow = yaw ?? view.camera.yaw;
      const limit = 89.9 / DEGREES;
      const pitchNow = Math.max(-limit, Math.min(limit, pitch ?? view.camera.pitch));
      const flat = Math.cos(pitchNow);
      forward = [-Math.sin(yawNow) * flat, -Math.sin(pitchNow), -Math.cos(yawNow) * flat];
    }
    if (along) {
      // Along an axis without a preferred end, from whichever side is nearer to where the
      // camera is.
      const awayFromCamera = along.two_sided && dot(along.direction, current.fw) < 0;
      forward = awayFromCamera ? along.direction.map((part) => -part) : along.direction;
    }
    if (from) {
      const eye = pointInView(from);
      const towardsTarget = target.map((part, axis) => part - eye[axis]);
      if (Math.hypot(...towardsTarget) > 1e-6) forward = unit(towardsTarget);
    }
    if (side) {
      // Across the axis: the direction it looks in now, less its part along the axis.
      const axis = side.direction;
      const across = forward.map((part, k) => part - axis[k] * dot(forward, axis));
      forward = Math.hypot(...across) > 1e-3 ? unit(across) : unit(cross(axis, current.up));
    }

    // How far.
    let far = view.camera.distance;
    if (distance !== null) {
      far = Math.max(1, distance);
    } else if (fit?.length) {
      // The farthest of them from the point looked at, with room for its cloud, inside 80 %
      // of the shorter side of the picture.
      const positions = state.molecule.positions;
      const aspect = Math.min(1, canvas.clientWidth / Math.max(1, canvas.clientHeight));
      let radius = 0;
      for (const place of fit) {
        const atom = [positions[3 * place], positions[3 * place + 1], positions[3 * place + 2]];
        radius = Math.max(radius, distanceBetween(atom, target));
      }
      radius += 2.5;
      far = Math.max(4, (2.3 * radius) / (0.8 * aspect) + radius);
    }

    const to = { ...axesOf(unit(forward), current.up), distance: far };
    const ms = pace() ? pace().glide_ms * 1.5 : 0;
    endMovement();
    willMove();
    if (pace()) caption(lookSaid(wanted), ms + 1500);
    await new Promise((done) => {
      camera.movement = {
        startedAt: performance.now(),
        ms,
        from: { fw: current.fw, up: current.up, distance: view.camera.distance, target: view.camera.target ?? [0, 0, 0] },
        to: { fw: to.fw, up: to.up, distance: far },
        done,
      };
      redraw();
    });
    camera.movedByPerson = false;
    camera.version++;
    return viewNow();
  }

  // The view as it is, to put it back later: where the camera is and what it follows.
  function kept() {
    const pageCamera = view.camera;
    return {
      camera: { ...pageCamera, target: pageCamera.target ? [...pageCamera.target] : undefined },
      focus: camera.focus,
    };
  }

  // Puts the view back as it was kept, at once.
  function putBack(keptView) {
    endMovement();
    for (const field of Object.keys(view.camera)) delete view.camera[field];
    Object.assign(view.camera, keptView.camera);
    setFocus(keptView.focus);
    camera.version++;
    redraw();
  }

  // The atoms the camera followed are numbered anew: it follows them no more.
  function atomsRenumbered() {
    if (camera.focus?.groups) setFocus(null);
  }

  return { look, viewNow, release, personTook, tick, atomsRenumbered, kept, putBack, mayMove: () => allowed };
}
