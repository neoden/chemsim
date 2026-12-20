// A thread of the page's module in Node, for page-module.test.mjs: a worker that becomes
// one, and sends what the thread computes to the test through a port.
import { parentPort } from 'node:worker_threads';
import { runPageModuleThread } from '../src/page-module-thread.js';

parentPort.once('message', async ({ thread, toTest }) => {
  try {
    await runPageModuleThread(thread, {
      onPicture: (picture) => toTest.postMessage({ picture }),
      onRelaxation: (relaxation) => toTest.postMessage({ relaxation }),
    });
  } catch (error) {
    toTest.postMessage({ failed: String(error.message) });
  }
});
