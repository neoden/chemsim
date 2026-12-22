// A saved experiment of the page, run in the engine without the page: it must come to the
// same end. tests/save-check.html writes the file of the experiment and what the page found
// at the end of its run (tests/out/saved-experiment.json, saved-expected.json); this runs
// the file with `chemsim run` and compares where the atoms are and the energy.
//   node tests/run-browser.mjs save-check.html && node tests/save-headless.mjs
// The page and the command line are two builds of the engine, so the two runs agree within
// the accuracy of the calculation and not to the last bit.
import { execFileSync } from 'node:child_process';
import { existsSync, readFileSync } from 'node:fs';

const out = new URL('./out/', import.meta.url);
const engine = new URL('../engine/target/release/chemsim', import.meta.url).pathname;
const file = new URL('saved-experiment.json', out).pathname;
const frameFile = new URL('saved-frame.json', out).pathname;

// How far the two builds may be apart at the end of a run of a few hundred femtoseconds.
const POSITIONS_WITHIN_BOHR = 1e-8;
const ENERGY_WITHIN_HARTREE = 1e-9;

if (!existsSync(engine)) {
  console.log(`no engine at ${engine}: build it with "cargo build --release" in engine/`);
  process.exit(1);
}
if (!existsSync(file)) {
  console.log('no saved experiment: run "node tests/run-browser.mjs save-check.html" first');
  process.exit(1);
}

const expected = JSON.parse(readFileSync(new URL('saved-expected.json', out)));
const said = execFileSync(engine, ['run', file, '--ask', '{"query":"energy"}', '--frame', frameFile], { encoding: 'utf8' });
const frame = JSON.parse(readFileSync(frameFile));
const answerLine = said.split('\n').find((line) => line.startsWith('{"query":"energy"}'));
const energy = JSON.parse(answerLine.slice(answerLine.indexOf('->') + 2)).answer;

const positions = frame.positions.amount.flat();
let farthest = 0;
positions.forEach((value, place) => {
  farthest = Math.max(farthest, Math.abs(value - expected.positions[place]));
});
const energyApart = Math.abs(energy.total.amount - expected.total);
const time = frame.at.time.amount;

const checks = [
  [`the run ends at the same time: ${time} fs (the page: ${expected.time} fs)`, time === expected.time],
  [`the atoms are within ${farthest.toExponential(1)} bohr of where the page had them`, farthest < POSITIONS_WITHIN_BOHR],
  [`the total energy is within ${energyApart.toExponential(1)} Eh of the page's`, energyApart < ENERGY_WITHIN_HARTREE],
];
let wrong = 0;
for (const [text, good] of checks) {
  console.log(`${good ? 'ok   ' : 'WRONG'} ${text}`);
  if (!good) wrong += 1;
}
process.exit(wrong ? 1 : 0);
