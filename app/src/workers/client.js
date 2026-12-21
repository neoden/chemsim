// The page's side of its workers.
//
//   the run's worker (worker.js)       holds the page's copy of the module, with the world
//                                      in it, and lets time pass there
//   two threads of the module          compute what is drawn, and relax molecules; the
//   (thread-worker.js)                 run's worker starts them when the module asks
//
// Everything the page asks for goes to the run's worker, which hands the pictures and the
// relaxations on to the threads as orders. What a thread computes comes straight here,
// through a port of its own, so that it does not wait for the run.
//
//   compute(request)        the electronic structure of a molecule at rest. Resolves with the
//                           result, or with null when a newer request has made this one
//                           obsolete.
//
// A picture, of a molecule at rest or of a frame of the run, says what it was asked to have
// beside the orbitals: `asked`, the `also` of its order, or null.
//   md(command, data)       a command of the dynamics; the frames come back through onFrame,
//                           and every moment of the run, drawn or not, through onFilm.
//   relax(command, data)    starts or stops the editor's relaxation; its frames come back
//                           through onRelax.
//   relaxMolecule(molecule) takes a molecule to its minimum without showing it. Resolves with
//                           { positions, energy, converged, steps } or { error }.
//   call(session, method, methodArguments, { glideMs, by })
//                           a method of the engine, called on the world of the page: by an
//                           agent, or with by: 'person' by the person through the page's
//                           controls. Resolves with { reply, page? }: what the engine
//                           answered, and what the page takes over after an action.
//                           glideMs: an action that moves atoms is shown as a movement that
//                           takes this long. The method 'again' is the page's own: the
//                           world from time zero, as it was set up.
export function createEngineClient() {
  const runWorker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });

  // The requests that wait for an answer, by their numbers.
  const computes = new Map();
  const calls = new Map();
  const relaxedMolecules = new Map();
  // The editor's relaxations that are shown: the page's session of each, by its number.
  const shownRelaxations = new Map();
  let lastNumber = 0;
  const nextNumber = () => ++lastNumber;

  // A computed result answers its request; the requests before it were replaced by it and
  // resolve with null.
  function settleComputesUpTo(number, result) {
    for (const [waiting, { resolve, also }] of computes) {
      if (waiting > number) continue;
      computes.delete(waiting);
      resolve(waiting === number ? { ...result, asked: also } : null);
    }
  }

  const client = {
    onFrame: null,
    onFilm: null,
    onRelax: null,

    compute(request) {
      const id = nextNumber();
      return new Promise((resolve) => {
        computes.set(id, { resolve, also: request.also ?? null });
        runWorker.postMessage({ type: 'compute', ...request, id });
      });
    },

    md(command, data = {}) {
      runWorker.postMessage({ type: 'md', cmd: command, ...data });
    },

    relax(command, data = {}) {
      const message = { type: 'relax', cmd: command, ...data };
      if (command === 'start') {
        message.number = nextNumber();
        shownRelaxations.set(message.number, data.session);
      }
      runWorker.postMessage(message);
    },

    relaxMolecule(molecule) {
      const id = nextNumber();
      return new Promise((resolve) => {
        relaxedMolecules.set(id, resolve);
        runWorker.postMessage({ type: 'relax-molecule', ...molecule, id });
      });
    },

    call(session, method, methodArguments = {}, { glideMs = 0, by = 'agent' } = {}) {
      const id = nextNumber();
      return new Promise((resolve) => {
        calls.set(id, resolve);
        runWorker.postMessage({ type: 'api', id, session, method, arguments: methodArguments, glideMs, by });
      });
    },
  };

  // ---- frames of the run
  //
  // The run's worker numbers its frames and sends each here at once: what the page shows
  // of it beside the orbitals (time, energies, positions). A frame that is to be drawn has
  // its picture ordered from the thread of pictures, which sends it here when it is
  // computed. A frame goes to the page when every frame before it has: with its picture,
  // without one, or not at all, if a newer frame took its place before its picture was
  // begun. So the page gets the frames in their order, and the picture skips frames when
  // the orbitals take longer than the steps.
  //
  // Each waiting frame: { number, meta, pictured, also, result, dropped }. result: the
  // picture, null if it could not be computed, undefined while it is awaited. also: what
  // the picture was ordered to have beside the orbitals.
  const frames = [];
  // Pictures that came before their frames: the two travel by different ways.
  const picturesAhead = new Map();

  function deliverFrames() {
    while (frames.length) {
      const first = frames[0];
      if (first.dropped) {
        frames.shift();
        continue;
      }
      const awaitsItsPicture = first.pictured && first.result === undefined;
      if (awaitsItsPicture) return;
      frames.shift();
      if (first.result) first.result.asked = first.also;
      client.onFrame?.(first.pictured ? { ...first.meta, result: first.result } : first.meta);
    }
  }

  function takeFrame({ number, meta, pictured, also = null }) {
    const frame = { number, meta, pictured, also, result: undefined, dropped: false };
    if (picturesAhead.has(number)) {
      frame.result = picturesAhead.get(number);
      picturesAhead.delete(number);
    }
    frames.push(frame);
    deliverFrames();
  }

  // The picture of a frame: null if it could not be computed.
  function takePictureOfFrame(number, picture) {
    const frame = frames.find((waiting) => waiting.number === number);
    if (frame) frame.result = picture;
    else picturesAhead.set(number, picture);
    deliverFrames();
  }

  // A frame whose picture will not be computed: a newer frame took its place. `shown`: the
  // page gets it all the same, without a picture.
  function takeFrameNotPictured({ number, shown }) {
    const frame = frames.find((waiting) => waiting.number === number);
    if (!frame) return;
    if (shown) frame.result = null;
    else frame.dropped = true;
    deliverFrames();
  }

  // ---- what the threads computed

  function takePicture({ type, kind, number, ...result }) {
    if (kind === 'at_rest') settleComputesUpTo(number, { ...result, id: number });
    else takePictureOfFrame(number, result.ok ? result : null);
  }

  function takeRelaxation({ kind, number, state, error, reached }) {
    const isOver = state !== 'going';
    if (kind === 'shown') {
      if (!shownRelaxations.has(number)) return;
      const session = shownRelaxations.get(number);
      if (isOver) shownRelaxations.delete(number);
      if (!reached) {
        // It could not even be started: there is no geometry to show.
        client.onRelax?.({ type: 'relax-frame', session, done: true, converged: false, error });
        return;
      }
      client.onRelax?.({
        type: 'relax-frame',
        session,
        done: isOver,
        converged: state === 'converged',
        error: state === 'failed' ? error : undefined,
        positions: reached.positions,
        energy: reached.energy,
        gmax: reached.largestForce,
        steps: reached.steps,
      });
      return;
    }
    if (!isOver) return;
    const resolve = relaxedMolecules.get(number);
    relaxedMolecules.delete(number);
    if (state === 'failed' || !reached) {
      resolve?.({ error: `the molecule could not be relaxed: ${error}` });
      return;
    }
    resolve?.({ positions: reached.positions, energy: reached.energy, converged: state === 'converged', steps: reached.steps });
  }

  // A thread failed with something in hand: whoever waits for that is told.
  function takePictureFailed({ picture, error }) {
    if (!picture) return;
    if (picture.kind === 'at_rest') settleComputesUpTo(picture.number, { ok: false, converged: true, error, id: picture.number });
    else takePictureOfFrame(picture.number, null);
  }

  function takeRelaxationFailed({ number, error }) {
    if (number === null) return;
    const kind = shownRelaxations.has(number) ? 'shown' : 'hidden';
    takeRelaxation({ kind, number, state: 'failed', error, reached: null });
  }

  // Everything that waits for the threads is told that it will not come.
  function failWhatWaits(error) {
    for (const [id, { resolve }] of computes) {
      computes.delete(id);
      resolve({ ok: false, converged: true, error });
    }
    for (const [id, resolve] of relaxedMolecules) {
      relaxedMolecules.delete(id);
      resolve({ error });
    }
    for (const [number, session] of shownRelaxations) {
      shownRelaxations.delete(number);
      client.onRelax?.({ type: 'relax-frame', session, done: true, converged: false, error, fatal: true });
    }
    picturesAhead.clear();
    for (const frame of frames) {
      if (frame.pictured && frame.result === undefined) frame.result = null;
    }
    deliverFrames();
  }

  function takeFromThread({ data: message }) {
    if (message.type === 'picture') takePicture(message);
    else if (message.type === 'relaxation') takeRelaxation(message);
  }

  runWorker.onmessage = ({ data: message }) => {
    switch (message.type) {
      case 'api': {
        const { type, id, ...answer } = message;
        calls.get(id)?.(answer);
        calls.delete(id);
        break;
      }
      case 'frame': takeFrame(message); break;
      case 'film': client.onFilm?.(message); break;
      case 'frame-not-pictured': takeFrameNotPictured(message); break;
      // A thread was started: what it computes comes through this port.
      case 'thread-port': message.port.onmessage = takeFromThread; break;
      case 'picture': takePicture(message); break;
      case 'relaxation': takeRelaxation(message); break;
      case 'picture-failed': takePictureFailed(message); break;
      case 'relaxation-failed': takeRelaxationFailed(message); break;
      // The module stopped for good, and its threads with it; or a thread cannot run.
      case 'module-stopped': failWhatWaits(message.error); break;
      case 'threads-cannot-run': failWhatWaits(message.error); break;
      default: break;
    }
  };

  // A worker that crashed answers nothing more: whoever waits is told.
  runWorker.onerror = (event) => {
    const error = `The calculation worker crashed: ${event.message || 'unknown error'}`;
    for (const [id, resolve] of calls) {
      calls.delete(id);
      resolve({ reply: { error, consequence: 'engine_failed' } });
    }
    failWhatWaits(error);
    client.onFrame?.({ type: 'md-frame', running: false, error, converged: true, fatal: true });
  };

  return client;
}
