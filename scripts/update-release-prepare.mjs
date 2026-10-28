import { readFileSync, writeFileSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { androidVersionCode } from "./update-release-lib.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const version = process.argv[2];
androidVersionCode(version ?? "");
const json = file => JSON.parse(readFileSync(path.join(root, file), "utf8"));
const current = json("package.json").version;
if (androidVersionCode(version) < androidVersionCode(current)) throw new Error("Release versions cannot decrease");
const packages = ["package.json", "apps/ui/package.json", "packages/contracts/package.json", "packages/skin/package.json"];
for (const file of packages) {
  const manifest = json(file); manifest.version = version;
  for (const scope of ["dependencies", "devDependencies"]) for (const name of Object.keys(manifest[scope] ?? {})) if (name.startsWith("@renovel/")) manifest[scope][name] = version;
  writeFileSync(path.join(root, file), JSON.stringify(manifest, null, 2) + "\n");
}
const config = json("apps/native/src-tauri/tauri.conf.json"); config.version = version;
writeFileSync(path.join(root, "apps/native/src-tauri/tauri.conf.json"), JSON.stringify(config, null, 2) + "\n");
const cargo = path.join(root, "Cargo.toml");
writeFileSync(cargo, readFileSync(cargo, "utf8").replace(/(\[workspace\.package\]\r?\nversion = ")[^"]+"/, `$1${version}"`));
const lock = json("package-lock.json"); lock.version = version;
for (const entry of ["", "apps/ui", "packages/contracts", "packages/skin"]) {
  const manifest = lock.packages[entry]; manifest.version = version;
  for (const scope of ["dependencies", "devDependencies"]) for (const name of Object.keys(manifest[scope] ?? {})) if (name.startsWith("@renovel/")) manifest[scope][name] = version;
}
writeFileSync(path.join(root, "package-lock.json"), JSON.stringify(lock, null, 2) + "\n");
console.log(`Prepared ${version}, Android versionCode ${androidVersionCode(version)}. Rebuild both native targets serially.`);
