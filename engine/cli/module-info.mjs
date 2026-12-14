// What the committed module (engine/xtb_wasm.wasm) was built from, in engine/xtb_wasm.json.
//   node engine/cli/module-info.mjs --write   records it (engine/build.sh does this after a build)
//   node engine/cli/module-info.mjs           prints what is recorded against what is here now
// engine/tests/module.test.mjs fails when the two differ: the module is no longer the one
// recorded, or the sources it is built from changed and it was not rebuilt.
import { createHash } from 'node:crypto';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync, readdirSync, statSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, relative } from 'node:path';

const engine = fileURLToPath(new URL('../', import.meta.url));
const root = join(engine, '..'), wrapper = join(engine, 'xtb-wasm'), axtb = join(engine, 'third_party/axtb');
export const MANIFEST = join(engine, 'xtb_wasm.json');

const sha256 = (data) => createHash('sha256').update(data).digest('hex');
const tree = (dir) => readdirSync(dir).sort().flatMap((f) => (statSync(join(dir, f)).isDirectory() ? tree(join(dir, f)) : [join(dir, f)]));

// The files that decide the module, apart from axtb: the workspace with its profile and lock
// file, the pinned toolchain, the wrapper, and the build script with its rustc wrapper.
// (xtb-wasm/.cargo/config.toml sets the native build only.)
export function sourceFiles() {
  return [join(engine, 'Cargo.toml'), join(engine, 'Cargo.lock'), join(engine, 'rust-toolchain.toml'), join(engine, 'build.sh'),
    join(wrapper, 'Cargo.toml'), join(wrapper, 'rustc-remap.sh'), ...tree(join(wrapper, 'src'))];
}

export function sourcesHash() {
  const h = createHash('sha256');
  for (const f of sourceFiles()) h.update(relative(engine, f)).update('\0').update(readFileSync(f)).update('\0');
  return h.digest('hex');
}

const git = (args, cwd = root) => { try { return execFileSync('git', args, { cwd, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] }).trim(); } catch { return null; } };

// The axtb commit the repository points to (its gitlink), which needs no checkout of the submodule.
export function axtbRecorded() {
  const line = git(['ls-files', '-s', relative(root, axtb)]);
  return line ? line.split(/\s+/)[1] : null;
}

// What is here now.
export function current() {
  const wasm = readFileSync(join(engine, 'xtb_wasm.wasm'));
  return { module_sha256: sha256(wasm), module_bytes: wasm.length, sources_sha256: sourcesHash(), axtb_commit: axtbRecorded() };
}

export const recorded = () => (existsSync(MANIFEST) ? JSON.parse(readFileSync(MANIFEST, 'utf8')) : null);

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (process.argv.includes('--write')) {
    // the build used the checkout of the submodule: it must be the commit the repository points to, unchanged
    const checkout = git(['rev-parse', 'HEAD'], axtb);
    const dirty = git(['status', '--porcelain'], axtb);
    const now = current();
    if (!checkout) throw new Error('engine/third_party/axtb is not checked out: git submodule update --init');
    if (checkout !== now.axtb_commit) throw new Error(`engine/third_party/axtb is at ${checkout}, the repository points to ${now.axtb_commit}: commit the submodule first, or check out that commit`);
    if (dirty) throw new Error('engine/third_party/axtb has local changes: the module would not be built from a recorded commit');
    const rustc = execFileSync('rustc', ['--version'], { cwd: wrapper, encoding: 'utf8' }).trim();
    const info = { comment: 'written by engine/build.sh: what engine/xtb_wasm.wasm was built from; checked by engine/tests/module.test.mjs', rustc, ...now };
    writeFileSync(MANIFEST, JSON.stringify(info, null, 1) + '\n');
    console.log(`${relative(root, MANIFEST)}: ${rustc}, axtb ${now.axtb_commit.slice(0, 12)}, module ${now.module_sha256.slice(0, 16)}… (${now.module_bytes} bytes)`);
  } else {
    console.log(JSON.stringify({ recorded: recorded(), here: current() }, null, 1));
  }
}
