import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const read = (file) => readFile(path.join(root, file), "utf8");

test("design tokens cover light, dark, focus and status states", async () => {
  const css = await read("apps/ui/src/styles.css");
  for (const token of ["--color-background", "--color-surface", "--color-text", "--color-accent", "--focus-ring", "--color-success", "--color-warning", "--color-danger"]) {
    assert.match(css, new RegExp(token.replaceAll("-", "\\-")));
  }
  assert.match(css, /:root\[data-theme="dark"\]/);
  assert.match(css, /prefers-color-scheme: dark/);
  assert.match(css, /prefers-reduced-motion: reduce/);
});

test("responsive baseline includes mobile and tablet layouts", async () => {
  const css = await read("apps/ui/src/styles.css");
  assert.match(css, /max-width: 720px/);
  assert.match(css, /min-width: 721px\) and \(max-width: 1000px/);
  assert.match(css, /mobile-nav/);
  assert.match(css, /@media \(forced-colors: active\)/);
});

test("interactive UI exposes labels and keyboard semantics", async () => {
  const app = await read("apps/ui/src/App.tsx");
  const components = await read("apps/ui/src/components/ui.tsx");
  assert.match(app, /aria-label="主导航"/);
  assert.match(app, /aria-current=/);
  assert.match(components, /role="dialog" aria-modal="true"/);
  assert.match(components, /aria-describedby=/);
  assert.match(components, /role="tooltip"/);
  assert.match(components, /htmlFor=\{fieldId\}/);
});

test("native hosts bypass the Web authentication gate", async () => {
  const app = await read("apps/ui/src/App.tsx");
  assert.match(app, /isNativeRuntime\(\)\s*\?\s*<AuthenticatedApp \/>\s*:\s*<AuthGate>/);
});
