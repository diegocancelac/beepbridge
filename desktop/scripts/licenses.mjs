// Generates the third-party licence data shown by the About screens.
//
//   npm run licenses          rewrite the generated files
//   npm run licenses -- --check   fail when they are out of date (used by CI)
//
// Rust: `cargo metadata` gives the crates that end up in each binary (normal dependencies
// only, every platform), and each crate's own licence files are read from its source.
// Frontend: the modules Vite really bundles, mapped back to their npm packages.
// Output, committed so that a build never needs the network or extra tools:
//   desktop/ui/src/generated/third-party.json   Rust crates of the desktop app + frontend
//   mobile/assets/licenses/rust.json            Rust crates of the phone app (bb_ffi)
//
// A dependency whose licence is not on the allow list, or that ships no licence text,
// stops the script: nothing is ever published without its notice.

import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const desktop = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const root = resolve(desktop, "..");
const check = process.argv.includes("--check");

// SPEC §18: permissive licences only. Unicode-3.0 covers the Unicode data
// tables behind `unicode-ident` and ICU; the rest are the usual permissive extras that only
// appear as one alternative of a dual licence or as an exception.
const ALLOWED = new Set([
  "MIT", "Apache-2.0", "BSD-1-Clause", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib",
  "MPL-2.0", "Unicode-3.0", "0BSD", "MIT-0", "CC0-1.0", "Unlicense", "LLVM-exception",
]);

// Crates that declare a licence file but no SPDX field; checked by hand against the file.
const DECLARED = { "allo-isolate": "Apache-2.0" };

// ---------------------------------------------------------------- SPDX expressions

