import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");

test("rewrite task visibility is independent from provider slot accounting", async () => {
  const source = await readFile(path.join(root, "apps/ui/src/workbench-bridge.ts"), "utf8");

  assert.match(source, /visibleInTaskLog\?: boolean/);
  assert.match(source, /task\.visibleInTaskLog !== false/);
  assert.match(source, /if \(task\.visibleInTaskLog === false\) return/);
  assert.doesNotMatch(source, /if \(task\.consumesProviderSlot === false\) return/);
});

test("allocation and scene rows stay visible after their provider lease is released", async () => {
  const source = await readFile(path.join(root, "apps/ui/src/workbench-bridge.ts"), "utf8");

  assert.match(
    source,
    /setRewriteTaskLog\(job\.chapterId, job\.title, "allocation", "字数分配", "queued", "", false, true\)/,
  );
  assert.match(
    source,
    /setRewriteTaskLog\(job\.chapterId, job\.title, sceneTaskId, sceneTaskName, "queued", windowId, false, true\)/,
  );
});
