import { build } from "esbuild";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { patchLegacyProjectLoading } from "./patch-legacy-project-loading.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const output = path.join(root, "apps/ui/public/workbench");
await patchLegacyProjectLoading();
for (const [entry, name, format] of [["legacy-entry.ts", "skin-runtime.js", "iife"], ["image-worker.ts", "image-worker.js", "esm"]]) {
  await build({
    absWorkingDir: root,
    entryPoints: [path.join(root, "packages/skin/src", entry)],
    outfile: path.join(output, name),
    bundle: true,
    format,
    target: "es2022",
    platform: "browser",
    loader: { ".css": "text" },
    banner: { js: `/* Generated from packages/skin/src/${entry}. Edit the shared sources. */` },
  });
}
