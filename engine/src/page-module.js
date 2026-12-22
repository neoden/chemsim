// The page's module (engine/chemsim_page.wasm) from JavaScript. Works in Node, in a page
// and in a worker.
//
// The module is Rust built to WebAssembly: the engine, relaxation and axtb behind a flat
// interface (engine/page/src/interface.rs). JavaScript can hand it only numbers, so text and
// lists of numbers go through its memory. This file does that, and nothing else: it decides
// nothing and computes nothing.
//
//   const module = await loadPageModule(bytes);
//
//   module.call('user', 'start', { scenario })          a method of the engine, by name
//   module.electronicStructure(molecule, calculator)    orbitals and multipoles of a molecule
//   module.startRelaxation(molecule, calculator, limits)
//   module.stepRelaxation(), module.readRelaxation()
//
// Those compute on the thread that calls them. The module can also compute pictures and
// relax molecules on two threads of its own, so that whoever holds the world does not wait:
//
//   const module = await loadPageModule(bytes, { startThread });
//
//   module.orderPicture('of_the_run', number, molecule, calculator)
//   module.orderRelaxation('shown', number, molecule, calculator, limits)
//
// An order comes back at once, and the module starts the thread it needs. A thread of
// WebAssembly is another instance of the same file over the same memory, in a worker of its
// own: `startThread(thread)` is asked to start that worker, and the worker hands `thread` to
// runPageModuleThread (page-module-thread.js), which is told of every picture and of every
// step of a relaxation. The memory is shared between the workers, which a browser allows
// only to a page that is cross-origin isolated (the two headers of app/_headers).
//
// A molecule is { numbers, positions, charge, unpaired }: atomic numbers, positions in bohr
// as a flat list (three numbers for each atom), and the number of unpaired electrons (null
// for the lowest the electron count allows). A calculator is the calculator of a frame of
// the engine, as the frame has it: { name: 'GFN2-xTB', settings: { ... } }.

// ---- what the module asks of its surroundings
//
// The module is built for WASI with threads (wasm32-wasip1-threads), because Rust's
// standard library needs a clock and threads, and axtb times its phases. It imports:
//   its memory, which every thread of it shares;
//   fourteen WASI calls. It has no files and no arguments: everything about files answers
//   "there is none";
//   `thread-spawn`, by which it starts a thread;
//   `picture_ready` and `relaxation_at`, by which a thread tells what it has computed.
const WASI_OK = 0;
const WASI_BAD_FILE = 8;
const WASI_NO_SUCH_CALL = 52;
const STANDARD_OUTPUT = 1;
const STANDARD_ERROR = 2;
const CHARACTER_DEVICE = 2;

