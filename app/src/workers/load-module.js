// The page's module (engine/chemsim_page.wasm), loaded into a worker.
//
// The page has two workers and each loads the file for itself: two copies of the module,
// one that runs the world and one that computes what is drawn. (Threads inside one copy
// would need shared memory, which a browser allows only with headers that GitHub Pages
// cannot set.)
import { loadPageModule } from '../../engine/src/page-module.js';

const MODULE_URL = new URL('../../engine/chemsim_page.wasm', import.meta.url);

// The file is fetched and compiled once in a worker; an instance of it is made each time.
let compiled = null;

function compiledModule() {
  if (!compiled) {
    compiled = fetch(MODULE_URL)
      .then((response) => {
        if (!response.ok) throw new Error(`chemsim_page.wasm: HTTP ${response.status}`);
        return response.arrayBuffer();
      })
      .then((bytes) => WebAssembly.compile(bytes));
  }
  return compiled;
}

// A new instance of the module: its own world, its own calculators, nothing computed yet.
export async function newModule() {
  return loadPageModule(await compiledModule());
}
