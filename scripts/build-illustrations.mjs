import { build } from "esbuild";
import path from "node:path";
import { fileURLToPath } from "node:url";
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
await build({
  absWorkingDir: root,
  entryPoints: ["apps/ui/src/illustrations/entry.tsx"],
  outfile: "apps/ui/public/workbench/illustrations.js",
  bundle: true, format: "iife", platform: "browser", target: "es2022",
  define: { "process.env.NODE_ENV": '"production"' },
  minify: true,
  banner: { js: "/* Generated from apps/ui/src/illustrations; edit the sources. */" },
});