// The memory is shared between threads. A browser does not write random bytes into shared
// memory or decode text from it directly: both go through a copy.
function wasiCalls(memory) {
  const view = () => new DataView(memory.buffer);
  const bytes = (address, length) => new Uint8Array(memory.buffer, address, length);

  return {
    clock_time_get(_clock, _precision, resultAddress) {
      const nanoseconds = BigInt(Math.round(performance.now() * 1e6));
      view().setBigUint64(resultAddress, nanoseconds, true);
      return WASI_OK;
    },
    // Rust seeds its hash tables with this. Nothing the module computes depends on it.
    random_get(address, length) {
      const random = new Uint8Array(length);
      crypto.getRandomValues(random);
      bytes(address, length).set(random);
      return WASI_OK;
    },
    environ_sizes_get(countAddress, sizeAddress) {
      view().setUint32(countAddress, 0, true);
      view().setUint32(sizeAddress, 0, true);
      return WASI_OK;
    },
    environ_get() {
      return WASI_OK;
    },
    // What the module prints (it should print nothing) goes to the console.
    fd_write(_file, vectorsAddress, vectorCount, writtenAddress) {
      const data = view();
      let text = '';
      let total = 0;
      for (let index = 0; index < vectorCount; index++) {
        const address = data.getUint32(vectorsAddress + 8 * index, true);
        const length = data.getUint32(vectorsAddress + 8 * index + 4, true);
        text += new TextDecoder().decode(bytes(address, length).slice());
        total += length;
      }
      if (text.trim()) console.warn('[chemsim module]', text.trimEnd());
      data.setUint32(writtenAddress, total, true);
      return WASI_OK;
    },
    fd_fdstat_get(file, resultAddress) {
      if (file !== STANDARD_OUTPUT && file !== STANDARD_ERROR) return WASI_BAD_FILE;
      bytes(resultAddress, 24).fill(0);
      view().setUint8(resultAddress, CHARACTER_DEVICE);
      return WASI_OK;
    },
    // No directory was opened for the module: asking for the first one says so.
    fd_prestat_get() {
      return WASI_BAD_FILE;
    },
    fd_prestat_dir_name() {
      return WASI_BAD_FILE;
    },
    fd_filestat_get() {
      return WASI_BAD_FILE;
    },
    fd_read() {
      return WASI_BAD_FILE;
    },
    fd_close() {
      return WASI_BAD_FILE;
    },
    path_open() {
      return WASI_NO_SUCH_CALL;
    },
    sched_yield() {
      return WASI_OK;
    },
    proc_exit(code) {
      throw new Error(`the chemsim module exited with code ${code}`);
    },
  };
}

// ---- the memory the module asks for
//
// A WebAssembly file lists what it imports. For its memory it says how many pages (64 KiB
// each) it starts with and how many it may grow to, and the memory it is given must fit
// that. The two numbers are read from the file itself, so that nothing here has to be kept
// in step with how the module was linked.
const SECTION_OF_IMPORTS = 2;
const IMPORTED_FUNCTION = 0;
const IMPORTED_TABLE = 1;
const IMPORTED_MEMORY = 2;
const IMPORTED_GLOBAL = 3;
const HAS_A_MAXIMUM = 1;

function memoryAskedFor(bytes) {
  // After the four bytes that say "WebAssembly" and the four of its version.
  let at = 8;

  const readByte = () => bytes[at++];
  // A whole number as WebAssembly writes it: seven bits in a byte, the lowest first, and
  // the eighth bit says that another byte follows.
  const readNumber = () => {
    let value = 0;
    let scale = 1;
    for (;;) {
      const byte = readByte();
      value += (byte & 0x7f) * scale;
      scale *= 128;
      if ((byte & 0x80) === 0) return value;
    }
  };
  const skipName = () => {
    const length = readNumber();
    at += length;
  };
  const readLimits = () => {
    const flags = readByte();
    const initial = readNumber();
    const maximum = flags & HAS_A_MAXIMUM ? readNumber() : null;
    return { initial, maximum };
  };

  while (at < bytes.length) {
    const section = readByte();
    const sectionLength = readNumber();
    const nextSection = at + sectionLength;
    if (section !== SECTION_OF_IMPORTS) {
      at = nextSection;
      continue;
    }
    const importCount = readNumber();
    for (let index = 0; index < importCount; index++) {
      // From which module, and under which name.
      skipName();
      skipName();
      const kind = readByte();
      if (kind === IMPORTED_MEMORY) {
        return readLimits();
      } else if (kind === IMPORTED_FUNCTION) {
        readNumber();
      } else if (kind === IMPORTED_TABLE) {
        readByte();
        readLimits();
      } else if (kind === IMPORTED_GLOBAL) {
        readByte();
        readByte();
      } else {
        throw new Error(`the chemsim module imports something of kind ${kind}, which is not read here`);
      }
    }
    break;
  }
  throw new Error('the chemsim module imports no memory: it was not built with threads');
}

// The module compiled, with the memory it asks for. Made once from the bytes of the file;
// every instance is made from it (making another instance of a compiled module is cheap).
export async function preparePageModule(source) {
  const bytes = new Uint8Array(source);
  const compiled = await WebAssembly.compile(bytes);
  return { compiled, memoryAsked: memoryAskedFor(bytes) };
}

