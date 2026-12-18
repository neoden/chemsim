// The page's module (engine/chemsim_page.wasm) for the tools and checks that run in Node:
// the electronic structure of a molecule, and its relaxation, as the page gets them.
//
//   const calculator = await openCalculator();
//   calculator.compute({ numbers, positions, charge, etemp, solvent, unpaired })
//   calculator.relax({ numbers, positions, charge, etemp, solvent, unpaired }, { largestForce, maxSteps })
//
// Positions are in bohr, flat (three numbers for each atom); energies in hartree.
import { readFileSync } from 'node:fs';
import { loadPageModule } from '../engine/src/page-module.js';

const MODULE_URL = new URL('../engine/chemsim_page.wasm', import.meta.url);

// GFN2-xTB at axtb's default accuracy, as the page computes a molecule at rest. etemp: the
// electronic temperature in kelvin, 300 unless said. solvent: the medium, as the engine
// names it; vacuum unless said.
function calculatorOf(request) {
  return {
    name: 'GFN2-xTB',
    settings: {
      scf_accuracy: 1,
      electronic_temperature: { unit: 'K', amount: request.etemp ?? 300 },
      solvent: request.solvent ?? null,
    },
  };
}

function moleculeOf(request) {
  return {
    numbers: request.numbers,
    positions: request.positions,
    charge: request.charge ?? 0,
    unpaired: request.unpaired ?? null,
  };
}

export async function openCalculator() {
  const module = await loadPageModule(readFileSync(MODULE_URL));

  return {
    // The electronic structure of a molecule where its atoms are: { ok: true, energy,
    // charges, dipoles, quadrupoles, eps, occ, occAlpha, coeff, nao, nmo, shells, iterations },
    // or { ok: false, converged, error }. unpaired: the number of unpaired electrons; not
    // given: the lowest the electron count allows.
    compute(request) {
      return module.electronicStructure(moleculeOf(request), calculatorOf(request));
    },

    // Takes a molecule to the nearest minimum of its energy. Answers { converged, steps,
    // energy, largestForce, positions }; with `failed` and `error` when it ran into
    // something that cannot be computed.
    relax(request, limits = {}) {
      const asked = {
        largestForce: limits.largestForce ?? 5e-5,
        maxSteps: limits.maxSteps ?? 600,
        keepOrbitals: false,
      };
      let answer = module.startRelaxation(moleculeOf(request), calculatorOf(request), asked);
      while (answer.state === 'going') answer = module.stepRelaxation();
      const reached = module.readRelaxation();
      module.stopRelaxation();
      const result = { converged: answer.state === 'converged', ...reached };
      if (answer.state === 'failed') {
        result.failed = true;
        result.error = answer.error;
      }
      return result;
    },
  };
}
