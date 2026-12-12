import { readdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { versionAssetReferences } from "./legacy-asset-cache-keys.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const workbench = path.join(root, "apps/ui/dist/workbench");
const assets = path.join(workbench, "assets");
const version = `${JSON.parse(await readFile(path.join(root, "package.json"), "utf8")).version}-web1`;
const cacheTargetPatterns = [
  /^ProjectEditDialog-[A-Za-z0-9_-]{8}\.js$/u,
  /^Wizard-[A-Za-z0-9_-]{8}\.(?:js|css)$/u,
  /^ProjectList-[A-Za-z0-9_-]{8}\.js$/u,
  /^Progress-[A-Za-z0-9_-]{8}\.js$/u,
];
const cacheTargets = (await readdir(assets)).filter(name => cacheTargetPatterns.some(pattern => pattern.test(name)));

async function filesBelow(directory) {
  const entries = await readdir(directory, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const entryPath = path.join(directory, entry.name);
    if (entry.isDirectory()) files.push(...await filesBelow(entryPath));
    else if (entry.isFile() && /\.(?:css|html|js|json)$/u.test(entry.name)) files.push(entryPath);
  }
  return files;
}

for (const file of await filesBelow(workbench)) {
  const original = await readFile(file, "utf8");
  let updated = original;
  if (path.basename(file) === "index.html") {
    updated = updated.replace(/(\/workbench\/assets\/index-[A-Za-z0-9_-]{8}\.js\?v=)[^"&]+/u, `$1${version}`);
    updated = updated.replace(/(\/workbench\/web-import\.js\?v=)[^"&]+/u, `$1${version}`);
  }
  if (path.basename(file) === "web-import.js") {
    updated = updated.replace(/(\?web-txt=)[^"&]+/gu, `$1${version}`);
  }
  if (path.basename(file) !== "web-import.js") {
    for (const name of cacheTargets) {
      updated = versionAssetReferences(updated, name, version);
    }
  }
  if (updated !== original) await writeFile(file, updated, "utf8");
}

console.log(`Versioned cached legacy Workbench assets for ${version}.`);
