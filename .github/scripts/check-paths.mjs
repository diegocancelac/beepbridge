// No binary of a release may carry a path inside somebody's home folder (SPEC §15). Paths of
// the CI runners are expected: they name no person.
//
//   node .github/scripts/check-paths.mjs FILE_OR_DIRECTORY...
//
// Looks at every file as bytes and as UTF-16, for /home/NAME, /Users/NAME and C:\Users\NAME.
// Archives (APK, IPA, .deb, .dmg) must be unpacked first: compressed bytes show nothing.

import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const RUNNERS = new Set(["runner", "runneradmin"]);
const HOME = /(?:\/home\/|\/Users\/|[A-Za-z]:\\Users\\)([A-Za-z0-9._-]+)/g;

function* files(path) {
  const stat = statSync(path);
  if (stat.isDirectory()) {
    for (const name of readdirSync(path, { withFileTypes: true })) {
      // Links point inside the tree (already visited) or outside it (not ours).
      if (!name.isSymbolicLink()) yield* files(join(path, name.name));
    }
  } else if (stat.isFile()) {
    yield path;
  }
}

const targets = process.argv.slice(2);
if (targets.length === 0) {
  console.error("usage: check-paths.mjs FILE_OR_DIRECTORY...");
  process.exit(2);
}

let checked = 0;
let found = 0;
for (const target of targets) {
  for (const file of files(target)) {
    checked++;
    const bytes = readFileSync(file);
    // Both byte alignments of UTF-16.
    const texts = [bytes.toString("latin1"), bytes.toString("utf16le"), bytes.subarray(1).toString("utf16le")];
    const paths = new Set();
    for (const text of texts) {
      for (const [path, name] of text.matchAll(HOME)) {
        if (!RUNNERS.has(name)) paths.add(path);
      }
    }
    if (paths.size > 0) {
      found++;
      console.error(`${file}: ${[...paths].slice(0, 10).join("  ")}`);
    }
  }
}

if (checked === 0) {
  console.error("check-paths: no files to check");
  process.exit(1);
}
if (found > 0) {
  console.error(`check-paths: ${found} of ${checked} files carry personal paths`);
  process.exit(1);
}
console.log(`check-paths: ${checked} files, no personal paths`);