// An instance of the module over `memory`: the first, or a thread.
//   startThread(startArgument)  called by the module when it starts a thread; answers the
//                               number of the thread, or a negative number if it cannot
//   pictureReady, relaxationAt  called by the module on the threads that compute
export async function instantiateOver(compiled, memory, { startThread, pictureReady, relaxationAt }) {
  const imports = {
    env: { memory },
    wasi_snapshot_preview1: wasiCalls(memory),
    wasi: { 'thread-spawn': startThread },
    chemsim: { picture_ready: pictureReady, relaxation_at: relaxationAt },
  };
  const instance = await WebAssembly.instantiate(compiled, imports);
  return instance.exports;
}

// ---- out of the module's memory
// Copies: the memory is shared, and the module overwrites what it leaves at the next call.
const decoder = new TextDecoder();
const encoder = new TextEncoder();

export function textAt(memory, address, length) {
  return decoder.decode(new Uint8Array(memory.buffer, address, length).slice());
}

export function numbersAt(memory, address, length) {
  return new Float64Array(memory.buffer, address, length).slice();
}

// ---- the states and statuses the module answers with (engine/page/src/interface.rs)
export const STATUS_OK = 0;
export const STATUS_NOT_CONVERGED = 1;
export const RELAXATION_STATES = ['going', 'converged', 'out_of_steps', 'failed'];
// What a picture is of: a molecule at rest, or a frame of the run. And how much of a
// relaxation is told of: where the molecule is after every step, or only where it arrives.
export const PICTURE_KINDS = ['at_rest', 'of_the_run'];
export const RELAXATION_KINDS = ['shown', 'hidden'];

// How many numbers the header of an electronic structure has (engine/page/src/electrons.rs).
const ELECTRONS_HEADER = 9;

// What a level does between atoms, in the words of the engine (Character in
// engine/core/src/electrons.rs), by the number the module gives.
export const LEVEL_CHARACTERS = ['bonding', 'antibonding', 'bonding and antibonding', 'nonbonding'];

// What a picture can be asked to have beside the orbitals (Also in
// engine/page/src/electrons.rs). Each takes time to work out: ask for what is shown.
//   bondOrders    true: the bond order of each two atoms (Mayer)
//   sharesOn      [first, second], two lists of places of atoms (the second may be empty):
//                 of every level, its share on each of the two sets of atoms and the
//                 overlap of the two sets in it
//   levelInFull   a level, to be told what it is made of: its place among the levels, the
//                 lowest being 0, or 'homo' (the highest with electrons) or 'lumo' (the
//                 lowest with room)
// also: an object with some of these, or nothing. Answers the JSON text the module takes.
function writtenForModule(also) {
  const asked = {};
  if (also?.bondOrders) asked.bond_orders = true;
  if (also?.sharesOn) asked.shares_on = also.sharesOn;
  const level = also?.levelInFull;
  const isAPlace = Number.isInteger(level) && level >= 0;
  if (isAPlace || level === 'homo' || level === 'lumo') asked.level_in_full = level;
  return JSON.stringify(asked);
}

