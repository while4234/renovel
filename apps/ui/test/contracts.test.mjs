import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
test("UI imports the shared runtime DTO contract", async () => {
  const app = await readFile(path.join(root, "apps/ui/src/App.tsx"), "utf8");
  assert.match(app, /@renovel\/contracts/);
  assert.match(app, /RuntimeResponse/);
});
