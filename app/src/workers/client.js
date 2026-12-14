// Main-thread side of the engine workers: the one that computes and runs the dynamics, and
// the one that computes the picture of the dynamics (the orbitals of its frames), joined by a
// channel of their own.
//   compute(req)  resolves with the result, or with null when a newer request has made this
//                 one obsolete;
//   md(cmd, data) sends a dynamics command; frames come back through onFrame;
//   relax(cmd, data) starts or stops a geometry optimization; frames come back through onRelax;
//   api(what, data) a request of an agent (window.chemsim), resolves with its answer.
export function createEngineClient() {
  const worker = new Worker(new URL('./worker.js', import.meta.url), { type: 'module' });
  const view = new Worker(new URL('./view-worker.js', import.meta.url), { type: 'module' });
  const channel = new MessageChannel();
  worker.postMessage({ type: 'port', port: channel.port1 }, [channel.port1]);
  view.postMessage({ type: 'port', port: channel.port2 }, [channel.port2]);
  const waiting = new Map(), asked = new Map();
  let nextId = 1, nextAsk = 1;
  const settleUpTo = (id, value) => {
    for (const [k, resolve] of waiting) {
      if (k < id) { waiting.delete(k); resolve(null); }
      else if (k === id) { waiting.delete(k); resolve(value); }
    }
  };
  const client = {
    onFrame: null,
    onRelax: null,
    compute(req) {
      const id = nextId++;
      return new Promise((resolve) => {
        waiting.set(id, resolve);
        worker.postMessage({ type: 'compute', ...req, id });
      });
    },
    md(cmd, data = {}) { worker.postMessage({ type: 'md', cmd, ...data }); },
    relax(cmd, data = {}) { worker.postMessage({ type: 'relax', cmd, ...data }); },
    api(what, data = {}) {
      const id = nextAsk++;
      return new Promise((resolve) => {
        asked.set(id, resolve);
        worker.postMessage({ type: 'api', ...data, do: what, id });
      });
    },
  };
  view.onmessage = ({ data }) => client.onFrame?.(data);
  worker.onmessage = ({ data }) => {
    if (data.type === 'md-frame') client.onFrame?.(data);
    else if (data.type === 'relax-frame') client.onRelax?.(data);
    else if (data.type === 'api') { const { type, id, ...answer } = data; asked.get(id)?.(answer); asked.delete(id); }
    else settleUpTo(data.id, data);
  };
  worker.onerror = view.onerror = (e) => {
    const err = { ok: false, converged: true, error: `The calculation worker crashed: ${e.message || 'unknown error'}` };
    for (const [k, resolve] of waiting) { waiting.delete(k); resolve(err); }
    for (const [k, resolve] of asked) { asked.delete(k); resolve({ error: err.error }); }
    client.onFrame?.({ type: 'md-frame', running: false, error: err.error, converged: true, fatal: true });
    client.onRelax?.({ type: 'relax-frame', done: true, converged: false, error: err.error, fatal: true });
  };
  return client;
}
