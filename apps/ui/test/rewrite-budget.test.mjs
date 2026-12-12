import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";

const bundled = await build({ entryPoints: [new URL("../src/workbench-bridge.ts", import.meta.url).pathname.replace(/^\/(\w:)/, "$1")], bundle: true, format: "esm", platform: "node", write: false });
const { createWorkbenchBridge } = await import(`data:text/javascript;base64,${Buffer.from(bundled.outputFiles[0].text).toString("base64")}`);

function fixture(raw, initialMinimum = 150, initialMaximum = 0, initialMode = "proportional") {
  let minimum = initialMinimum, maximum = initialMaximum, allocationMode = initialMode, allocations = 0, failWindow = -1;
  const calls = [], publications = [], checkpoints = new Map(), events = [];
  const total = raw.reduce((sum, value) => sum + value, 0);
  const candidates = raw.map((_, i) => ({ id: `scene-${i}`, chapterId: "chapter", reviewRequired: false, source: { categoryId: "scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文", endQuote: "原文" } }));
  const windows = raw.map((value, i) => ({ windowId: `window-${i}`, chapterId: "chapter", targetDelta: value, startByte: i * 6, endByte: i * 6 + 6, expectedOriginalHash: `original-${i}`, originalText: "原文" }));
  const run = { id: "run", status: "completed", sourceId: "source", sourceRevision: 1, splitRevision: 1 };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET", body = init.body ? JSON.parse(init.body) : {};
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url.endsWith("/settings")) return { settings: { revision: 1, baseJson: "{}", aiJson: "{}", strategyJson: JSON.stringify({ minSceneExpansionCharacters: minimum, maxSceneExpansionCharacters: maximum, rewriteAllocationMode: allocationMode }), configJson: "{}" } };
    if (url.includes("/workspace")) return {
      project: { id: "project", name: "预算验收", status: "pending", currentStage: 4 },
      snapshot: { targetCharacters: total, concurrency: 3, mode: "semi_automatic", configJson: JSON.stringify({ autoRetryCount: 0, minSceneExpansionCharacters: minimum, maxSceneExpansionCharacters: maximum, rewriteAllocationMode: allocationMode }) },
      source: { id: "source", revision: 1, hash: "source" }, split: { revision: 1 }, summaryRun: run,
      chapters: [{ id: "chapter", title: "预算章节", text: "原文".repeat(4000), order: 0, needsRewrite: true, summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: '{"plot":"neutral"}', identificationJson: JSON.stringify({ scenes: candidates }) }, rewriteReason: { scenes: candidates } }],
    };
    if (url === "/api/projects/project/summary-runs") return { runs: [run] };
    if (url === "/api/summary-runs/run/scene-candidates") return { candidates };
    if (url === "/api/summary-runs/run/approved-scenes") return { set: { scenes: candidates, categoryRules: [] } };
    if (url === "/api/rewrite/plan") return { plan: { planId: "plan", targetDelta: total, totalTargetDelta: total, skipped: false, windows } };
    if (url === "/api/rewrite/allocate") {
      allocations++;
      const finalWindows = windows.map(window => ({ ...window, targetDelta: Math.min(Math.max(window.targetDelta, minimum), maximum || Infinity) }));
      const effective = finalWindows.reduce((sum, window) => sum + window.targetDelta, 0);
      const budget = { version: 3, source: raw.length === 1 ? "single_scene" : allocationMode === "model" ? "model" : "proportional", allocationMode, requestedTargetDelta: total, minSceneExpansionCharacters: minimum, maxSceneExpansionCharacters: maximum, effectiveTargetDelta: effective, windows: finalWindows.map((window, i) => ({ windowId: window.windowId, allocatedTargetDelta: raw[i], targetDelta: window.targetDelta })) };
      return { plan: { ...body.plan, windows: finalWindows, targetDelta: effective, totalTargetDelta: effective, budget }, budget, groups: finalWindows.map(window => ({ windowIds: [window.windowId], budgets: [{ windowId: window.windowId, targetDelta: window.targetDelta }] })) };
    }
    if (url === "/api/rewrite/generate") {
      const window = body.plan.windows[0];
      calls.push(body.plan);
      if (window.windowId === `window-${failWindow}`) { failWindow = -1; throw Error("502 Bad Gateway"); }
      return { replacements: [{ windowId: window.windowId, replacement: `改写${window.windowId}` }] };
    }
    if (url === "/api/rewrite/publish") {
      publications.push(body);
      return { result: { quality: [{ chapterId: "chapter", evaluation: { status: "passed", targetDelta: body.plan.totalTargetDelta, budget: body.plan.budget } }] } };
    }
    if (url.startsWith("/api/rewrite/checkpoints")) {
      if (method === "POST") { checkpoints.set(`${body.kind}:${body.windowId}`, body); return { checkpoint: body }; }
      if (method === "DELETE") { const query = new URL(url, "http://test").searchParams; checkpoints.delete(`${query.get("kind")}:${query.get("windowId")}`); return {}; }
      return { checkpoints: [...checkpoints.values()] };
    }
    if (url.endsWith("/workbench-checkpoint")) return { checkpoint: { stage: 5 } };
    throw Error(`Unexpected request: ${method} ${url}`);
  };
  return {
    calls, publications, checkpoints, events,
    get allocations() { return allocations; },
    set minimum(value) { minimum = value; },
    set maximum(value) { maximum = value; },
    set allocationMode(value) { allocationMode = value; },
    get allocationMode() { return allocationMode; },
    set failWindow(value) { failWindow = value; },
    bridge: () => createWorkbenchBridge({ requestJson, authFetch: async () => { throw Error("unexpected transport"); }, iframe: () => ({ contentWindow: { postMessage: event => events.push(event) } }) }),
  };
}

