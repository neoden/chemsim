// A thread of the page's module, from JavaScript: what a worker runs to become one.
//
// The module starts its threads itself (see page-module.js): whoever loaded it is asked to
// start a worker and hand it `thread`. That worker calls
//
//   await runPageModuleThread(thread, { onPicture, onRelaxation });
//
// which makes an instance of the module over the memory all its threads share, and enters
// the thread. The call does not come back while the thread lives: it waits inside the
// module for orders, and the worker receives no messages meanwhile. What the thread
// computes comes out through the two functions, called on this thread:
//
//   onPicture(picture)        a picture that was ordered: { kind, number, ms } with what
//                             module.electronicStructure answers: { ok: true, converged:
//                             true, ...the electronic structure }, or { ok: false,
//                             converged, error }. kind: 'at_rest' or 'of_the_run'.
//                             ms: how long the calculation took.
//   onRelaxation(relaxation)  where a relaxation is: { kind, number, state, error?,
//                             reached }. kind: 'shown' or 'hidden'. state: 'going',
//                             'converged', 'out_of_steps' or 'failed' (with error).
//                             reached: { steps, energy, largestForce, positions }, or null
//                             if the relaxation could not even be started.
//
// If the thread fails (a panic in Rust stops it for good), the call throws, with what the
// panic said in the message. Whoever holds the module then says so to it
// (module.pictureThreadIsGone or relaxationThreadIsGone), and the next thread is started
// with the next order.
import {
  instantiateOver, numbersAt, textAt, unpackElectrons, unpackRelaxation,
  PICTURE_KINDS, RELAXATION_KINDS, RELAXATION_STATES, STATUS_OK, STATUS_NOT_CONVERGED,
} from './page-module.js';

const NO_THREAD = -1;

export async function runPageModuleThread({ compiled, memory, threadId, startArgument }, { onPicture, onRelaxation }) {
  const exports = await instantiateOver(compiled, memory, {
    // A thread of the module starts no threads.
    startThread: () => NO_THREAD,

    pictureReady(kind, number, status, address, length, milliseconds) {
      const picture = { kind: PICTURE_KINDS[kind], number, ms: milliseconds };
      if (status === STATUS_OK) {
        const electrons = unpackElectrons(numbersAt(memory, address, length));
        onPicture({ ...picture, ok: true, converged: true, ...electrons });
      } else {
        const error = textAt(memory, address, length);
        onPicture({ ...picture, ok: false, converged: status !== STATUS_NOT_CONVERGED, error });
      }
    },

    relaxationAt(kind, number, state, numbersAddress, count, errorAddress, errorLength) {
      const relaxation = {
        kind: RELAXATION_KINDS[kind],
        number,
        state: RELAXATION_STATES[state],
        reached: count > 0 ? unpackRelaxation(numbersAt(memory, numbersAddress, count)) : null,
      };
      if (relaxation.state === 'failed') relaxation.error = textAt(memory, errorAddress, errorLength);
      onRelaxation(relaxation);
    },
  });

  try {
    exports.wasi_thread_start(threadId, startArgument);
  } catch (trap) {
    // What the panic said is this thread's own error in the module.
    const said = textAt(memory, exports.error_ptr(), exports.error_len());
    throw new Error(said ? `${trap.message}: ${said}` : trap.message);
  }
}
