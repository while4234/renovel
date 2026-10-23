import { readdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const assetsDir = path.join(root, "apps", "ui", "public", "workbench", "assets");
const original = 'sA.initTheme();document.body.setAttribute("arco-theme","dark");';
const legacyReplacement = 'sA.initTheme();document.body.setAttribute("arco-theme",document.documentElement.dataset.renovelSkinTone||"dark");';
const replacement = 'sA.initTheme();document.documentElement.classList.toggle("dark",(document.documentElement.dataset.renovelSkinTone||"dark")==="dark");document.body.setAttribute("arco-theme",document.documentElement.dataset.renovelSkinTone||"dark");';

function anchors(source) {
  return [original, legacyReplacement, replacement].flatMap(anchor =>
    Array.from(source.matchAll(new RegExp(anchor.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"), "g")), () => anchor));
}

export function patchLegacySkinSource(source) {
  const matches = anchors(source);
  if (matches.length !== 1) throw new Error(`legacy skin theme anchor: expected 1, found ${matches.length}`);
  return source.replace(matches[0], replacement);
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const files = (await readdir(assetsDir)).filter(file => /^index-[^/]+\.js$/.test(file));
  const sources = await Promise.all(files.map(async file => ({ filePath: path.join(assetsDir, file), source: await readFile(path.join(assetsDir, file), "utf8") })));
  const count = sources.reduce((sum, item) => sum + anchors(item.source).length, 0);
  if (count !== 1) throw new Error(`legacy skin theme anchor changed: expected 1 across index bundles, found ${count}`);
  for (const { filePath, source } of sources) {
    if (!anchors(source).length) continue;
    const patched = patchLegacySkinSource(source);
    if (source !== patched) await writeFile(filePath, patched, "utf8");
  }
}