for (const [name, raw, minimum, expected, maximum = 0] of [
  ["ten scenes receive 150 and publish 1500", Array(10).fill(100), 150, Array(10).fill(150)],
  ["larger model allocations survive the floor", [250, 200, 150, 100, 80, 70, 50, 40, 30, 30], 150, [250, 200, ...Array(8).fill(150)]],
  ["zero floor skips zero-budget generation with an enabled ceiling", [0, 500, 500], 0, [0, 500, 500], 1000],
  ["single scene still receives its floor", [300], 500, [500]],
  ["single scene is capped before generation and publication", [1500], 150, [700], 700],
  ["floor and ceiling adjust scenes independently", [800, 600, 100], 150, [700, 600, 150], 700],
  ["disabled ceiling preserves the full budget", [1500], 150, [1500], 0],
  ["ceiling can reduce the final budget below the input minimum", [1500], 0, [100], 100],
]) {
  test(name, async () => {
    const previous = globalThis.window;
    globalThis.window = { location: { origin: "http://renovel.test" } };
    try {
      const state = fixture(raw, minimum, maximum);
      assert.equal((await state.bridge().invoke("start_rewrite_stage", { projectId: "project" })).success, true);
      assert.equal(state.allocations, 1, "long chapter allocation is requested only once");
      assert.deepEqual(state.calls.map(plan => plan.targetDelta), expected.filter(value => value > 0));
      assert.ok(state.calls.every(plan => plan.totalTargetDelta === plan.windows[0].targetDelta));
      assert.equal(state.publications.length, 1);
      assert.equal(state.publications[0].plan.totalTargetDelta, expected.reduce((sum, value) => sum + value, 0));
      assert.deepEqual(state.publications[0].plan.windows.map(window => window.targetDelta), expected);
      if (expected.includes(0)) assert.equal(JSON.parse(state.publications[0].responseJson).replacements[0].replacement, "原文");
    } finally { globalThis.window = previous; }
  });
}

test("cold resume after a minimum change regenerates only changed or failed scenes", async () => {
  const previous = globalThis.window;
  globalThis.window = { location: { origin: "http://renovel.test" } };
  try {
    const state = fixture([400, 100, 500]);
    state.failWindow = 2;
    await state.bridge().invoke("start_rewrite_stage", { projectId: "project" });
    assert.equal(state.publications.length, 0);
    state.minimum = 250;
    await state.bridge().invoke("start_rewrite_stage", { projectId: "project" });
    assert.equal(state.allocations, 2);
    assert.deepEqual([0, 1, 2].map(i => state.calls.filter(plan => plan.windows[0].windowId === `window-${i}`).length), [1, 2, 2]);
    assert.equal(state.publications.length, 1);
    assert.equal(state.publications[0].plan.totalTargetDelta, 1150);
    assert.equal(state.checkpoints.get("scene:window-1").generationContext.targetDelta, 250);
  } finally { globalThis.window = previous; }
});


test("cold resume after a ceiling change reuses only unchanged successful budgets", async () => {
  const previous = globalThis.window;
  globalThis.window = { location: { origin: "http://renovel.test" } };
  try {
    const state = fixture([800, 400, 300], 150, 700);
    state.failWindow = 2;
    await state.bridge().invoke("start_rewrite_stage", { projectId: "project" });
    assert.equal(state.publications.length, 0);
    state.maximum = 600;
    await state.bridge().invoke("start_rewrite_stage", { projectId: "project" });
    assert.equal(state.allocations, 2);
    assert.deepEqual([0, 1, 2].map(i => state.calls.filter(plan => plan.windows[0].windowId === `window-${i}`).length), [2, 1, 2]);
    assert.equal(state.publications[0].plan.totalTargetDelta, 1300);
    assert.equal(state.checkpoints.get("scene:window-0").generationContext.targetDelta, 600);
  } finally { globalThis.window = previous; }
});

test("switching allocation mode recalculates budgets and reuses scenes whose final targets stay equal", async () => {
  const previous = globalThis.window;
  globalThis.window = { location: { origin: "http://renovel.test" } };
  try {
    const state = fixture([250, 250], 0, 0, "proportional");
    await state.bridge().invoke("start_rewrite_stage", { projectId: "project" });
    assert.equal(state.allocations, 1);
    assert.equal(state.calls.length, 2);
    state.allocationMode = "model";
    await state.bridge().invoke("start_rewrite_stage", { projectId: "project" });
    assert.equal(state.allocations, 2, "mode changes invalidate the allocation snapshot");
    assert.equal(state.calls.length, 2, "matching final budgets retain successful scene output");
    const allocationLogs = state.events.flatMap(event => event.payload?.activeTaskLogs ?? []).filter(task => task.taskId === "allocation");
    assert.ok(allocationLogs.some(task => task.consumesProviderSlot === false));
  } finally { globalThis.window = previous; }
});
