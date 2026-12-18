// What the committed module (engine/chemsim_page.wasm) was built from, in
// engine/chemsim_page.json.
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
const root = join(engine, '..');
const axtb = join(engine, 'third_party/axtb');
export const MODULE = join(engine, 'chemsim_page.wasm');
export const MANIFEST = join(engine, 'chemsim_page.json');

// The three crates of ours the module is built from.
const CRATES = ['core', 'relax', 'page'];

function sha256(data) {
  return createHash('sha256').update(data).digest('hex');
}

// Every file under a directory, sorted, so that the hash does not depend on the file system.
function filesUnder(directory) {
  const found = [];
  for (const name of readdirSync(directory).sort()) {
    const path = join(directory, name);
    if (statSync(path).isDirectory()) found.push(...filesUnder(path));
    else found.push(path);
  }
  return found;
}

// The files that decide the module, apart from axtb: the workspace with its profile and lock
// file, the pinned toolchain, the build script with its rustc wrapper, and the manifest and
// sources of each of the three crates.
export function sourceFiles() {
  const files = [
    join(engine, 'Cargo.toml'),
    join(engine, 'Cargo.lock'),
    join(engine, 'rust-toolchain.toml'),
    join(engine, 'build.sh'),
    join(engine, 'page/rustc-remap.sh'),
  ];
  for (const crate of CRATES) {
    files.push(join(engine, crate, 'Cargo.toml'));
    files.push(...filesUnder(join(engine, crate, 'src')));
  }
  return files;
}

export function sourcesHash() {
  const hash = createHash('sha256');
  for (const file of sourceFiles()) {
    hash.update(relative(engine, file)).update('\0').update(readFileSync(file)).update('\0');
  }
  return hash.digest('hex');
}

// The output of a git command, or null where there is no git or no repository.
function git(args, directory = root) {
  try {
    const output = execFileSync('git', args, { cwd: directory, encoding: 'utf8', stdio: ['ignore', 'pipe', 'ignore'] });
    return output.trim();
  } catch {
    return null;
  }
}

// The axtb commit the repository points to (its gitlink), which needs no checkout of the submodule.
export function axtbRecorded() {
  const line = git(['ls-files', '-s', relative(root, axtb)]);
  if (!line) return null;
  return line.split(/\s+/)[1];
}

// What is here now.
export function current() {
  const wasm = readFileSync(MODULE);
  return {
    module_sha256: sha256(wasm),
    module_bytes: wasm.length,
    sources_sha256: sourcesHash(),
    axtb_commit: axtbRecorded(),
  };
}

export function recorded() {
  if (!existsSync(MANIFEST)) return null;
  return JSON.parse(readFileSync(MANIFEST, 'utf8'));
}

function write() {
  // The build used the checkout of the submodule: it must be the commit the repository
  // points to, unchanged.
  const checkout = git(['rev-parse', 'HEAD'], axtb);
  const localChanges = git(['status', '--porcelain'], axtb);
  const now = current();
  if (!checkout) {
    throw new Error('engine/third_party/axtb is not checked out: git submodule update --init');
  }
  if (checkout !== now.axtb_commit) {
    throw new Error(`engine/third_party/axtb is at ${checkout}, the repository points to ${now.axtb_commit}: commit the submodule first, or check out that commit`);
  }
  if (localChanges) {
    throw new Error('engine/third_party/axtb has local changes: the module would not be built from a recorded commit');
  }
  const rustc = execFileSync('rustc', ['--version'], { cwd: engine, encoding: 'utf8' }).trim();
  const info = {
    comment: 'written by engine/build.sh: what engine/chemsim_page.wasm was built from; checked by engine/tests/module.test.mjs',
    rustc,
    ...now,
  };
  writeFileSync(MANIFEST, JSON.stringify(info, null, 1) + '\n');
  console.log(`${relative(root, MANIFEST)}: ${rustc}, axtb ${now.axtb_commit.slice(0, 12)}, module ${now.module_sha256.slice(0, 16)}… (${now.module_bytes} bytes)`);
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (process.argv.includes('--write')) write();
  else console.log(JSON.stringify({ recorded: recorded(), here: current() }, null, 1));
}