// An electronic structure from the flat list of numbers the module gives. The layout is
// described at the top of engine/page/src/electrons.rs. Functions go atom by atom and shell
// by shell: one for s, three for p (x, y, z), five for d (xy, yz, z2, xz, x2-y2).
//
// The fields are named as the page's drawing code reads them:
//   energy (Eh), charges, dipoles (3 per atom), quadrupoles (6 per atom),
//   eps (the energies of the levels, Eh), occ (the electrons in each level), occAlpha (those
//   of them with spin up),
//   spin (which electrons each level is for: SPIN_BOTH, a level for both spins, which holds
//   0..2; SPIN_UP or SPIN_DOWN, a level of one spin, which holds 0..1: so it is where the
//   two spins have levels of their own, g-xTB with unpaired electrons, and there are then
//   twice as many levels as functions),
//   coeff (nmo x nao, level by level), nao, nmo (the number of levels), iterations,
//   shells: [{ atom, l, alpha, coeff }], the radial part of a shell being
//   sum_k coeff[k] exp(-alpha[k] r^2);
//   bondOrders (atoms x atoms, row by row), or null when they were not asked for;
//   sharesOn, or null when it was not asked for: of every level, as the engine reads it
//     (Mulliken's way), { first, second, between }: its share on the first set of atoms
//     that was asked about, on the second, and the overlap of the two sets in it (above
//     zero: the level holds them together; below: it pushes them apart);
//   levelInFull, or null when no level was asked for: what one level is made of, as the
//     engine answers the query `orbital`:
//       level              its place among the levels, the lowest being 0
//       principalOfShell   the principal number of each shell: 2 for 2p
//       shareOfShell       the share of each shell in the level; they add up to one
//       character          a word of LEVEL_CHARACTERS
//       pairs              the pairs of atoms it holds together or pushes apart:
//                          [{ first, second, overlap }], the strongest first; first and
//                          second are places among the atoms. Pairs with an overlap below
//                          0.1 either way are left out.
export const SPIN_BOTH = 0;
export const SPIN_UP = 1;
export const SPIN_DOWN = 2;

export function unpackElectrons(numbers) {
  const energy = numbers[0];
  const atomCount = numbers[1];
  const functionCount = numbers[2];
  const orbitalCount = numbers[3];
  const shellCount = numbers[4];
  const iterations = numbers[5];
  const hasBondOrders = numbers[6] === 1;
  const hasSharesOn = numbers[7] === 1;
  const levelInFullPlace = numbers[8] - 1;

  let position = ELECTRONS_HEADER;
  const take = (count) => {
    const taken = numbers.slice(position, position + count);
    position += count;
    return taken;
  };

  const charges = take(atomCount);
  const dipoles = take(3 * atomCount);
  const quadrupoles = take(6 * atomCount);
  const orbitalEnergies = take(orbitalCount);
  const occupations = take(orbitalCount);
  const occupationsUp = take(orbitalCount);
  const spins = take(orbitalCount);
  const coefficients = take(orbitalCount * functionCount);

  const shells = [];
  for (let index = 0; index < shellCount; index++) {
    const [atom, angularMomentum, gaussianCount] = take(3);
    const exponents = take(gaussianCount);
    const contractions = take(gaussianCount);
    shells.push({ atom, l: angularMomentum, alpha: exponents, coeff: contractions });
  }
  const bondOrders = hasBondOrders ? take(atomCount * atomCount) : null;

  let sharesOn = null;
  if (hasSharesOn) {
    const first = take(orbitalCount);
    const second = take(orbitalCount);
    const between = take(orbitalCount);
    sharesOn = { first, second, between };
  }

  let levelInFull = null;
  if (levelInFullPlace >= 0) {
    const principalOfShell = take(shellCount);
    const shareOfShell = take(shellCount);
    const [characterNumber, pairCount] = take(2);
    const pairs = [];
    for (let pair = 0; pair < pairCount; pair++) {
      const [first, second, overlap] = take(3);
      pairs.push({ first, second, overlap });
    }
    levelInFull = {
      level: levelInFullPlace,
      principalOfShell,
      shareOfShell,
      character: LEVEL_CHARACTERS[characterNumber],
      pairs,
    };
  }

  return {
    energy,
    charges,
    dipoles,
    quadrupoles,
    eps: orbitalEnergies,
    occ: occupations,
    occAlpha: occupationsUp,
    spin: spins,
    coeff: coefficients,
    nao: functionCount,
    nmo: orbitalCount,
    shells,
    iterations,
    bondOrders,
    sharesOn,
    levelInFull,
  };
}

