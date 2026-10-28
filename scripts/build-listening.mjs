import { build } from "esbuild";
import path from "node:path";
import { fileURLToPath } from "node:url";
await build({
  absWorkingDir: path.resolve(path.dirname(fileURLToPath(import.meta.url)), ".."),
  entryPoints: ["apps/ui/src/listening/entry.tsx"], outfile: "apps/ui/public/workbench/listening.js",
  bundle: true, format: "iife", platform: "browser", target: "es2022", minify: true,
  define: { "process.env.NODE_ENV": '"production"' },
  banner: { js: "/* Generated from apps/ui/src/listening; edit the sources. */" },
});
