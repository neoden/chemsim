// The page's side of its two workers.
//
//   the run's worker (worker.js)           holds the world and lets time pass in it
//   the picture's worker (view-worker.js)  computes what is drawn, and relaxes molecules
//
// The two are joined by a channel of their own: the frames of the run go from the first to
// the second, which adds the orbitals and hands them to the page.
//
//   compute(request)        the electronic structure of a molecule at rest. Resolves with the
//                           result, or with null when a newer request has made this one
//                           obsolete.
//   md(command, data)       a command of the dynamics; the frames come back through onFrame.
//   relax(command, data)    starts or stops the editor's relaxation; its frames come back
//                           through onRelax.
//   relaxMolecule(molecule) takes a molecule to its minimum without showing it. Resolves with
//                           { positions, energy, converged, steps } or { error }.
//   call(session, method, methodArguments, glideMs)
//                           a method of the engine, called by an agent on the world of the
//                           page. Resolves with { reply, page? }: what the engine answered,
//                           and what the page takes over after an action.
export function createEngineClient() {
  const runWorker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
  const viewWorker = new Worker(new URL('./view-worker.js', import.meta.url), { type: 'module' });
  const channel = new MessageChannel();
  runWorker.postMessage({ type: 'port', port: channel.port1 }, [channel.port1]);
  viewWorker.postMessage({ type: 'port', port: channel.port2 }, [channel.port2]);

  // The requests that wait for an answer, by their numbers.
  const computes = new Map();
  const calls = new Map();
  const relaxedMolecules = new Map();
  let lastNumber = 0;
  const nextNumber = () => ++lastNumber;

  // A computed result answers its request; the requests before it were replaced by it and
  // resolve with null.
  function settleComputesUpTo(number, result) {
    for (const [waiting, resolve] of computes) {
      if (waiting > number) continue;
      computes.delete(waiting);
      resolve(waiting === number ? result : null);
    }
  }

  const client = {
    onFrame: null,
    onRelax: null,

    compute(request) {
      const id = nextNumber();
      return new Promise((resolve) => {
        computes.set(id, resolve);
        viewWorker.postMessage({ type: 'compute', ...request, id });
      });
    },

    md(command, data = {}) {
      runWorker.postMessage({ type: 'md', cmd: command, ...data });
    },

    relax(command, data = {}) {
      viewWorker.postMessage({ type: 'relax', cmd: command, ...data });
    },

    relaxMolecule(molecule) {
      const id = nextNumber();
      return new Promise((resolve) => {
        relaxedMolecules.set(id, resolve);
        viewWorker.postMessage({ type: 'relax-molecule', ...molecule, id });
      });
    },

    call(session, method, methodArguments = {}, glideMs = 0) {
      const id = nextNumber();
      return new Promise((resolve) => {
        calls.set(id, resolve);
        runWorker.postMessage({ type: 'api', id, session, method, arguments: methodArguments, glideMs });
      });
    },
  };

  viewWorker.onmessage = ({ data: message }) => {
    if (message.type === 'md-frame') {
      client.onFrame?.(message);
    } else if (message.type === 'relax-frame') {
      client.onRelax?.(message);
    } else if (message.type === 'relaxed-molecule') {
      const { type, id, ...answer } = message;
      relaxedMolecules.get(id)?.(answer);
      relaxedMolecules.delete(id);
    } else {
      settleComputesUpTo(message.id, message);
    }
  };

  runWorker.onmessage = ({ data: message }) => {
    if (message.type !== 'api') return;
    const { type, id, ...answer } = message;
    calls.get(id)?.(answer);
    calls.delete(id);
  };

  // A worker that crashed answers nothing more: whoever waits is told.
  const crashed = (event) => {
    const error = `The calculation worker crashed: ${event.message || 'unknown error'}`;
    for (const [id, resolve] of computes) {
      computes.delete(id);
      resolve({ ok: false, converged: true, error });
    }
    for (const [id, resolve] of calls) {
      calls.delete(id);
      resolve({ reply: { error, consequence: 'engine_failed' } });
    }
    for (const [id, resolve] of relaxedMolecules) {
      relaxedMolecules.delete(id);
      resolve({ error });
    }
    client.onFrame?.({ type: 'md-frame', running: false, error, converged: true, fatal: true });
    client.onRelax?.({ type: 'relax-frame', done: true, converged: false, error, fatal: true });
  };
  runWorker.onerror = crashed;
  viewWorker.onerror = crashed;

  return client;
}