/** True when the expression can be satisfied using only allowed licences. */
function satisfiable(expr) {
  const tokens = expr.replace(/\//g, " OR ").match(/\(|\)|[^\s()]+/g) ?? [];
  let i = 0;
  const atom = () => {
    const tok = tokens[i++];
    if (tok === "(") {
      const v = orExpr();
      i++; // ")"
      return v;
    }
    const ok = ALLOWED.has(tok.replace(/\+$/, ""));
    // "X WITH exception": the exception only widens X, so X alone decides.
    if (tokens[i] === "WITH") i += 2;
    return ok;
  };
  const andExpr = () => {
    let v = atom();
    while (tokens[i] === "AND") {
      i++;
      v = atom() && v;
    }
    return v;
  };
  const orExpr = () => {
    let v = andExpr();
    while (tokens[i] === "OR") {
      i++;
      v = andExpr() || v;
    }
    return v;
  };
  return orExpr();
}

// ---------------------------------------------------------------- licence files

const LICENSE_FILE = /^(licen[cs]e|copying|unlicense)([-_.].*)?$/i;
const NOTICE_FILE = /^(notice|copyright)([-_.].*)?$/i;

/** Licence files shipped by a package: `{ licenses, notices }`, both lists of texts. */
function licenseFiles(dir, extra) {
  const read = (re, extraName) => {
    const names = new Set(readdirSync(dir).filter((n) => re.test(n)));
    if (extraName) names.add(extraName);
    const out = [];
    for (const n of [...names].sort()) {
      const p = join(dir, n);
      if (!existsSync(p) || !statSync(p).isFile()) continue;
      const buf = readFileSync(p);
      if (buf.length === 0 || buf.includes(0)) continue; // empty, or a binary file
      if (/\.(rs|toml|json|js|ts|py|c|h|cc|cpp|sh)$/i.test(n)) continue;
      out.push(buf.toString("utf8").replace(/\r\n/g, "\n").trim());
    }
    return [...new Set(out)];
  };
  return { licenses: read(LICENSE_FILE, extra), notices: read(NOTICE_FILE) };
}

// ---------------------------------------------------------------- licence texts

// Some published crates carry no licence file. For those the standard text of the licence
// they declare is used, with the copyright line taken from their manifest.
const PREFERENCE = ["MIT", "BSD-3-Clause", "BSD-2-Clause", "ISC", "Zlib", "Apache-2.0", "MPL-2.0"];

const TEMPLATES = {
  MIT: (who) => `MIT License

Copyright (c) ${who}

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
SOFTWARE.`,
  "BSD-3-Clause": (who) => `BSD 3-Clause License

Copyright (c) ${who}

Redistribution and use in source and binary forms, with or without
modification, are permitted provided that the following conditions are met:

1. Redistributions of source code must retain the above copyright notice, this
   list of conditions and the following disclaimer.

2. Redistributions in binary form must reproduce the above copyright notice,
   this list of conditions and the following disclaimer in the documentation
   and/or other materials provided with the distribution.

3. Neither the name of the copyright holder nor the names of its
   contributors may be used to endorse or promote products derived from
   this software without specific prior written permission.

THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS "AS IS"
AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT LIMITED TO, THE
IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR A PARTICULAR PURPOSE ARE
DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT HOLDER OR CONTRIBUTORS BE LIABLE
FOR ANY DIRECT, INDIRECT, INCIDENTAL, SPECIAL, EXEMPLARY, OR CONSEQUENTIAL
DAMAGES (INCLUDING, BUT NOT LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR
SERVICES; LOSS OF USE, DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER
CAUSED AND ON ANY THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY,
OR TORT (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.`,
};

/** The first allowed licence of an expression, in order of preference. */
function pickLicense(expr) {
  const ids = (expr.match(/[A-Za-z0-9.+-]+/g) ?? []).filter((t) => !["OR", "AND", "WITH"].includes(t));
  return PREFERENCE.find((p) => ids.includes(p)) ?? null;
}

/** Full texts of licences that long, unmodified legal texts are copied from (never rewritten). */
function canonicalText(kind, known) {
  const marker = { "Apache-2.0": "Apache License\n                           Version 2.0", "MPL-2.0": "Mozilla Public License Version 2.0" }[kind];
  return known.find((t) => t.replace(/[ \t]+/g, " ").includes(marker.replace(/[ \t]+/g, " ")) && t.length > 5000) ?? null;
}

function fallbackText(pkg, known) {
  const choice = pickLicense(pkg.license);
  const holder = pkg.authors?.length ? pkg.authors.map((a) => a.replace(/\s*<[^>]*>/, "")).join(", ") : `the ${pkg.name} authors`;
  if (choice && TEMPLATES[choice]) return TEMPLATES[choice](holder);
  if (choice === "Apache-2.0" || choice === "MPL-2.0") return canonicalText(choice, known);
  return null;
}

// ---------------------------------------------------------------- grouping

/** Groups packages by licence text: one entry per distinct text, sorted for stable diffs. */
function group(entries) {
  const byText = new Map();
  for (const e of entries) {
    for (const text of e.texts) {
      if (!byText.has(text)) byText.set(text, new Set());
      byText.get(text).add(e.label);
    }
  }
  return [...byText.entries()]
    .map(([text, pkgs]) => ({ packages: [...pkgs].sort(), text }))
    .sort((a, b) => a.packages[0].localeCompare(b.packages[0]) || a.text.localeCompare(b.text));
}

// ---------------------------------------------------------------- Rust

function rustEntries(manifest) {
  const meta = JSON.parse(
    execFileSync("cargo", ["metadata", "--format-version", "1", "--locked", "--manifest-path", manifest], {
      cwd: root,
      encoding: "utf8",
      maxBuffer: 256 * 1024 * 1024,
    }),
  );
  const pkgs = new Map(meta.packages.map((p) => [p.id, p]));
  const members = new Set(meta.workspace_members);
  const nodes = new Map(meta.resolve.nodes.map((n) => [n.id, n]));
  const rootPkg = meta.packages.find((p) => resolve(p.manifest_path) === resolve(root, manifest));
  const seen = new Set();
  const stack = [rootPkg.id];
  while (stack.length > 0) {
    const id = stack.pop();
    if (seen.has(id)) continue;
    seen.add(id);
    for (const d of nodes.get(id).deps) {
      // Normal dependencies only: build scripts and tests are not part of the binary.
      if (d.dep_kinds.some((k) => k.kind === null)) stack.push(d.pkg);
    }
  }
  const found = [];
  const problems = [];
  for (const id of seen) {
    if (members.has(id)) continue;
    const p = pkgs.get(id);
    p.license ??= DECLARED[p.name];
    const label = `${p.name} ${p.version}`;
    if (!p.license || !satisfiable(p.license)) {
      problems.push(`${label}: licence "${p.license ?? "none"}" is not allowed`);
      continue;
    }
    found.push({ p, label, ...licenseFiles(dirname(p.manifest_path), p.license_file) });
  }
  const known = found.flatMap((f) => f.licenses);
  const entries = [];
  for (const f of found) {
    let texts = f.licenses;
    if (texts.length === 0) {
      const text = fallbackText(f.p, known);
      if (!text) {
        problems.push(`${f.label}: ships no licence text and "${f.p.license}" has no standard text here`);
        continue;
      }
      texts = [text];
    }
    entries.push({ label: f.label, texts: [...texts, ...f.notices] });
  }
  if (problems.length > 0) fail(`${manifest}\n  ${problems.sort().join("\n  ")}`);
  return entries;
}

// ---------------------------------------------------------------- Frontend

async function frontendEntries() {
  const { build } = await import("vite");
  const bundled = new Set();
  const collect = {
    name: "bb-collect-bundled-packages",
    generateBundle(_options, bundle) {
      for (const chunk of Object.values(bundle)) {
        for (const id of chunk.moduleIds ?? Object.keys(chunk.modules ?? {})) bundled.add(id);
      }
    },
  };
  await build({
    root: join(desktop, "ui"),
    configFile: join(desktop, "vite.config.ts"),
    logLevel: "silent",
    plugins: [collect],
    build: { write: false },
  });
  const packages = new Map();
  for (const id of bundled) {
    const path = id.split("?")[0];
    if (!path.includes(`${sep}node_modules${sep}`) && !path.includes("/node_modules/")) continue;
    let dir = dirname(path);
    while (!existsSync(join(dir, "package.json")) || !JSON.parse(readFileSync(join(dir, "package.json"), "utf8")).name) {
      if (dirname(dir) === dir) fail(`no package.json above ${path}`);
      dir = dirname(dir);
    }
    const pkg = JSON.parse(readFileSync(join(dir, "package.json"), "utf8"));
    packages.set(`${pkg.name} ${pkg.version}`, { dir, pkg });
  }
  const entries = [];
  const problems = [];
  for (const [label, { dir, pkg }] of packages) {
    const license = typeof pkg.license === "string" ? pkg.license : (pkg.license?.type ?? "");
    if (!license || !satisfiable(license)) {
      problems.push(`${label}: licence "${license || "none"}" is not allowed`);
      continue;
    }
    const { licenses, notices } = licenseFiles(dir);
    if (licenses.length === 0) {
      problems.push(`${label}: ships no licence text`);
      continue;
    }
    entries.push({ label, texts: [...licenses, ...notices] });
  }
  if (problems.length > 0) fail(`frontend\n  ${problems.sort().join("\n  ")}`);
  return entries;
}

// ---------------------------------------------------------------- output

function fail(message) {
  console.error(`licenses: ${message}`);
  process.exit(1);
}

/** One group per line: readable diffs when a dependency changes. */
function serialize(groups) {
  return `[\n${groups.map((g) => JSON.stringify(g)).join(",\n")}\n]\n`;
}

const outputs = [
  {
    path: join(desktop, "ui", "src", "generated", "third-party.json"),
    content: async () =>
      `{\n"rust": ${serialize(group(rustEntries("desktop/src-tauri/Cargo.toml"))).trimEnd()},\n"frontend": ${serialize(
        group(await frontendEntries()),
      ).trimEnd()}\n}\n`,
  },
  {
    path: join(root, "mobile", "assets", "licenses", "rust.json"),
    content: async () => serialize(group(rustEntries("core/bb-ffi/Cargo.toml"))),
  },
];

let stale = false;
for (const out of outputs) {
  const next = await out.content();
  const current = existsSync(out.path) ? readFileSync(out.path, "utf8") : null;
  const name = relative(root, out.path);
  if (check) {
    if (current !== next) {
      console.error(`licenses: ${name} is out of date; run "npm run licenses" in desktop/`);
      stale = true;
    }
  } else if (current !== next) {
    mkdirSync(dirname(out.path), { recursive: true });
    writeFileSync(out.path, next);
    console.log(`wrote ${name} (${(next.length / 1024).toFixed(0)} KiB)`);
  } else {
    console.log(`${name} is up to date`);
  }
}
if (stale) process.exit(1);
