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
//   module.stepRelaxation(), module.readRelaxation(), module.relaxationElectrons()
//
// A molecule is { numbers, positions, charge, unpaired }: atomic numbers, positions in bohr
// as a flat list (three numbers for each atom), and the number of unpaired electrons (null
// for the lowest the electron count allows). A calculator is the calculator of a frame of
// the engine, as the frame has it: { name: 'GFN2-xTB', settings: { ... } }.

// ---- what the module asks of its surroundings
//
// The module is built for WASI (wasm32-wasip1), because Rust's standard library needs a
// clock and axtb times its phases. It imports fourteen WASI calls. It has no files and no
// arguments: everything about files answers "there is none".
const WASI_OK = 0;
const WASI_BAD_FILE = 8;
const WASI_NO_SUCH_CALL = 52;
const STANDARD_OUTPUT = 1;
const STANDARD_ERROR = 2;
const CHARACTER_DEVICE = 2;

function wasiCalls(memoryOf) {
  const view = () => new DataView(memoryOf().buffer);
  const bytes = (address, length) => new Uint8Array(memoryOf().buffer, address, length);

  return {
    clock_time_get(_clock, _precision, resultAddress) {
      const nanoseconds = BigInt(Math.round(performance.now() * 1e6));
      view().setBigUint64(resultAddress, nanoseconds, true);
      return WASI_OK;
    },
    // Rust seeds its hash tables with this. Nothing the module computes depends on it.
    random_get(address, length) {
      crypto.getRandomValues(bytes(address, length));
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

// ---- the states and statuses the module answers with (engine/page/src/interface.rs)
const STATUS_OK = 0;
const STATUS_NOT_CONVERGED = 1;
const RELAXATION_STATES = ['going', 'converged', 'out_of_steps', 'failed'];

// How many numbers the header of an electronic structure has (engine/page/src/electrons.rs).
const ELECTRONS_HEADER = 6;

// An electronic structure from the flat list of numbers the module gives. The layout is
// described at the top of engine/page/src/electrons.rs. Functions go atom by atom and shell
// by shell: one for s, three for p (x, y, z), five for d (xy, yz, z2, xz, x2-y2).
//
// The fields are named as the page's drawing code reads them:
//   energy (Eh), charges, dipoles (3 per atom), quadrupoles (6 per atom),
//   eps (orbital energies, Eh), occ (electrons per orbital, 0..2), occAlpha (spin up, 0..1),
//   coeff (nmo x nao, orbital by orbital), nao, nmo, iterations,
//   shells: [{ atom, l, alpha, coeff }], the radial part of a shell being
//   sum_k coeff[k] exp(-alpha[k] r^2).
export function unpackElectrons(numbers) {
  const energy = numbers[0];
  const atomCount = numbers[1];
  const functionCount = numbers[2];
  const orbitalCount = numbers[3];
  const shellCount = numbers[4];
  const iterations = numbers[5];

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
  const coefficients = take(orbitalCount * functionCount);

  const shells = [];
  for (let index = 0; index < shellCount; index++) {
    const [atom, angularMomentum, gaussianCount] = take(3);
    const exponents = take(gaussianCount);
    const contractions = take(gaussianCount);
    shells.push({ atom, l: angularMomentum, alpha: exponents, coeff: contractions });
  }

  return {
    energy,
    charges,
    dipoles,
    quadrupoles,
    eps: orbitalEnergies,
    occ: occupations,
    occAlpha: occupationsUp,
    coeff: coefficients,
    nao: functionCount,
    nmo: orbitalCount,
    shells,
    iterations,
  };
}

// source: the bytes of the module, or a WebAssembly.Module compiled from them (making
// another instance of a compiled module is cheap).
export async function loadPageModule(source) {
  let exports = null;
  const imports = { wasi_snapshot_preview1: wasiCalls(() => exports.memory) };
  const made = await WebAssembly.instantiate(source, imports);
  // Given bytes, instantiate answers { module, instance }; given a module, the instance.
  const instance = made.instance ?? made;
  exports = instance.exports;

  const encoder = new TextEncoder();
  const decoder = new TextDecoder();

  // ---- into the module's memory, and out of it
  function writeText(text) {
    const encoded = encoder.encode(text);
    const address = exports.chemsim_alloc(encoded.length);
    new Uint8Array(exports.memory.buffer, address, encoded.length).set(encoded);
    return { address, length: encoded.length, bytes: encoded.length };
  }

  function writeNumbers(numbers) {
    const address = exports.chemsim_alloc(8 * numbers.length);
    new Float64Array(exports.memory.buffer, address, numbers.length).set(numbers);
    return { address, length: numbers.length, bytes: 8 * numbers.length };
  }

  function free(written) {
    exports.chemsim_free(written.address, written.bytes);
  }

  function readText(address, length) {
    return decoder.decode(new Uint8Array(exports.memory.buffer, address, length).slice());
  }

  // A copy: the module overwrites its numbers at the next call.
  function readNumbers() {
    const address = exports.numbers_ptr();
    const length = exports.numbers_len();
    return new Float64Array(exports.memory.buffer, address, length).slice();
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
  function withMolecule(molecule, calculator, use) {
    const numbers = writeNumbers(molecule.numbers);
    const positions = writeNumbers(molecule.positions);
    const calculatorText = writeText(JSON.stringify(calculator));
    // Negative: the lowest number of unpaired electrons the electron count allows.
    const unpaired = molecule.unpaired ?? -1;
    try {
      return guarded(() => use(numbers, positions, molecule.charge, unpaired, calculatorText));
    } finally {
      free(numbers);
      free(positions);
      free(calculatorText);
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
    electronicStructure(molecule, calculator, fresh = false) {
      const status = withMolecule(molecule, calculator, (numbers, positions, charge, unpaired, calculatorText) =>
        exports.electrons_compute(
          numbers.address, numbers.length, positions.address, charge, unpaired,
          calculatorText.address, calculatorText.length, fresh ? 1 : 0,
        ));
      if (status !== STATUS_OK) {
        return { ok: false, converged: status !== STATUS_NOT_CONVERGED, error: lastError() };
      }
      return { ok: true, converged: true, ...unpackElectrons(readNumbers()) };
    },

    // ---- 3. relaxation: a molecule goes downhill to the nearest minimum of its energy.
    // limits: { largestForce (Eh/bohr: the molecule has arrived when no component of the
    // force on any atom is larger), maxSteps, keepOrbitals (for relaxationElectrons) }.
    // Answers { state }, one of 'going', 'converged', 'out_of_steps', 'failed' (with error).
    startRelaxation(molecule, calculator, limits) {
      const state = withMolecule(molecule, calculator, (numbers, positions, charge, unpaired, calculatorText) =>
        exports.relax_start(
          numbers.address, numbers.length, positions.address, charge, unpaired,
          calculatorText.address, calculatorText.length,
          limits.largestForce, limits.maxSteps, limits.keepOrbitals ? 1 : 0,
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
      const numbers = readNumbers();
      const atomCount = numbers[3];
      return {
        steps: numbers[0],
        energy: numbers[1],
        largestForce: numbers[2],
        positions: numbers.slice(4, 4 + 3 * atomCount),
      };
    },

    // The electronic structure of the geometry the relaxation has reached (see
    // unpackElectrons), which was computed on the way. Null when there is none.
    relaxationElectrons() {
      const status = guarded(() => exports.relax_electrons());
      if (status !== STATUS_OK) return null;
      return unpackElectrons(readNumbers());
    },

    stopRelaxation() {
      guarded(() => exports.relax_stop());
    },
  };
}
