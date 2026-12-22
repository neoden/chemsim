// Builds the site for showing:  node tools/build-site.mjs [--dist-only]
//   1. app/licenses/  licence texts that must travel with the WebAssembly module: GPL and
//      LGPL with axtb's NOTICE, and the notices of every Rust crate linked into it;
//   2. app/source/    the source the module is built from (the engine, relaxation and the
//      module's own code) and how to rebuild it, so that anyone can relink it with a changed
//      axtb (LGPL-3.0, section 4);
//   3. app/index.html the version of axtb that "About the model" names;
//   4. dist/          app/ with what the page needs of the engine in dist/engine/ (the module
//      and the JavaScript that loads it; in the repository app/engine is a link to engine/):
//      plain static files, relative links only. Upload its contents anywhere, into any
//      subfolder, where the server sends the two headers of app/_headers: the page shares
//      memory between its calculation threads, which a browser allows only with them.
// --dist-only builds dist/ alone, from what is already committed of the other three: no cargo
// and no axtb checkout needed (that is what the deploy workflow runs).
import { execFileSync } from 'node:child_process';
import { cpSync, rmSync, mkdirSync, readdirSync, writeFileSync, readFileSync, statSync, existsSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { join } from 'node:path';

const root = fileURLToPath(new URL('../', import.meta.url));
const app = join(root, 'app');
const engine = join(root, 'engine');
const axtb = join(engine, 'third_party/axtb');
const distOnly = process.argv.includes('--dist-only');

// The module, what it is built for, and the crates of ours it is built from.
const MODULE_FILE = 'chemsim_page.wasm';
const MODULE_TARGET = 'wasm32-wasip1-threads';
// The JavaScript half of the module's interface: the module itself, and a thread of it.
const MODULE_SCRIPTS = ['page-module.js', 'page-module-thread.js'];
const MODULE_CRATE = 'chemsim-page';
const OUR_CRATES = ['core', 'relax', 'page'];
const OUR_PACKAGES = ['chemsim-engine', 'chemsim-relax', 'chemsim-page'];
// What the published sources are called: a cargo workspace of their own.
const PUBLISHED = 'chemsim-module';

// Every file under a directory, as paths relative to it.
function filesUnder(directory, base = '') {
  const found = [];
  for (const name of readdirSync(join(directory, base))) {
    const path = join(base, name);
    if (statSync(join(directory, path)).isDirectory()) found.push(...filesUnder(directory, path));
    else found.push(path);
  }
  return found;
}

const escaped = (text) => String(text).replace(/&/g, '&amp;').replace(/</g, '&lt;');

const STYLE = 'body{font:15px/1.5 system-ui,sans-serif;max-width:820px;margin:32px auto;padding:0 16px;background:#0d0f15;color:#e7e9ee}'
  + 'a{color:#6aa9ff}td,th{padding:3px 14px 3px 0;text-align:left;vertical-align:top}th{color:#9299a8;font-weight:500}'
  + 'code{background:#1b1f2b;padding:1px 5px;border-radius:4px}h1{font-size:22px}h2{font-size:17px;margin-top:28px}';

function htmlPage(title, body) {
  return `<!doctype html>\n<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">\n`
    + `<title>${escaped(title)}</title>\n<style>${STYLE}</style>\n</head><body>\n${body}\n</body></html>\n`;
}

// Some MIT crates do not ship the licence text in the package. For those the standard MIT
// text is written out with the authors named in the crate's own manifest.
function mitText(holders) {
  return `MIT License

Copyright (c) ${holders}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
`;
}

// ---- which crates are in the module
// Everything the module's crate depends on for the WebAssembly target, itself and our own
// crates left out: those are chemsim.
function cratesInTheModule() {
  const metadata = JSON.parse(execFileSync(
    'cargo',
    ['metadata', '--format-version', '1', '--filter-platform', MODULE_TARGET],
    { cwd: engine, maxBuffer: 1 << 28 },
  ));
  const nodeOf = new Map(metadata.resolve.nodes.map((node) => [node.id, node]));
  const moduleId = metadata.packages.find((crate) => crate.name === MODULE_CRATE).id;
  const linked = new Set();
  const toVisit = [moduleId];
  while (toVisit.length) {
    const id = toVisit.pop();
    if (linked.has(id)) continue;
    linked.add(id);
    // Everything the build of the library uses, build scripts and macros included; not
    // what only the tests use.
    for (const dependency of nodeOf.get(id).deps) {
      const usedByTheBuild = dependency.dep_kinds.some((kind) => kind.kind !== 'dev');
      if (usedByTheBuild) toVisit.push(dependency.pkg);
    }
  }
  const crates = metadata.packages.filter((crate) => linked.has(crate.id) && !OUR_PACKAGES.includes(crate.name));
  return crates.sort((a, b) => a.name.localeCompare(b.name));
}

// ---- licences
function writeLicences(crates, axtbVersion, axtbCommit) {
  const licences = join(app, 'licenses');
  rmSync(licences, { recursive: true, force: true });
  mkdirSync(join(licences, 'third-party'), { recursive: true });
  const fromAxtb = [['COPYING', 'GPL-3.0.txt'], ['COPYING.LESSER', 'LGPL-3.0.txt'], ['NOTICE', 'axtb-NOTICE.txt'], ['LICENSE', 'axtb-LICENSE.txt']];
  for (const [from, to] of fromAxtb) cpSync(join(axtb, from), join(licences, to));
  cpSync(join(root, 'LICENSE'), join(licences, 'chemsim-LICENSE.txt'));

  const rows = [];
  const withoutText = [];
  const writtenFromManifest = [];
  for (const crate of crates) {
    const directory = crate.manifest_path.replace(/\/Cargo\.toml$/, '');
    const isAxtb = crate.name.startsWith('axtb');
    const links = [];
    if (!isAxtb) {
      const shipped = readdirSync(directory).filter((file) => /^(LICEN[SC]E|COPYING|NOTICE|UNLICENSE)/i.test(file));
      for (const file of shipped) {
        const name = `${crate.name}-${crate.version}-${file.replace(/\.(md|txt)$/i, '')}.txt`;
        cpSync(join(directory, file), join(licences, 'third-party', name));
        links.push(`<a href="third-party/${escaped(name)}">${escaped(file)}</a>`);
      }
      const hasAuthors = crate.authors?.length || crate.repository;
      if (!shipped.length && crate.license === 'MIT' && hasAuthors) {
        const name = `${crate.name}-${crate.version}-MIT.txt`;
        const holders = crate.authors?.length ? crate.authors.join(', ') : `the ${crate.name} authors (${crate.repository})`;
        const header = `${crate.name} ${crate.version}${crate.repository ? `, ${crate.repository}` : ''}\n`
          + 'The package does not include a licence file; its manifest declares the MIT licence and these authors.\n\n';
        writeFileSync(join(licences, 'third-party', name), header + mitText(holders));
        links.push(`<a href="third-party/${escaped(name)}">MIT</a> (no file in the package; authors from the manifest)`);
        writtenFromManifest.push(crate.name);
      } else if (!shipped.length) {
        withoutText.push(`${crate.name} ${crate.version} (${crate.license})`);
      }
    }
    const texts = isAxtb
      ? '<a href="LGPL-3.0.txt">LGPL</a>, <a href="GPL-3.0.txt">GPL</a>, <a href="axtb-NOTICE.txt">NOTICE</a>'
      : links.join(', ') || 'the package ships no license text';
    rows.push(`<tr><td>${escaped(crate.name)}</td><td>${escaped(crate.version)}</td><td>${escaped(crate.license)}</td><td>${texts}</td></tr>`);
  }

  writeFileSync(join(licences, 'index.html'), htmlPage('chemsim: licenses', `<h1>Licenses</h1>
<p><a href="../index.html">← back to the app</a></p>
<h2>The calculation module</h2>
<p>The file <code>engine/${MODULE_FILE}</code> contains the <a href="https://github.com/atomsforhumanity/axtb">axtb</a> library, version ${escaped(axtbVersion)} (the GFN2-xTB and g-xTB methods), which is distributed under the
<a href="LGPL-3.0.txt">GNU Lesser General Public License, version 3</a> or later; it supplements the <a href="GPL-3.0.txt">GNU General Public License, version 3</a>.
Where the parameters and algorithms of axtb come from is stated in its <a href="axtb-NOTICE.txt">NOTICE</a>; how the licenses apply to the parts of axtb is in its <a href="axtb-LICENSE.txt">LICENSE</a>.</p>
<p>The library is used unmodified. Its source code: <a href="https://github.com/atomsforhumanity/axtb/tree/${axtbCommit}">github.com/atomsforhumanity/axtb</a>, commit <code>${axtbCommit.slice(0, 12)}</code> (tag v${escaped(axtbVersion)}).
The source code it is built into the module with (the chemsim engine, relaxation and the module's own interface), and instructions for rebuilding with a modified version of the library, are <a href="../source/index.html">next to the site</a>.</p>
<h2>chemsim</h2>
<p>The code of chemsim itself (the application, the shaders, the engine, relaxation and the interface of the module) is under the <a href="chemsim-LICENSE.txt">MIT license</a>. The axtb library inside the module stays under the LGPL.</p>
<h2>What the module contains</h2>
<table><tr><th>Package</th><th>Version</th><th>License</th><th>Texts</th></tr>
${rows.join('\n')}
</table>`));

  return { withoutText, writtenFromManifest };
}

// ---- the source of the module, for relinking
// In the repository the three crates are members of the engine's cargo workspace, which also
// holds a command-line program and its documents. Published, they are that workspace with
// what the module is built from and nothing else; axtb goes where the manifests look for it.
function writeSources(axtbVersion, axtbCommit) {
  const source = join(app, 'source');
  const published = join(source, PUBLISHED);
  rmSync(source, { recursive: true, force: true });
  mkdirSync(published, { recursive: true });

  for (const file of ['Cargo.toml', 'Cargo.lock', 'rust-toolchain.toml']) cpSync(join(engine, file), join(published, file));
  cpSync(join(root, 'LICENSE'), join(published, 'LICENSE'));
  for (const crate of OUR_CRATES) {
    mkdirSync(join(published, crate), { recursive: true });
    cpSync(join(engine, crate, 'Cargo.toml'), join(published, crate, 'Cargo.toml'));
    cpSync(join(engine, crate, 'src'), join(published, crate, 'src'), { recursive: true });
  }
  for (const script of MODULE_SCRIPTS) cpSync(join(engine, 'src', script), join(source, script));

  const listed = filesUnder(source).filter((file) => file !== 'index.html');
  const fileList = listed.map((file) => `<li><a href="${escaped(file)}">${escaped(file)}</a></li>`).join('');
  writeFileSync(join(source, 'index.html'), htmlPage('chemsim: source code of the calculation module', `<h1>Source code of the calculation module</h1>
<p><a href="../index.html">← back to the app</a> · <a href="../licenses/index.html">licenses</a></p>
<p>The module <code>engine/${MODULE_FILE}</code> is the axtb library, version ${escaped(axtbVersion)}, built together with three pieces of chemsim: the engine (<code>core</code>), relaxation (<code>relax</code>) and the interface the page calls (<code>page</code>). Everything needed to build it again is here, including with a modified version of axtb.</p>
<p>The chemsim code is under the <a href="${PUBLISHED}/LICENSE">MIT license</a>. You may change it and rebuild the module, also with a modified version of axtb.</p>
<h2>Files</h2>
<ul>${fileList}</ul>
<h2>Building</h2>
<ol>
<li>Install Rust with <a href="https://rustup.rs">rustup</a>. In the <code>${PUBLISHED}</code> directory it takes the version the module was built with from <code>rust-toolchain.toml</code>, with the <code>${MODULE_TARGET}</code> target; another recent version builds it too, with possibly other last bits in the arithmetic.</li>
<li>Get axtb into <code>${PUBLISHED}/third_party/axtb</code>: <code>git clone https://github.com/atomsforhumanity/axtb ${PUBLISHED}/third_party/axtb</code>, commit <code>${axtbCommit}</code> (or put your own modified version there).</li>
<li>In the <code>${PUBLISHED}</code> directory, run <code>cargo build --release --lib --package ${MODULE_CRATE} --target ${MODULE_TARGET}</code>.</li>
<li>Replace <code>engine/${MODULE_FILE}</code> on the site with the file <code>target/${MODULE_TARGET}/release/${MODULE_FILE}</code>.</li>
</ol>
<p>The module imports its memory, which its threads share, fourteen WASI functions, one function that starts a thread and two by which a thread tells what it has computed. Their implementation and a description of the module's interface are in <a href="page-module.js">page-module.js</a>; what a worker runs to become a thread of the module is in <a href="page-module-thread.js">page-module-thread.js</a>.</p>`));
}

// ---- the version of axtb on the page
// "About the model" names the version of axtb in the module. The number is written here,
// from where the licences take theirs, so that it does not stay behind when axtb moves on.
const VERSION_ON_THE_PAGE = /(<span id="axtb-version">)[^<]*(<\/span>)/;

function writeVersionOnThePage(axtbVersion) {
  const page = join(app, 'index.html');
  const before = readFileSync(page, 'utf8');
  if (!VERSION_ON_THE_PAGE.test(before)) {
    throw new Error('app/index.html has no <span id="axtb-version"> to write the version of axtb into');
  }
  const after = before.replace(VERSION_ON_THE_PAGE, `$1${escaped(axtbVersion)}$2`);
  if (after !== before) {
    writeFileSync(page, after);
  }
}

// ---- dist: the page, and of the engine what the page loads
function writeDist() {
  const dist = join(root, 'dist');
  rmSync(dist, { recursive: true, force: true });
  cpSync(app, dist, { recursive: true, filter: (from) => from !== join(app, 'engine') });
  if (!existsSync(join(engine, MODULE_FILE))) throw new Error(`engine/${MODULE_FILE} is missing: run engine/build.sh first`);
  cpSync(join(engine, 'src'), join(dist, 'engine/src'), { recursive: true });
  cpSync(join(engine, MODULE_FILE), join(dist, 'engine', MODULE_FILE));

  const files = filesUnder(dist);
  let bytes = 0;
  for (const file of files) bytes += statSync(join(dist, file)).size;
  const pages = files.filter((file) => /\.(html|js|css)$/.test(file) && !file.startsWith('source/'));
  const absolute = pages.filter((file) => /(src|href)="\/|fetch\('\/|from '\//.test(readFileSync(join(dist, file), 'utf8')));
  const moduleMegabytes = statSync(join(dist, 'engine', MODULE_FILE)).size / 1e6;
  console.log(`dist/: ${files.length} files, ${(bytes / 1e6).toFixed(2)} MB (module ${moduleMegabytes.toFixed(2)} MB)`);
  console.log(`files with absolute links: ${absolute.length ? absolute.join(', ') : 'none'}`);
}

if (!distOnly) {
  const crates = cratesInTheModule();
  const axtbCommit = execFileSync('git', ['rev-parse', 'HEAD'], { cwd: axtb, encoding: 'utf8' }).trim();
  const axtbVersion = crates.find((crate) => crate.name === 'axtb').version;
  const { withoutText, writtenFromManifest } = writeLicences(crates, axtbVersion, axtbCommit);
  writeSources(axtbVersion, axtbCommit);
  writeVersionOnThePage(axtbVersion);
  console.log(`crates in the module: ${crates.length}; licence text written from the manifest for ${writtenFromManifest.length} MIT crates (${writtenFromManifest.join(', ')}); still without a text: ${withoutText.length ? withoutText.join(', ') : 'none'}`);
}
writeDist();