// Where a relaxation is, from the flat list of numbers the module gives:
// { steps, energy (Eh), largestForce (Eh/bohr), positions (bohr, flat) }.
export function unpackRelaxation(numbers) {
  const atomCount = numbers[3];
  return {
    steps: numbers[0],
    energy: numbers[1],
    largestForce: numbers[2],
    positions: numbers.slice(4, 4 + 3 * atomCount),
  };
}

// source: the bytes of the module, or what preparePageModule made of them.
// startThread(thread): starts a worker that hands `thread` to runPageModuleThread. Not
// given, the module has no threads: an order for a picture or a relaxation is refused.
// thread: { compiled, memory, threadId, startArgument, of }, with `of` saying what the
// thread is for: 'pictures' or 'relaxations'.
export async function loadPageModule(source, { startThread = null } = {}) {
  const prepared = source.compiled ? source : await preparePageModule(source);
  const { compiled, memoryAsked } = prepared;
  const memory = new WebAssembly.Memory({
    initial: memoryAsked.initial,
    maximum: memoryAsked.maximum,
    shared: true,
  });

  // The module starts a thread from inside a call that orders something: which one says
  // what the thread is for.
  let startingThreadOf = null;
  let lastThreadId = 0;
  const NO_THREAD = -1;
  // Why the last thread could not be started, for whoever ordered what needed it.
  let whyNoThread = '';

  const exports = await instantiateOver(compiled, memory, {
    // Nothing may be thrown from here: the module is in the middle of a call, and would be
    // left as it stands. A thread that cannot be started is answered with NO_THREAD, and
    // the module then says so itself.
    startThread(startArgument) {
      if (!startThread) {
        whyNoThread = 'the module was loaded without a way to start threads';
        return NO_THREAD;
      }
      const threadId = ++lastThreadId;
      try {
        startThread({ compiled, memory, threadId, startArgument, of: startingThreadOf });
      } catch (error) {
        whyNoThread = String(error?.message ?? error);
        return NO_THREAD;
      }
      return threadId;
    },
    // Called on the threads that compute, which are other instances.
    pictureReady() {},
    relaxationAt() {},
  });

  // ---- into the module's memory, and out of it
  function writeText(text) {
    const encoded = encoder.encode(text);
    const address = exports.chemsim_alloc(encoded.length);
    new Uint8Array(memory.buffer, address, encoded.length).set(encoded);
    return { address, length: encoded.length, bytes: encoded.length };
  }

  function writeNumbers(numbers) {
    const address = exports.chemsim_alloc(8 * numbers.length);
    new Float64Array(memory.buffer, address, numbers.length).set(numbers);
    return { address, length: numbers.length, bytes: 8 * numbers.length };
  }

  function free(written) {
    exports.chemsim_free(written.address, written.bytes);
  }

  function readText(address, length) {
    return textAt(memory, address, length);
  }

  function readNumbers() {
    return numbersAt(memory, exports.numbers_ptr(), exports.numbers_len());
  }

  function lastError() {
    return readText(exports.error_ptr(), exports.error_len());
  }

  // Runs a call of the module. A panic inside it stops the module for good: WebAssembly
  // reports it as a trap, and what the panic said is in the module's error. The error
  // thrown here has `trapped`: whoever catches it must load the module anew.
  function guarded(run) {
    try {
      return run();
    } catch (trap) {
      const said = lastError();
      const error = new Error(said ? `${trap.message}: ${said}` : trap.message);
      error.trapped = true;
      throw error;
    }
  }

  // Writes a molecule and a calculator, runs `use` with their addresses, and frees them.
  // also: what a picture is asked to have beside the orbitals (see writtenForModule); its
  // text is written too and handed to `use` last.
  function withMolecule(molecule, calculator, use, also = null) {
    const numbers = writeNumbers(molecule.numbers);
    const positions = writeNumbers(molecule.positions);
    const calculatorText = writeText(JSON.stringify(calculator));
    const alsoText = writeText(writtenForModule(also));
    // Negative: the lowest number of unpaired electrons the electron count allows.
    const unpaired = molecule.unpaired ?? -1;
    try {
      return guarded(() => use(numbers, positions, molecule.charge, unpaired, calculatorText, alsoText));
    } finally {
      free(numbers);
      free(positions);
      free(calculatorText);
      free(alsoText);
    }
  }

  // Runs a call that may start a thread of `what`: 'pictures' or 'relaxations'. If the
  // thread it needs could not be started, that is thrown, with the reason.
  function withThreadOf(what, order) {
    startingThreadOf = what;
    whyNoThread = '';
    let status;
    try {
      status = order();
    } finally {
      startingThreadOf = null;
    }
    if (status !== STATUS_OK) {
      const said = lastError();
      throw new Error(whyNoThread ? `${said} (${whyNoThread})` : said);
    }
  }

  function relaxationState(number) {
    const state = RELAXATION_STATES[number];
    if (state === 'failed') return { state, error: lastError() };
    return { state };
  }

  return {
    // ---- 1. the run: a method of the engine, by name. Answers with its reply, or with a
    // refusal: { error, consequence, ... }. The methods are described by the engine itself:
    // call(…, 'describe', {}) lists them.
    call(caller, method, methodArguments = {}) {
      const callerText = writeText(caller);
      const methodText = writeText(method);
      const argumentsText = writeText(JSON.stringify(methodArguments));
      try {
        const length = guarded(() =>
          exports.engine_call(
            callerText.address, callerText.length,
            methodText.address, methodText.length,
            argumentsText.address, argumentsText.length,
          ));
        return JSON.parse(readText(exports.answer_ptr(), length));
      } finally {
        free(callerText);
        free(methodText);
        free(argumentsText);
      }
    },

    // The tools of the engine as its MCP server lists them: [{ name, description,
    // inputSchema, ... }]. For showing them to an agent some other way than MCP.
    tools() {
      const length = guarded(() => exports.engine_tools());
      return JSON.parse(readText(exports.answer_ptr(), length));
    },

    // ---- 2. electronic structure of a molecule where its atoms are. Answers
    // { ok: true, converged: true, ...the electronic structure (see unpackElectrons) }, or
    // { ok: false, converged, error }: converged is false when it was the electrons that did
    // not settle, which a higher electronic temperature may cure.
    // fresh: start from scratch and not from the electrons computed before.
    // also: what to work out beside the orbitals (see writtenForModule); nothing unless said.
    electronicStructure(molecule, calculator, fresh = false, also = null) {
      const status = withMolecule(molecule, calculator, (numbers, positions, charge, unpaired, calculatorText, alsoText) =>
        exports.electrons_compute(
          numbers.address, numbers.length, positions.address, charge, unpaired,
          calculatorText.address, calculatorText.length, fresh ? 1 : 0,
          alsoText.address, alsoText.length,
        ), also);
      if (status !== STATUS_OK) {
        return { ok: false, converged: status !== STATUS_NOT_CONVERGED, error: lastError() };
      }
      return { ok: true, converged: true, ...unpackElectrons(readNumbers()) };
    },

    // ---- 3. relaxation: a molecule goes downhill to the nearest minimum of its energy.
    // limits: { largestForce (Eh/bohr: the molecule has arrived when no component of the
    // force on any atom is larger), maxSteps }.
    // Answers { state }, one of 'going', 'converged', 'out_of_steps', 'failed' (with error).
    startRelaxation(molecule, calculator, limits) {
      const state = withMolecule(molecule, calculator, (numbers, positions, charge, unpaired, calculatorText) =>
        exports.relax_start(
          numbers.address, numbers.length, positions.address, charge, unpaired,
          calculatorText.address, calculatorText.length,
          limits.largestForce, limits.maxSteps,
        ));
      return relaxationState(state);
    },

    // One step. Answers as startRelaxation.
    stepRelaxation() {
      return relaxationState(guarded(() => exports.relax_step()));
    },

    // Where the relaxation is: { steps, energy (Eh), largestForce (Eh/bohr), positions
    // (bohr, flat) }. Null when no relaxation was started.
    readRelaxation() {
      const status = guarded(() => exports.relax_read());
      if (status !== STATUS_OK) return null;
      return unpackRelaxation(readNumbers());
    },

    stopRelaxation() {
      guarded(() => exports.relax_stop());
    },

    // ---- 4. pictures and relaxations on threads of the module's own
    // An order comes back at once; what is computed goes to whoever the thread's worker
    // tells (page-module-thread.js). `number` is the caller's own, from 1 on, and comes
    // back with the result.

    // Orders the picture of a molecule: its electronic structure, as electronicStructure
    // gives it. kind: 'at_rest' or 'of_the_run'. An order of the same kind that has not
    // been begun is replaced, and a molecule at rest is computed before a frame of the run.
    // also: as for electronicStructure.
    orderPicture(kind, number, molecule, calculator, fresh = false, also = null) {
      withThreadOf('pictures', () =>
        withMolecule(molecule, calculator, (numbers, positions, charge, unpaired, calculatorText, alsoText) =>
          exports.picture_order(
            PICTURE_KINDS.indexOf(kind), number,
            numbers.address, numbers.length, positions.address, charge, unpaired,
            calculatorText.address, calculatorText.length, fresh ? 1 : 0,
            alsoText.address, alsoText.length,
          ), also));
    },

    // Takes back the order of this kind that waits, if it has not been begun. Answers its
    // number, or null if none waited.
    takeBackPicture(kind) {
      const number = guarded(() => exports.picture_take_back(PICTURE_KINDS.indexOf(kind)));
      return number === 0 ? null : number;
    },

    // The picture that is being computed: { kind, number }, or null.
    pictureInHand() {
      const kind = guarded(() => exports.picture_in_hand_kind());
      if (kind < 0) return null;
      return { kind: PICTURE_KINDS[kind], number: exports.picture_in_hand_number() };
    },

    // The thread of pictures has ended in a failure (its worker says so): the picture it
    // had in hand went with it. The orders that wait are computed by the thread that
    // startPictureThread, or the next order, starts.
    pictureThreadIsGone() {
      guarded(() => exports.picture_thread_gone());
    },

    startPictureThread() {
      withThreadOf('pictures', () => guarded(() => exports.picture_thread_start()));
    },

    // Orders the relaxation of a molecule: it waits behind the ones ordered before it.
    // kind: 'shown' (where the molecule is after every step is told) or 'hidden' (only
    // where it arrives). limits: as for startRelaxation.
    orderRelaxation(kind, number, molecule, calculator, limits) {
      withThreadOf('relaxations', () =>
        withMolecule(molecule, calculator, (numbers, positions, charge, unpaired, calculatorText) =>
          exports.relaxation_order(
            RELAXATION_KINDS.indexOf(kind), number,
            numbers.address, numbers.length, positions.address, charge, unpaired,
            calculatorText.address, calculatorText.length,
            limits.largestForce, limits.maxSteps,
          )));
    },

    // Calls off a relaxation by its number, whether it waits or is going: nothing more is
    // told of it. Answers whether there was such a relaxation.
    cancelRelaxation(number) {
      return guarded(() => exports.relaxation_cancel(number)) === 1;
    },

    // The number of the relaxation that is going, or null.
    relaxationInHand() {
      const number = guarded(() => exports.relaxation_in_hand());
      return number === 0 ? null : number;
    },

    // As pictureThreadIsGone and startPictureThread, for the thread of relaxations.
    relaxationThreadIsGone() {
      guarded(() => exports.relaxation_thread_gone());
    },

    startRelaxationThread() {
      withThreadOf('relaxations', () => guarded(() => exports.relaxation_thread_start()));
    },
  };
}
