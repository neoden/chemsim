// The committed module is the one built from the sources here:  node engine/tests/module.test.mjs
// engine/chemsim_page.json records what engine/build.sh built it from. This fails when the module
// was replaced without the build, when the engine, relaxation, the module's own code, the lock
// file, the pinned toolchain or the build script changed since, or when the axtb submodule points to another commit: in the last
// two cases run engine/build.sh and commit the module with its record.
import { current, recorded, sourceFiles } from '../cli/module-info.mjs';
import { relative } from 'node:path';
import { fileURLToPath } from 'node:url';

const was = recorded(), now = current();
let failed = 0, checked = 0;
const ok = (cond, what, why) => { checked++; console.log(`${cond ? '  ok ' : 'FAIL '} ${what}`); if (!cond) { failed++; console.log(`      ${why}`); } };

if (!was) {
  ok(false, 'engine/chemsim_page.json is there', 'run engine/build.sh: it builds the module and records what from');
} else {
  ok(now.module_sha256 === was.module_sha256, `the module is the one recorded (${was.module_sha256.slice(0, 16)}…, ${was.rustc})`,
    `engine/chemsim_page.wasm is ${now.module_sha256.slice(0, 16)}…: it was put there without engine/build.sh`);
  const engine = fileURLToPath(new URL('../', import.meta.url));
  ok(now.sources_sha256 === was.sources_sha256, 'its sources have not changed since it was built',
    `one of ${sourceFiles().map((f) => relative(engine, f)).join(', ')} changed: run engine/build.sh`);
  if (now.axtb_commit === null) console.log('  --   the axtb commit is not checked: no git here');
  else ok(now.axtb_commit === was.axtb_commit, `axtb is the commit it was built from (${was.axtb_commit.slice(0, 12)})`,
    `engine/third_party/axtb now points to ${now.axtb_commit.slice(0, 12)}: run engine/build.sh`);
}

console.log(failed ? `\n${failed} of ${checked} checks failed` : `\n${checked} checks passed`);
process.exit(failed ? 1 : 0);
