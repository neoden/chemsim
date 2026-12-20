// A thread of the page's module: the thread of pictures, or the thread of relaxations.
//
// The run's worker starts this worker when the module asks for a thread, and sends one
// message: { thread, toPage }. `thread` is what the module needs to become a thread
// (engine/src/page-module-thread.js); `toPage` is a port to the page. From then on this
// worker is inside the module, waiting for orders there, and receives no messages. What the
// thread computes goes straight to the page through the port:
//
//   { type: 'picture', kind, number, ms, ok, ... }     a picture that was ordered
//   { type: 'relaxation', kind, number, state, error?, reached }   where a relaxation is
//
// as engine/src/page-module-thread.js describes them. A relaxation that is shown says where
// it is after every step; the page is sent that at most once a tick, and always where it
// ends.
//
// If the thread fails, the run's worker is told, { type: 'thread-failed', error }: it holds
// the module, and starts another thread.
import { runPageModuleThread } from '../../engine/src/page-module-thread.js';

// Milliseconds between two frames of a relaxation sent to the page.
const TICK = 16;

onmessage = async ({ data: { thread, toPage } }) => {
  // The relaxation the page was last sent a frame of, and when.
  let shownNumber = null;
  let shownAt = 0;

  try {
    await runPageModuleThread(thread, {
      onPicture(picture) {
        toPage.postMessage({ type: 'picture', ...picture });
      },

      onRelaxation(relaxation) {
        const isOver = relaxation.state !== 'going';
        const isAnother = relaxation.number !== shownNumber;
        const timeToShow = performance.now() - shownAt > TICK;
        if (!isOver && !isAnother && !timeToShow) return;
        shownNumber = relaxation.number;
        shownAt = performance.now();
        toPage.postMessage({ type: 'relaxation', ...relaxation });
      },
    });
  } catch (error) {
    postMessage({ type: 'thread-failed', error: String(error?.message ?? error) });
  }
};
