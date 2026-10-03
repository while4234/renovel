import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const read = (file) => readFile(path.join(root, file), "utf8");

test("long text workbench keeps the five source-bound stages and both retry lanes", async () => {
  const source = await read("apps/ui/src/workbench.tsx");
  for (const stage of ["summary", "review", "rewrite", "retry", "compare"]) assert.match(source, new RegExp(`\\\"${stage}\\\"`));
  assert.match(source, /chapter-tree-viewport/);
  assert.match(source, /firstVisible/);
  assert.match(source, /technical-retry/);
  assert.match(source, /quality-retry/);
  assert.match(source, /sourceRevision/);
  assert.match(source, /rewriteHistory/);
  assert.match(source, /stopping/);
  assert.match(source, /startQuote/);
  assert.doesNotMatch(source, /set(?:Interval|Timeout)\(/);
});

test("diff review exposes changed-only and labelled inline rows without using diff as authorization", async () => {
  const source = await read("apps/ui/src/workbench.tsx");
  const css = await read("apps/ui/src/styles.css");
  assert.match(source, /只看变更/);
  assert.match(source, /上一个变更/);
  assert.match(source, /下一个变更/);
  assert.match(source, /审核决定哪些原文 byte range/);
  assert.match(source, /sourceRevision/);
  assert.match(css, /diff-row-label/);
  assert.match(css, /max-width: 720px/);
  assert.match(css, /contain: content/);
});

test("virtual and responsive workbench controls retain keyboard semantics", async () => {
  const source = await read("apps/ui/src/workbench.tsx");
  const css = await read("apps/ui/src/styles.css");
  assert.match(source, /role=\"listbox\"/);
  assert.match(source, /role=\"option\"/);
  assert.match(source, /aria-selected=/);
  assert.match(source, /role=\"status\"/);
  assert.match(css, /@media \(max-width: 900px\)/);
  assert.match(css, /@media \(max-width: 720px\)/);
  assert.match(css, /prefers-reduced-motion: reduce/);
});

test("summary failures cannot advance the legacy pipeline", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  // Stage-specific statuses must win over the aggregate task status. The
  // aggregate row can be terminal while one stage is still queued or failed.
  assert.match(bridge, /summaryField\(summary, "summaryStatus"\) \?\? summary\.status/);
  assert.match(bridge, /summaryField\(summary, "identificationStatus"\) \?\? summary\.status/);
  assert.match(bridge, /mapped === "completed" && !hasStructuredPayload/);
  // The workbench bundle uses `error`, not the server's `failed` label.
  assert.match(bridge, /SUMMARY_FAILURE_STATUSES/);
  assert.match(bridge, /return "error";/);
  assert.match(bridge, /const nextStage = await runSummary\(projectId\)/);
  assert.match(bridge, /summaryProgressError\(latestProgress\)/);
  assert.match(bridge, /code: stage === 2 \? "SUMMARY_INCOMPLETE" : "IDENTIFICATION_INCOMPLETE"/);
});
