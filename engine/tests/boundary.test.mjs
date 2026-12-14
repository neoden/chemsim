// The engine stands on its own:  node engine/tests/boundary.test.mjs
//  1. nothing in engine/ imports from outside it (the page, the tools, the tests of the page);
//  2. the engine's sources (engine/src/) touch no DOM, so they run in a worker and in node alike.
import { readFileSync, readdirSync, statSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join, dirname, resolve, relative, sep } from 'node:path';

const engine = fileURLToPath(new URL('../', import.meta.url));
const SKIP = new Set(['target', 'node_modules', 'out', 'third_party']);
const files = (dir) => readdirSync(dir).flatMap((f) => {
  const p = join(dir, f);
  if (statSync(p).isDirectory()) return SKIP.has(f) ? [] : files(p);
  return /\.(m?js|html)$/.test(f) ? [p] : [];
});

let failed = 0, checked = 0;
const ok = (cond, what) => { checked++; if (!cond) { failed++; console.log(`FAIL  ${what}`); } };

// import and export specifiers, static and dynamic, and module URLs built from import.meta.url
const SPEC = /(?:\bfrom\s*|\bimport\s*\(\s*|\bimport\s+)['"]([^'"]+)['"]|new URL\(\s*['"]([^'"]+)['"]\s*,\s*import\.meta\.url/g;
const all = files(engine);
for (const file of all) {
  const text = readFileSync(file, 'utf8'), name = relative(engine, file);
  for (const m of text.matchAll(SPEC)) {
    const spec = m[1] ?? m[2];
    if (!spec.startsWith('.')) continue; // node:, bare names, absolute URLs of a page
    const target = resolve(dirname(file), spec);
    ok(!relative(engine, target).startsWith('..' + sep) && relative(engine, target) !== '..', `${name}: '${spec}' leads out of engine/`);
  }
}

// no DOM in the sources: a worker has no document and no window, node has neither
const DOM = /\b(document|window|localStorage|sessionStorage|HTMLElement|requestAnimationFrame)\b/;
for (const file of all.filter((f) => f.startsWith(join(engine, 'src') + sep))) {
  const code = readFileSync(file, 'utf8').split('\n').filter((l) => !/^\s*\/\//.test(l)).join('\n');
  const hit = code.match(DOM);
  ok(!hit, `${relative(engine, file)}: uses ${hit?.[1]}`);
}

console.log(failed ? `\n${failed} of ${checked} checks failed` : `\n${checked} checks passed (${all.length} files)`);
process.exit(failed ? 1 : 0);
