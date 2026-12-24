// Every app carries one version number (SPEC §15). This fails when two manifests disagree,
// or when they do not match the release tag.
//
//   node .github/scripts/check-versions.mjs            manifests agree with each other
//   node .github/scripts/check-versions.mjs v1.2.3     ...and with this tag
//
// Prints the version on success.

import { readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const read = (file) => readFileSync(join(root, file), "utf8");
const problems = [];

/** The first capture of `pattern`, or a problem when the manifest no longer looks like that. */
function find(file, pattern) {
  const match = read(file).match(pattern);
  if (!match) problems.push(`${file}: no version found`);
  return match?.[1];
}

const json = (file) => JSON.parse(read(file));
const lock = json("desktop/package-lock.json");

const versions = [
  ["Cargo.toml", find("Cargo.toml", /^\[workspace\.package\][^[]*?^version = "([^"]*)"/ms)],
  ["desktop/src-tauri/tauri.conf.json", json("desktop/src-tauri/tauri.conf.json").version],
  ["desktop/package.json", json("desktop/package.json").version],
  ["desktop/package-lock.json", lock.version],
  ["desktop/package-lock.json (root package)", lock.packages?.[""]?.version],
  ["mobile/pubspec.yaml", find("mobile/pubspec.yaml", /^version: ([^+\s]+)\+\d+\s*$/m)],
  ["mobile/lib/src/app_state.dart", find("mobile/lib/src/app_state.dart", /^const appVersion = '([^']*)';/m)],
  ["mobile/rust_builder/pubspec.yaml", find("mobile/rust_builder/pubspec.yaml", /^version: (\S+)\s*$/m)],
  ...["ios", "macos"].map((os) => {
    const file = `mobile/rust_builder/${os}/bb_ffi.podspec`;
    return [file, find(file, /^\s*s\.version\s*=\s*'([^']*)'/m)];
  }),
];

// Android's versionCode and the iOS build number.
const code = Number(find("mobile/pubspec.yaml", /^version: [^+\s]+\+(\d+)\s*$/m));
if (!(code >= 1)) problems.push("mobile/pubspec.yaml: the build number after \"+\" must be 1 or more");

const [, expected] = versions[0];
if (!/^\d+\.\d+\.\d+$/.test(expected ?? "")) {
  problems.push(`Cargo.toml: "${expected}" is not a MAJOR.MINOR.PATCH version`);
}
for (const [file, version] of versions) {
  if (version !== expected) problems.push(`${file}: ${version}, but Cargo.toml says ${expected}`);
}

const tag = process.argv[2];
if (tag !== undefined && tag !== `v${expected}`) {
  problems.push(`tag ${tag} does not match the manifests, which need the tag v${expected}`);
}

if (problems.length > 0) {
  console.error(problems.map((p) => `version check: ${p}`).join("\n"));
  process.exit(1);
}
console.log(expected);
