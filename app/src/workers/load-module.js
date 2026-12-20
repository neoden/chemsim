// The page's module (engine/chemsim_page.wasm), loaded into the run's worker.
//
// The page has one copy of the module. The run's worker holds it, with the world in it. The
// module starts two threads of its own, for pictures and for relaxations: each is a worker
// (thread-worker.js) with another instance of the same file over the same memory. Sharing
// memory between workers is what a browser allows only to a page that is cross-origin
// isolated: the site sends the two headers for that (app/_headers).
import { loadPageModule, preparePageModule } from '../../engine/src/page-module.js';

const MODULE_URL = new URL('../../engine/chemsim_page.wasm', import.meta.url);

// The file is fetched and compiled once.
let prepared = null;

function preparedModule() {
  if (!prepared) {
    prepared = fetch(MODULE_URL)
      .then((response) => {
        if (!response.ok) throw new Error(`chemsim_page.wasm: HTTP ${response.status}`);
        return response.arrayBuffer();
      })
      .then((bytes) => preparePageModule(bytes));
  }
  return prepared;
}

// A new copy of the module: its own memory, no world, nothing computed yet.
// startThread(thread): starts the worker of a thread the module asks for.
export async function newModule(startThread) {
  if (!self.crossOriginIsolated) {
    throw new Error('this page is not cross-origin isolated, so its calculation threads cannot share memory: '
      + 'the server must send Cross-Origin-Opener-Policy: same-origin and Cross-Origin-Embedder-Policy: require-corp');
  }
  return loadPageModule(await preparedModule(), { startThread });
}
