import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
let bridgeModulePromise;

// Mock HTTP allocation responses use the same public shape as the native server.
// Provider failure behavior remains in each test's handler.
function finalizedAllocationFixture(initialPlan, rawGroups, minimum = 150, allocationMode = "proportional") {
  const raw = new Map(rawGroups.flatMap(group => group.budgets).map(budget => [budget.windowId, budget.targetDelta]));
  const windows = initialPlan.windows.map(window => ({ ...window, targetDelta: Math.max(raw.get(window.windowId), minimum) }));
  const effective = windows.reduce((sum, window) => sum + window.targetDelta, 0);
  const budget = { version: 3, requestedTargetDelta: initialPlan.targetDelta, minSceneExpansionCharacters: minimum, maxSceneExpansionCharacters: 0, allocationMode, effectiveTargetDelta: effective, source: initialPlan.windows.length > 1 ? allocationMode : "single_scene", windows: windows.map(window => ({ windowId: window.windowId, allocatedTargetDelta: raw.get(window.windowId), targetDelta: window.targetDelta })) };
  return { plan: { ...initialPlan, windows, budget, targetDelta: effective, totalTargetDelta: effective }, budget, groups: rawGroups.map(group => ({ ...group, budgets: group.budgets.map(budget => ({ ...budget, targetDelta: Math.max(budget.targetDelta, minimum) })) })) };
}

async function loadBridgeModule() {
  bridgeModulePromise ??= (async () => {
    const bundled = await build({
      absWorkingDir: root,
      entryPoints: [path.join(root, "apps/ui/src/workbench-bridge.ts")],
      bundle: true,
      format: "esm",
      platform: "node",
      target: "es2022",
      write: false,
    });
    const source = bundled.outputFiles[0]?.text;
    assert.ok(source, "esbuild must produce the bridge module");
    const module = await import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`);
    return { ...module, createWorkbenchBridge(options) {
      let allocationMode = "proportional";
      const requestJson = async (url, init = {}) => {
        // Web observation resets failure metadata; business scene products
        // remain owned by each fixture's existing checkpoint/generation state.
        if (url.endsWith("/activity/retry") && init.method === "POST") return { chapterIds: JSON.parse(init.body).chapterIds ?? [] };
        if (url.includes("/settings") && init.method !== "PUT") {
          const response = await options.requestJson(url, init);
          const settings = response?.settings ?? {};
          try {
            const strategy = JSON.parse(settings.strategyJson ?? "{}");
            const config = JSON.parse(settings.configJson ?? "{}");
            allocationMode = strategy.rewriteAllocationMode ?? config.rewriteAllocationMode ?? allocationMode;
          } catch { /* Keep the proportional default for legacy fixtures. */ }
          return response;
        }
        if (url !== "/api/rewrite/allocate" || init.method !== "POST") return options.requestJson(url, init);
        const body = JSON.parse(init.body);
        const raw = body.plan.windows.length > 1 ? await options.requestJson(url, init)
          : { groups: body.plan.windows.map(window => ({ windowIds: [window.windowId], budgets: [{ windowId: window.windowId, targetDelta: window.targetDelta }] })) };
        if (raw.plan) return raw;
        return finalizedAllocationFixture(body.plan, raw.groups, 150, allocationMode);
      };
      return module.createWorkbenchBridge({ ...options, requestJson });
    } };

  })();
  return bridgeModulePromise;
}

test("explicit illustrated exports honor the chosen format and use native save without changing project settings", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  const requests = [], nativeCalls = [];
  globalThis.window = { location: { origin: "http://renovel.test" }, __TAURI_INTERNALS__: { invoke: async (command, args) => {
    nativeCalls.push({command,args});
    if (command === "native_choose_save_file") return {path:`D:/qa/${args.fileName}`};
    if (command === "native_write_file") return;
    throw Error(`Unexpected native command ${command}`);
  } } };
  try {
    const bridge = createWorkbenchBridge({
      requestJson: async (url, init = {}) => {
        requests.push({url,init});
        if (url.endsWith("/workspace?view=index")) return {project:{id:"qa",name:"验收"},source:{id:"source",revision:1},split:{revision:1}};
        if (url.endsWith("/settings")) return {settings:{configJson:JSON.stringify({exportFormat:"txt"})}};
        if (url.endsWith("/exports?compact=true") && init.method === "POST") {
          const body=JSON.parse(init.body);
          const extension=body.mergedEpub?"epub":"txt";
          return {result:{artifacts:[{format:body.mergedEpub?"merged_epub":"txt",filename:`验收.${extension}`,downloadPath:`/api/exports/11111111-1111-4111-8111-111111111111/files/renovel-export.${extension}`}]}};
        }
        throw Error(`Unexpected request ${url}`);
      },
      authFetch: async url => { assert.match(url, /^\/api\/exports\/[a-f0-9-]+\/files\/renovel-export\.(epub|txt)$/); return new Response(Uint8Array.from([65,66,67])); },
      iframe: () => ({contentWindow:{postMessage(){}}}),
    });
    for (const format of ["epub","txt"]) {
      const response=await bridge.invoke("export_illustrated_project",{projectId:"qa",format});
      assert.equal(response.success,true,JSON.stringify(response));
      assert.equal(response.data,`D:/qa/验收.${format}`);
    }
    const exports=requests.filter(request=>request.url.endsWith('/exports?compact=true')).map(request=>JSON.parse(request.init.body));
    assert.deepEqual(exports.map(body=>[body.mergedEpub,body.mergedTxt,body.mode]),[[true,false,"full_with_original_fallback"],[false,true,"full_with_original_fallback"]]);
    assert.ok(requests.every(request=>!request.init.method||request.url.endsWith('/exports?compact=true')));
    assert.deepEqual(nativeCalls.filter(call=>call.command==='native_write_file').map(call=>call.args.bytes),[[65,66,67],[65,66,67]]);
    const previousRequests=requests.length;
    assert.equal((await bridge.invoke("export_illustrated_project",{projectId:"qa",format:"pdf"})).success,false);
    assert.equal(requests.length,previousRequests);
  } finally { globalThis.window=previousWindow; }
});

test("Web exports keep attached download links usable after asynchronous preparation and clean them up", async (t) => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window, previousDocument = globalThis.document;
  const downloads = [], requests = [], urls = [];
  class Element {
    constructor(tag) { this.tagName = tag; this.children = []; this.attributes = {}; }
    setAttribute(key, value) { this.attributes[key] = value; }
    append(...children) { for (const child of children) { this.children.push(child); child.parent = this; } }
    appendChild(child) { this.append(child); }
    remove() { if (this.parent) this.parent.children = this.parent.children.filter(child => child !== this); this.parent = null; }
    click() {
      if (this.tagName !== 'a') return this.onclick?.();
      assert.equal(this.parent?.parent, document.body, 'download anchor must be attached to the active document');
      if (this.href.startsWith('/api/exports/')) {
        downloads.push(Promise.resolve({ path: this.href }));
        return;
      }
      downloads.push(new Promise(resolve => setImmediate(resolve)).then(async () => {
        const response = await fetch(this.href);
        return new Uint8Array(await response.arrayBuffer());
      }));
    }
  }
  globalThis.window = { location: { origin: 'http://renovel.test' } };
  globalThis.document = { body: new Element('body'), createElement: tag => new Element(tag) };
  t.mock.timers.enable({ apis: ['setTimeout'] });
  let exportError;
  let directDownload = false;
  let invalidPath = false;
  try {
    const bridge = createWorkbenchBridge({
      requestJson: async (url, init = {}) => {
        requests.push({ url, init });
        if (url.endsWith('/workspace?view=index')) return { project: { name: '导出验收' }, source: { id: 'source', revision: 1 }, split: { revision: 1 } };
        if (url.endsWith('/settings')) return { settings: { configJson: '{"exportFormat":"txt"}' } };
        if (url.endsWith('/exports?compact=true')) {
          if (exportError) throw exportError;
          const body = JSON.parse(init.body);
          const extension = body.summaryMarkdown ? 'md' : body.mergedEpub ? 'epub' : 'txt';
          return { result: { artifacts: [{ filename: `导出验收.${extension}`, ...(directDownload
            ? { downloadPath: invalidPath ? 'https://invalid.test/file.txt' : `/api/exports/11111111-1111-4111-8111-111111111111/files/renovel-export.${extension}` }
            : { content: '已完成的正文' }) }] } };
        }
        throw Error(`Unexpected request ${url}`);
      },
      authFetch: async () => { throw new TypeError('Load failed: Web exports must not fetch large binary bodies into JavaScript'); },
      iframe: () => null,
    });
    for (const [command, format, extension] of [['export_manual_project', undefined, 'txt'], ['export_illustrated_project', 'epub', 'epub'], ['export_chapter_summary', undefined, 'md']]) {
      const response = await bridge.invoke(command, { projectId: 'qa', format });
      assert.equal(response.success, true, JSON.stringify(response));
      assert.equal(response.data, `browser-download://导出验收.${extension}`);
      assert.equal(document.body.children.length, 1, 'only the latest download notice remains mounted');
      const notice = document.body.children[0];
      const link = notice.children.find(child => child.tagName === 'a');
      urls.push(link.href);
      assert.equal(link.download, `导出验收.${extension}`);
      assert.equal(new TextDecoder().decode(await downloads.at(-1)), '已完成的正文', 'browser can read the blob after the click handler has returned');
      const requestCount = requests.length;
      link.click();
      assert.equal(new TextDecoder().decode(await downloads.at(-1)), '已完成的正文');
      assert.equal(requests.length, requestCount, 'manual download reuses bytes without repeating export mutations');
    }
    exportError = Object.assign(new Error('登录已过期 (401)'), { status: 401 });
    const failed = await bridge.invoke('export_manual_project', { projectId: 'qa' });
    assert.equal(failed.success, false);
    assert.match(failed.error.message, /401/);
    assert.equal(urls.length, 3);
    document.body.children[0].children.find(child => child.tagName === 'button').click();
    assert.equal(document.body.children.length, 0);
    assert.ok((await fetch(urls.at(-1))).ok, 'dismiss retains a grace period for pending downloads');
    t.mock.timers.tick(60_000);
    for (const url of urls) await assert.rejects(fetch(url), 'closed and replaced URLs are eventually revoked');
    exportError = undefined;
    await bridge.invoke('export_manual_project', { projectId: 'qa' });
    await downloads.at(-1);
    const expiring = document.body.children[0].children.find(child => child.tagName === 'a').href;
    t.mock.timers.tick(5 * 60_000);
    assert.equal(document.body.children.length, 0);
    t.mock.timers.tick(60_000);
    await assert.rejects(fetch(expiring), 'unused URLs expire too');
    directDownload = true;
    for (const format of ['txt', 'epub']) {
      const exported = await bridge.invoke('export_illustrated_project', { projectId: 'qa', format });
      assert.equal(exported.success, true, JSON.stringify(exported));
      const link = document.body.children[0].children.find(child => child.tagName === 'a');
      assert.equal(link.href, `/api/exports/11111111-1111-4111-8111-111111111111/files/renovel-export.${format}?filename=${encodeURIComponent(`导出验收.${format}`)}`);
      assert.equal(link.download, `导出验收.${format}`);
      assert.doesNotMatch(link.href, /token|password|localhost|127\.0\.0\.1/, 'only the current origin and its HttpOnly session authenticate the device download');
      const before = requests.length;
      link.click();
      assert.deepEqual(await downloads.at(-1), { path: link.href });
      assert.equal(requests.length, before, 'manual retries reuse the snapshot GET, never the export POST');
    }
    invalidPath = true;
    const unsafe = await bridge.invoke('export_illustrated_project', { projectId: 'qa', format: 'txt' });
    assert.equal(unsafe.success, false);
    assert.match(unsafe.error.message, /下载地址无效/);
    t.mock.timers.tick(5 * 60_000);
    assert.equal(document.body.children.length, 0);
  } finally {
    t.mock.timers.reset();
    globalThis.window = previousWindow;
    globalThis.document = previousDocument;
  }
});

function summary(status = "running") {
  const done = status === "succeeded" || status === "completed";
  return {
    summaryStatus: done ? "succeeded" : status,
    identificationStatus: done ? "succeeded" : status,
    summaryJson: done ? JSON.stringify({ plot: "neutral" }) : "",
    identificationJson: done ? JSON.stringify({ scenes: [] }) : "",
  };
}

function settings(summarySkipChapterIds = [], rewriteAllocationMode = "model") {
  return {
    revision: 1,
    baseJson: "{}",
    aiJson: "{}",
    strategyJson: JSON.stringify({ summarySkipChapterIds, rewriteAllocationMode }),
    configJson: "{}",
  };
}

async function runningRewriteRetryFixture(concurrency, automatic = false) {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = `project-running-retry-${concurrency}-${automatic}`, runId = `run-running-retry-${concurrency}-${automatic}`;
  const events = [], calls = [], generations = [], published = new Set();
  let active = 0, peak = 0, releaseNormal;
  const candidate = chapterId => ({ id: `scene-${chapterId}`, chapterId, reviewRequired: false, source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文" } });
  const chapters = ["failed", "normal"].map((id, order) => ({ id, title: id, order, text: "原文", needsRewrite: true,
    summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
    rewriteReason: { scenes: [{ id: `scene-${id}` }] },
  }));
  const run = { id: runId, status: "completed", sourceId: "source", sourceRevision: 1, splitRevision: 1 };
  const workspace = () => ({ project: { id: projectId, currentStage: 4 },
    snapshot: { id: "snapshot", mode: automatic ? "automatic" : "semi_automatic", concurrency, targetCharacters: 500, configJson: JSON.stringify({ autoRetryCount: 0, rewriteModelConfig: { retryDelaySeconds: 0 } }) },
    source: { id: "source", hash: "source-hash", revision: 1 }, split: { revision: 1 }, summaryRun: run,
    chapters: chapters.map(chapter => ({ ...chapter, ...(published.has(chapter.id) ? { currentRewrite: { status: "current", text: "改写后的正文", qualityStatus: "passed" } } : {}) })),
  });
  const bridge = createWorkbenchBridge({
    requestJson: async (url, init = {}) => {
      calls.push(url);
      if (url === "/api/models") return { models: [] };
      if (url.endsWith("/workbench-checkpoint")) return { checkpoint: { stage: 5 } };
      if (url.includes("/execution/recover")) return { recovered: 0 };
      if (url === `/api/projects/${projectId}/settings`) return { settings: { ...settings(), strategyJson: JSON.stringify({ concurrency }) } };
      if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
      if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [run] };
      if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) return { candidates: chapters.map(chapter => candidate(chapter.id)) };
      if (url === `/api/summary-runs/${runId}/approved-scenes`) return { set: { scenes: chapters.map(chapter => candidate(chapter.id)), categoryRules: [] } };
      if (url === "/api/rewrite/plan") {
        const chapterId = JSON.parse(init.body).chapters[0].chapterId;
        return { plan: { planId: `plan-${chapterId}`, targetDelta: 500, totalTargetDelta: 500, windows: [{ windowId: `window-${chapterId}`, targetDelta: 500, startByte: 0, endByte: 6, expectedOriginalHash: "source-hash", originalText: "原文" }] } };
      }
      if (url === "/api/rewrite/generate") {
        const chapterId = JSON.parse(init.body).chapters[0].chapterId;
        generations.push(chapterId); active++; peak = Math.max(peak, active);
        try {
          if (chapterId === "failed" && generations.filter(id => id === "failed").length === 1) throw Error("provider returned an empty response");
          if (chapterId === "normal") await new Promise((resolve, reject) => {
            releaseNormal = resolve;
            init.signal?.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError")), { once: true });
          });
          return { replacements: [{ windowId: `window-${chapterId}`, replacement: "改写后的正文" }] };
        } finally { active--; }
      }
      if (url === "/api/rewrite/publish") {
        const chapterId = JSON.parse(init.body).chapters[0].chapterId;
        published.add(chapterId);
        return { result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
      }
      if (url === "/api/rewrite/cancel") return {};
      if (url.endsWith("/stop")) return { run: { ...run, status: "paused" } };
      throw Error(`Unexpected running retry request: ${url}`);
    },
    authFetch: async () => { throw Error("No external provider calls allowed"); },
    iframe: () => ({ contentWindow: { postMessage: event => events.push(event) } }),
  });
  const execution = automatic ? bridge.invoke("start_pipeline", { request: { projectId } }) : bridge.invoke("start_rewrite_stage", { projectId });
  const waitFor = async predicate => {
    for (let i = 0; i < 300 && !predicate(); i++) await new Promise(resolve => setTimeout(resolve, 10));
    assert.ok(predicate(), `expected rewrite transition before timeout: ${JSON.stringify({ generations, calls: calls.slice(-8), events: events.slice(-3) })}`);
  };
  await waitFor(() => releaseNormal && events.some(event => event.event === "pipeline-chapter-status" && event.payload.chapterId === "failed" && event.payload.status === "error"));
  return { bridge, projectId, execution, waitFor, events, calls, generations, published, peak: () => peak, release: () => releaseNormal?.() };
}

for (const automatic of [false, true]) for (const concurrency of [1, 2]) test(`manual retry joins the running rewrite pool with ${concurrency} slot(s), automatic=${automatic}`, async () => {
  const f = await runningRewriteRetryFixture(concurrency, automatic);
  try {
    const recoveries = f.calls.filter(url => url.includes("/execution/recover")).length;
    const retries = await Promise.all(Array.from({ length: 3 }, () => f.bridge.invoke("retry_failed", { projectId: f.projectId, chapterIds: ["failed"], rewriteOnly: true })));
    assert.ok(retries.every(result => result.success && result.data.queued));
    assert.equal(f.calls.filter(url => url.includes("/execution/recover")).length, recoveries, "enqueue must not recover or cancel the active run");
    assert.ok(f.events.some(event => event.event === "pipeline-chapter-status" && event.payload.chapterId === "failed" && event.payload.status === "queued"));
    if (concurrency === 1) assert.equal(f.generations.filter(id => id === "failed").length, 1, "full pool leaves the retry queued");
    else await f.waitFor(() => f.published.has("failed"));
    f.release();
    assert.equal((await f.execution).success, true);
    assert.deepEqual([...f.published].sort(), ["failed", "normal"]);
    assert.equal(f.generations.filter(id => id === "failed").length, 2, "duplicate clicks admit exactly one retry");
    assert.ok(f.peak() <= concurrency);
    assert.ok(!f.events.some(event => event.event === "pipeline-error" && event.payload.code === "REWRITE_INCOMPLETE"), "a recovered failure must not remain in terminal errors");
  } finally { f.release(); await f.execution; }
});

test("pausing a running rewrite cancels its queued manual retry", async () => {
  const f = await runningRewriteRetryFixture(1);
  try {
    const retry = await f.bridge.invoke("retry_failed", { projectId: f.projectId, chapterIds: ["failed"], rewriteOnly: true });
    assert.equal(retry.data?.queued, true);
    assert.equal((await f.bridge.invoke("cancel_pipeline", { projectId: f.projectId })).success, true);
    f.release(); await f.execution;
    assert.equal(f.generations.filter(id => id === "failed").length, 1);
  } finally { f.release(); await f.execution; }
});

test("manual regeneration joins an already running semi-automatic rewrite worker", async () => {
  const f = await runningRewriteRetryFixture(1, false);
  try {
    const queued = await f.bridge.invoke("regenerate_rewrite", { projectId: f.projectId, chapterIds: ["failed"] });
    assert.equal(queued.success, true);
    assert.equal(queued.data?.queued, true);
    assert.equal(queued.data?.priority, "user");
    assert.equal(f.generations.filter((id) => id === "failed").length, 1, "the active worker keeps the replacement queued");
    f.release();
    await f.waitFor(() => f.published.has("failed"));
    assert.equal((await f.execution).success, true);
    assert.deepEqual([...f.published].sort(), ["failed", "normal"]);
  } finally { f.release(); await f.execution; }
});

function neutralChapter(id, status = "running", title = id) {
  return {
    id,
    title,
    order: id === "chapter-0" ? 0 : 1,
    text: `原文 ${id}`,
    summary: summary(status),
  };
}

function createSummaryBackend({ initialRunStatus = "running", conflict = false, terminalWithIssues = false, staleAggregateStatus = false } = {}) {
  const calls = [];
  const events = [];
  let runStatus = initialRunStatus;
  let processCalls = 0;
  let continueCalls = 0;
  let workspaceCalls = 0;
  let summaryRunCalls = 0;
  let approvedScenePosts = [];
  let workerStarted = false;

  const run = () => ({
    id: "run-neutral",
    status: runStatus,
    sourceId: "source-neutral",
    sourceRevision: 1,
    splitRevision: 1,
  });

  const workspace = () => {
    workspaceCalls += 1;
    // Keep the first observation in-flight so the bridge must publish the
    // active chapter title before it sees the terminal worker state.
    if (workerStarted && workspaceCalls >= 4) {
      if (!staleAggregateStatus || !terminalWithIssues) {
        runStatus = terminalWithIssues ? "completed_with_issues" : "completed";
      }
    }
    const chapterStatus = runStatus === "completed"
      ? "succeeded"
      : runStatus === "completed_with_issues" || (terminalWithIssues && staleAggregateStatus && workspaceCalls >= 4)
        ? "failed"
        : "running";
    return {
      project: { id: "project-neutral", name: "中性验收工程", status: "running", currentStage: 2 },
      snapshot: { id: "snapshot-neutral", templateId: "", configJson: JSON.stringify({ autoRetryCount: terminalWithIssues ? 0 : 3 }) },
      source: { id: "source-neutral", revision: 1 },
      split: { id: "split-neutral", revision: 1 },
      summaryRun: run(),
      chapters: [neutralChapter("chapter-0", chapterStatus, "第一章")],
    };
  };

  const requestJson = async (url, init = {}) => {
    calls.push({ url, init });
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-neutral/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-neutral/workspace")) return workspace();
    if (url === "/api/projects/project-neutral/summary-runs" && method === "GET") {
      summaryRunCalls += 1;
      return { runs: [run()] };
    }
    if (url === "/api/summary-runs/run-neutral/process" && method === "POST") {
      processCalls += 1;
      workerStarted = true;
      if (conflict) {
        // Simulate another worker owning the durable project lock. It keeps
        // processing while the bridge observes the workspace and retries no
        // provider request of its own.
        throw new Error("project project-neutral is locked for summary: another worker is running");
      }
      return { run: run() };
    }
    if (url === "/api/summary-runs/run-neutral/continue" && method === "POST") {
      continueCalls += 1;
      runStatus = "running";
      return { run: run() };
    }
    if (url.startsWith("/api/summary-runs/run-neutral/scene-candidates") && method === "GET") return { candidates: [] };
    if (url === "/api/summary-runs/run-neutral/approved-scenes" && method === "POST") {
      approvedScenePosts.push(JSON.parse(init.body));
      return { set: { scenes: [], categoryRules: [] } };
    }
    throw new Error(`unexpected fake backend request: ${method} ${url}`);
  };

  const bridgeOptions = {
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  };
  return {
    bridgeOptions,
    calls,
    events,
    get processCalls() { return processCalls; },
    get continueCalls() { return continueCalls; },
    get workspaceCalls() { return workspaceCalls; },
    get summaryRunCalls() { return summaryRunCalls; },
    get approvedScenePosts() { return approvedScenePosts; },
  };
}

async function runSummaryPipeline(options) {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const backend = createSummaryBackend(options);
  const bridge = createWorkbenchBridge(backend.bridgeOptions);
  const result = await bridge.invoke("start_pipeline", { request: { projectId: "project-neutral" } });
  return { result, backend };
}

test("a newly created running summary run dispatches its worker and reports the active chapter", async () => {
  const { result, backend } = await runSummaryPipeline();
  assert.equal(result.success, true);
  assert.equal(result.data?.success ?? true, true);
  assert.equal(backend.processCalls, 1);
  const processCall = backend.calls.find((call) => call.url.endsWith("/summary-runs/run-neutral/process"));
  assert.equal(JSON.parse(processCall?.init.body ?? "{}").useCurrentModel, true, "explicit Start refreshes the provider binding");
  assert.ok(backend.workspaceCalls >= 3, "the bridge must poll the worker until the terminal state");
  const progress = backend.events.find((event) => event.event === "pipeline-progress" && event.payload.stage === 2);
  assert.ok(progress, "summary progress event is emitted");
  assert.equal(progress.payload.chapterTitle, "正在总结：第一章");
  assert.deepEqual(
    progress.payload.activeTaskLogs?.map((task) => task.label),
    ["内容总结：第一章（进行中）"],
    "the active summary lane is represented as a structured task row",
  );
  assert.equal(backend.events.some((event) => event.event === "pipeline-error"), false);
  const recoveryCalls = backend.calls.filter((call) => call.url.includes("/execution/recover"));
  assert.equal(recoveryCalls.length, 2, "start must fence stale state before and after the stop drain");
  assert.equal(recoveryCalls[0].url.endsWith("/execution/recover"), true);
  assert.equal(recoveryCalls[1].url.endsWith("/execution/recover?force=true&resetRetries=true"), true);
});

test("rewrite stage hydrates the published body from a summary-only workspace", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const requestJson = async (url) => {
    if (url === "/api/projects/project-rewrite/settings") {
      return { settings: settings() };
    }
    if (url.startsWith("/api/projects/project-rewrite/workspace")) {
      return {
        project: { id: "project-rewrite", name: "改写正文验收", status: "pending", currentStage: 4 },
        snapshot: { configJson: "{}" },
        chapters: [{
          id: "chapter-0",
          title: "第一章",
          order: 0,
          // summaryOnly intentionally keeps the source body compact. The
          // current published rewrite body must remain available for the
          // rewrite detail and statistics views.
          text: "",
          wordCount: 4,
          currentRewrite: { status: "current", text: "改写后的正文", qualityStatus: "passed" },
          summary: summary("succeeded"),
        }],
      };
    }
    throw new Error(`unexpected fake backend request: ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });
  const result = await bridge.invoke("list_chapters", { projectId: "project-rewrite" });
  const chapter = result.data?.chapters?.[0];
  assert.equal(result.success, true);
  assert.equal(chapter?.rewrittenContent, "改写后的正文");
  assert.equal(chapter?.stageStatus?.[4]?.status, "completed");
});

test("durable failed scene progress remains visible after a cold workspace read", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const requestJson = async (url) => {
    if (url === "/api/projects/project-durable-failure/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-durable-failure/workspace")) {
      return {
        project: { id: "project-durable-failure", name: "失败场景可见性", status: "pending", currentStage: 4 },
        snapshot: { configJson: "{}" },
        chapters: [{
          id: "chapter-0",
          title: "失败章节",
          order: 0,
          text: "原文正文",
          needsRewrite: false,
          summary: summary("succeeded"),
          rewriteScenes: { total: 3, succeeded: 1, failed: 1, running: 0, pending: 1, message: "provider fixture failure" },
          rewriteFailure: { failed: 1, message: "provider fixture failure" },
        }],
      };
    }
    throw new Error(`unexpected fake backend request: ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });
  const result = await bridge.invoke("list_chapters", { projectId: "project-durable-failure" });
  const chapter = result.data?.chapters?.[0];
  assert.equal(result.success, true);
  assert.equal(chapter?.needsRewrite, true);
  assert.equal(chapter?.stageStatus?.[4]?.status, "error");
  assert.equal(chapter?.rewriteScenes?.failed, 1);
  assert.equal(chapter?.rewriteFailure?.message, "provider fixture failure");
  assert.equal(chapter?.stageStatus?.[4]?.errorInfo, "provider fixture failure");
});

test("chapter scene annotations preserve every legacy rewrite suggestion", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const requestJson = async (url) => {
    if (url === "/api/projects/project-scene-annotations/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-scene-annotations/workspace")) {
      return {
        project: { id: "project-scene-annotations", name: "多场景批注", status: "pending", currentStage: 4 },
        snapshot: { configJson: "{}" },
        chapters: [{
          id: "chapter-0",
          title: "多场景章节",
          order: 0,
          text: "场景一原文。场景二原文。",
          needsRewrite: true,
          summary: summary("succeeded"),
          // This is the legacy payload emitted by older summary revisions:
          // each suggestion owns its own marker list.
          rewriteReason: [
            { rewriteSuggestion: { markers: [{ categoryName: "场景一", source: { startQuote: "场景一原文。" } }] } },
            { rewriteSuggestion: { markers: [{ categoryName: "场景二", source: { startQuote: "场景二原文。" } }] } },
          ],
        }],
      };
    }
    throw new Error(`unexpected fake backend request: ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });
  const result = await bridge.invoke("list_chapters", { projectId: "project-scene-annotations" });
  const chapter = result.data?.chapters?.[0];
  assert.equal(result.success, true);
  assert.equal(chapter?.rewriteReason?.markers?.length, 2);
  assert.equal(chapter?.rewriteReason?.scenes?.length, 2);
  assert.deepEqual(chapter?.rewriteReason?.markers?.map((marker) => marker.categoryName), ["场景一", "场景二"]);
});

test("semi-automatic processing waits at the visible stage boundary before identification", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const calls = [];
  const events = [];
  const timeline = [];
  const processStages = [];
  let activePhase = "";
  let phasePolls = 0;
  let summaryStatus = "queued";
  let identificationStatus = "queued";
  let runStatus = "running";
  const run = () => ({
    id: "run-phased",
    status: runStatus,
    sourceId: "source-phased",
    sourceRevision: 1,
    splitRevision: 1,
  });
  const workspace = () => {
    if (activePhase) {
      phasePolls += 1;
      if (phasePolls >= 2) {
        if (activePhase === "summary") {
          summaryStatus = "succeeded";
          // The shared durable run remains running while the identification
          // lane is queued.  The summary request must still settle at its
          // own phase boundary instead of waiting for the whole run.
        }
        if (activePhase === "identification") {
          identificationStatus = "succeeded";
          runStatus = "completed";
        }
        activePhase = "";
      }
    }
    return {
      project: { id: "project-phased", name: "阶段验收工程", status: "pending", currentStage: 2 },
      snapshot: { id: "snapshot-phased", mode: "semi_automatic", processingMode: "semi_automatic" },
      source: { id: "source-phased", revision: 1 },
      split: { id: "split-phased", revision: 1 },
      summaryRun: run(),
      chapters: [{
        id: "chapter-0",
        title: "第一章",
        text: "原文第一章",
        summary: {
          summaryStatus,
          identificationStatus,
          summaryJson: summaryStatus === "succeeded" ? JSON.stringify({ plot: "summary" }) : "",
          identificationJson: identificationStatus === "succeeded" ? JSON.stringify({ scenes: [] }) : "",
        },
      }],
    };
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-phased/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-phased/workspace")) return workspace();
    if (url === "/api/projects/project-phased/summary-runs" && method === "GET") return { runs: [run()] };
    if (url === "/api/summary-runs/run-phased/process" && method === "POST") {
      const body = init.body ? JSON.parse(init.body) : {};
      processStages.push(body.stage ?? "all");
      timeline.push(`request:${body.stage ?? "all"}`);
      activePhase = body.stage ?? "all";
      phasePolls = 0;
      return { run: run() };
    }
    throw new Error(`unexpected phased request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => { events.push(message); timeline.push(message.event === "pipeline-project-status" && message.payload.currentStage === 3 ? "stage:3" : message.event); } } }),
  });

  const first = await bridge.invoke("start_pipeline", { request: { projectId: "project-phased" } });
  assert.equal(first.success, true);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(processStages, ["summary"], "summary completion must wait at the visible Continue gate");
  const stage2Index = timeline.indexOf("pipeline-project-status");
  const identificationRequest = timeline.indexOf("request:identification");
  assert.ok(stage2Index >= 0, "summary completion stays on stage 2 before identification starts");
  assert.equal(identificationRequest, -1, "identification must not start before Continue");

  await bridge.invoke("start_pipeline", { request: { projectId: "project-phased" } });
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(processStages, ["summary"], "an ordinary Start at the summary boundary must not dispatch identification");

  await bridge.invoke("start_pipeline", {
    request: { projectId: "project-phased", continueToIdentification: true },
  });
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(processStages, ["summary"], "Continue only enters identification and does not submit provider work");
  assert.equal(timeline.indexOf("request:identification"), -1, "identification starts only after the stage-3 Start button");
  assert.ok(events.some((event) => event.event === "pipeline-project-status" && event.payload.currentStage === 3), "semi-automatic mode remains on the review gate");

  await bridge.invoke("start_pipeline", { request: { projectId: "project-phased" } });
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(processStages, ["summary", "identification"], "stage-3 Start dispatches identification");
  assert.ok(timeline.indexOf("request:identification") > stage2Index, "identification starts after the visible stage boundary");
});

test("stage-3 Start retries identification after an earlier identification error", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const events = [];
  const processStages = [];
  let activePhase = "";
  let phasePolls = 0;
  let identificationAttempts = 0;
  let summaryStatus = "queued";
  let identificationStatus = "queued";
  let runStatus = "running";
  let processStage = "summary";
  const run = () => ({
    id: "run-identification-gate",
    status: runStatus,
    processStage,
    sourceId: "source-identification-gate",
    sourceRevision: 1,
    splitRevision: 1,
  });
  const workspace = () => {
    if (activePhase) {
      phasePolls += 1;
      if (phasePolls >= 2) {
        if (activePhase === "summary") {
          summaryStatus = "succeeded";
          processStage = "summary";
          runStatus = "completed";
        } else {
          identificationAttempts += 1;
          processStage = "identification";
          identificationStatus = identificationAttempts === 1 ? "provider_error" : "succeeded";
          // Keep the aggregate row stale on the first failed identification
          // to model the Android report: the chapter row is already failed,
          // but the run endpoint has not reconciled yet.
          runStatus = identificationAttempts === 1 ? "running" : "completed";
        }
        activePhase = "";
      }
    }
    return {
      project: { id: "project-identification-gate", name: "识别阶段门控工程", status: "pending", currentStage: 2 },
      snapshot: {
        id: "snapshot-identification-gate",
        mode: "semi_automatic",
        processingMode: "semi_automatic",
        configJson: JSON.stringify({ autoRetryCount: 0 }),
      },
      source: { id: "source-identification-gate", revision: 1 },
      split: { id: "split-identification-gate", revision: 1 },
      summaryRun: run(),
      chapters: [{
        id: "chapter-identification-gate",
        title: "识别门控章节",
        text: "原文识别门控章节",
        summary: {
          summaryStatus,
          identificationStatus,
          summaryJson: summaryStatus === "succeeded" ? JSON.stringify({ plot: "summary" }) : "",
          identificationJson: identificationStatus === "succeeded" ? JSON.stringify({ scenes: [] }) : "",
          ...(identificationStatus === "provider_error" ? { errorKind: "provider_error", errorMessage: "服务商连接中断" } : {}),
        },
      }],
    };
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-identification-gate/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-identification-gate/workspace")) return workspace();
    if (url === "/api/projects/project-identification-gate/workbench-checkpoint" && method === "PUT") return { checkpoint: {} };
    if (url === "/api/projects/project-identification-gate/summary-runs" && method === "GET") return { runs: [run()] };
    if (url === "/api/summary-runs/run-identification-gate/process" && method === "POST") {
      const body = init.body ? JSON.parse(init.body) : {};
      processStages.push(body.stage ?? "all");
      activePhase = body.stage ?? "all";
      phasePolls = 0;
      return { run: run() };
    }
    throw new Error(`unexpected identification gate request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });

  const first = await bridge.invoke("start_pipeline", { request: { projectId: "project-identification-gate" } });
  assert.equal(first.success, true);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(processStages, ["summary"]);

  const firstContinue = await bridge.invoke("start_pipeline", {
    request: { projectId: "project-identification-gate", continueToIdentification: true },
  });
  assert.equal(firstContinue.success, true);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(processStages, ["summary"]);

  const firstIdentificationStart = await bridge.invoke("start_pipeline", {
    request: { projectId: "project-identification-gate" },
  });
  assert.equal(firstIdentificationStart.success, true);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(processStages, ["summary", "identification"]);
  assert.ok(events.some((event) => event.event === "pipeline-error"
    && event.payload.stage === 3
    && event.payload.code === "IDENTIFICATION_INCOMPLETE"), "identification failures must publish a stage-3 error");
  assert.ok(events.some((event) => event.event === "pipeline-progress"
    && event.payload.status === "pending"
    && event.payload.stage === 3
    && event.payload.activeChapterTitles?.length === 0), "terminal identification failures must clear the stale active title");

  // Once the user is already on stage 3, the ordinary Start button is the
  // recovery path after a failed identification run. It must bypass the old
  // project-error guard and start the durable identification worker again
  // instead of leaving an empty stage.
  runStatus = "completed_with_issues";
  const retryStart = await bridge.invoke("start_pipeline", {
    request: { projectId: "project-identification-gate" },
  });
  assert.equal(retryStart.success, true);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(processStages, ["summary", "identification", "identification"]);
  assert.ok(events.some((event) => event.event === "pipeline-stage-complete"
    && event.payload.stage === 3
    && event.payload.operation === "identification"), "recovered stage-3 Start must complete the identification lane");
});

test("an in-flight identification keeps project running through workbench refreshes", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const events = [];
  let identificationStatus = "queued";
  let runStatus = "completed";
  let finishWorker;
  let observeProgress;
  const worker = new Promise((resolve) => { finishWorker = resolve; });
  const progress = new Promise((resolve) => { observeProgress = resolve; });
  let startSettled = false;
  const run = () => ({
    id: "run-active-identification",
    status: runStatus,
    processStage: "identification",
    sourceId: "source-active-identification",
    sourceRevision: 1,
    splitRevision: 1,
  });
  const workspace = () => ({
    project: { id: "project-active-identification", name: "运行中识别验收", status: "pending", currentStage: 3 },
    snapshot: { id: "snapshot-active-identification", mode: "semi_automatic", configJson: JSON.stringify({ autoRetryCount: 0 }) },
    source: { id: "source-active-identification", revision: 1 },
    split: { revision: 1 },
    summaryRun: run(),
    chapters: [{
      id: "chapter-active-identification", title: "处理中章节", text: "中性章节原文",
      summary: {
        summaryStatus: "succeeded", summaryJson: JSON.stringify({ plot: "neutral" }),
        identificationStatus,
        identificationJson: identificationStatus === "succeeded" ? JSON.stringify({ scenes: [] }) : "",
      },
    }],
  });
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-active-identification/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-active-identification/workspace")) return workspace();
    if (url === "/api/projects/project-active-identification/summary-runs") return { runs: [run()] };
    if (url === "/api/summary-runs/run-active-identification/process" && init.method === "POST") {
      assert.equal(JSON.parse(init.body).stage, "identification");
      identificationStatus = "processing";
      // The aggregate run can report terminal before the chapter row has
      // published its identification payload. The bridge must keep polling
      // the phase read model instead of returning to the Start button.
      runStatus = "completed";
      void worker.then(() => {
        identificationStatus = "succeeded";
        runStatus = "completed";
      });
      return { run: run() };
    }
    throw new Error(`unexpected active identification request: ${init.method ?? "GET"} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => {
      events.push(message);
      if (message.event === "pipeline-progress" && message.payload.activeChapterTitles?.length) observeProgress();
    } } }),
  });
  const start = bridge.invoke("start_pipeline", { request: { projectId: "project-active-identification" } }).finally(() => { startSettled = true; });
  try {
    await progress;
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(startSettled, false, "a terminal aggregate run must not end an active identification phase");
    const runningFrame = events.findLast((event) => event.event === "pipeline-project-status");
    assert.equal(runningFrame.payload.status, "running", "the footer must remain on Pause while identification is active");
    assert.equal(runningFrame.payload.currentStage, 3);
    const refreshed = await bridge.invoke("get_project", { id: "project-active-identification" });
    assert.equal(refreshed.success, true);
    assert.equal(refreshed.data.project.status, "running", "a workbench refresh must preserve the same running state as the task logs");
    assert.equal(refreshed.data.project.currentStage, 3);
    assert.deepEqual(events.findLast((event) => event.event === "pipeline-progress").payload.activeTaskLogs.map((task) => task.label), ["场景识别：处理中章节（进行中）"]);
  } finally {
    finishWorker();
    await start;
  }
  const settled = await bridge.invoke("get_project", { id: "project-active-identification" });
  assert.equal(settled.data.project.status, "pending", "only a settled batch returns the footer to Start/Continue");
  assert.equal(settled.data.project.currentStage, 3);
});

test("a paused summary run is resumed before the worker is dispatched", async () => {
  const { result, backend } = await runSummaryPipeline({ initialRunStatus: "paused" });
  assert.equal(result.success, true);
  assert.equal(result.data?.success ?? true, true);
  assert.equal(backend.continueCalls, 1);
  assert.equal(backend.processCalls, 1);
  assert.equal(backend.events.some((event) => event.event === "pipeline-error"), false);
});

test("a concurrent summary worker lock is observed without hanging or surfacing a false failure", async () => {
  const { result, backend } = await runSummaryPipeline({ conflict: true });
  assert.equal(result.success, true);
  assert.equal(result.data?.success ?? true, true);
  assert.equal(backend.processCalls, 1);
  assert.ok(backend.summaryRunCalls >= 2, "the bridge continues polling the authoritative worker after a lock response");
  assert.equal(backend.events.some((event) => event.event === "pipeline-error"), false);
});

test("a terminal summary batch with failed chapters clears the processing indicator", async () => {
  const { result, backend } = await runSummaryPipeline({ terminalWithIssues: true });
  assert.equal(result.success, true);
  assert.equal(result.data?.success ?? true, true);
  const terminalProgress = backend.events.find((event) => event.event === "pipeline-progress" && event.payload.status === "pending");
  assert.ok(terminalProgress, "terminal summary progress must clear the running state");
  assert.deepEqual(terminalProgress.payload.activeChapterTitles, []);
  assert.equal(terminalProgress.payload.chapterId, "");
  assert.equal(terminalProgress.payload.completedChapterCount, 0);
  assert.equal(terminalProgress.payload.totalChapterCount, 1);
  assert.ok(backend.events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "pending"
    && event.payload.currentStage === 2));
});

test("terminal chapter failures clear processing even when the aggregate run status lags", async () => {
  const { result, backend } = await runSummaryPipeline({ terminalWithIssues: true, staleAggregateStatus: true });
  assert.equal(result.success, true);
  assert.equal(result.data?.success ?? true, true);
  const terminalProgress = backend.events.find((event) => event.event === "pipeline-progress" && event.payload.status === "pending");
  assert.ok(terminalProgress, "terminal chapter rows must clear the processing indicator without waiting for run reconciliation");
  assert.deepEqual(terminalProgress.payload.activeChapterTitles, []);
  assert.equal(terminalProgress.payload.chapterId, "");
  assert.ok(backend.events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "pending"
    && event.payload.currentStage === 2));
});

test("semi-automatic summary retries transient HTTP 400 failures as one configured batch", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const events = [];
  const processBodies = [];
  let runStatus = "running";
  let chapterStatus = "queued";
  let processGeneration = 0;
  let workerPolls = 0;
  const run = () => ({
    id: "run-transient-summary",
    status: runStatus,
    processStage: "summary",
    sourceId: "source-transient-summary",
    sourceRevision: 1,
    splitRevision: 1,
  });
  const workspace = () => {
    if (processGeneration > 0) {
      workerPolls += 1;
      if (workerPolls >= 2) {
        chapterStatus = processGeneration === 1 ? "failed" : "succeeded";
        runStatus = processGeneration === 1 ? "completed_with_issues" : "completed";
      }
    }
    const failed = chapterStatus === "failed";
    return {
      project: { id: "project-transient-summary", name: "瞬态重试工程", status: "pending", currentStage: 2 },
      snapshot: {
        id: "snapshot-transient-summary",
        mode: "semi_automatic",
        processingMode: "semi_automatic",
        // A zero delay keeps this regression test fast while still exercising
        // the configured auto retry count and selected batch request.
        configJson: JSON.stringify({ autoRetryCount: 1, summaryModelConfig: { retryDelaySeconds: 0 }, concurrency: 2 }),
      },
      source: { id: "source-transient-summary", revision: 1 },
      split: { id: "split-transient-summary", revision: 1 },
      summaryRun: run(),
      chapters: [{
        id: "chapter-transient-summary",
        title: "瞬态章节",
        text: "网络波动重试章节",
        summary: {
          summaryStatus: failed ? "provider_error" : chapterStatus,
          identificationStatus: "queued",
          summaryJson: failed ? "" : JSON.stringify({ plot: "transient retry succeeded" }),
          identificationJson: "",
          ...(failed ? { errorKind: "provider_error", errorMessage: "provider returned HTTP 400" } : {}),
        },
      }],
    };
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-transient-summary/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-transient-summary/workspace")) return workspace();
    if (url === "/api/projects/project-transient-summary/summary-runs" && method === "GET") return { runs: [run()] };
    if (url === "/api/summary-runs/run-transient-summary/process" && method === "POST") {
      const body = init.body ? JSON.parse(init.body) : {};
      processBodies.push(body);
      processGeneration += 1;
      workerPolls = 0;
      runStatus = "running";
      if (processGeneration === 1) throw new Error("provider returned HTTP 400");
      return { run: run() };
    }
    throw new Error(`unexpected transient retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });

  const result = await bridge.invoke("start_pipeline", { request: { projectId: "project-transient-summary" } });
  assert.equal(result.success, true);
  assert.equal(processBodies.length, 2, "a transient failure is retried once at the summary stage");
  assert.deepEqual(processBodies[0].stage, "summary");
  assert.deepEqual(processBodies[1].stage, "summary");
  assert.deepEqual(processBodies[1].chapterIds, ["chapter-transient-summary"], "the retry is submitted as a selected stage batch");
  assert.ok(events.some((event) => event.event === "pipeline-retry" && event.payload.retryStage === "summary"));
  assert.equal(events.some((event) => event.event === "pipeline-error"), false);
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "pending"
    && event.payload.currentStage === 2), "the settled retry returns to the summary review boundary");
});

test("semi-automatic retry waits do not publish failed chapters as active slots", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const events = [];
  const processBodies = [];
  let processGeneration = 0;
  let workerPolls = 0;
  let runStatus = "running";
  const run = () => ({
    id: "run-retry-slot-release",
    status: runStatus,
    processStage: "summary",
    sourceId: "source-retry-slot-release",
    sourceRevision: 1,
    splitRevision: 1,
  });
  const chapter = (id, title, status) => ({
    id,
    title,
    order: id.endsWith("0") ? 0 : 1,
    text: `${title}原文`,
    summary: {
      summaryStatus: status,
      identificationStatus: "queued",
      summaryJson: status === "succeeded" ? JSON.stringify({ plot: title }) : "",
      identificationJson: "",
      ...(status === "failed"
        ? { errorKind: "provider_error", errorMessage: "provider returned HTTP 400" }
        : {}),
    },
  });
  const workspace = () => {
    if (processGeneration > 0) {
      workerPolls += 1;
      if (workerPolls >= 2) {
        runStatus = processGeneration === 1 ? "completed_with_issues" : "completed";
      }
    }
    const status = processGeneration === 0
      ? "queued"
      : runStatus === "completed_with_issues"
        ? "failed"
        : runStatus === "completed"
          ? "succeeded"
          : "processing";
    return {
      project: { id: "project-retry-slot-release", name: "重试槽位工程", status: "running", currentStage: 2 },
      snapshot: {
        id: "snapshot-retry-slot-release",
        mode: "semi_automatic",
        processingMode: "semi_automatic",
        configJson: JSON.stringify({ autoRetryCount: 1, summaryModelConfig: { retryDelaySeconds: 0.05 }, concurrency: 3 }),
      },
      source: { id: "source-retry-slot-release", revision: 1 },
      split: { id: "split-retry-slot-release", revision: 1 },
      summaryRun: run(),
      chapters: [chapter("chapter-retry-slot-0", "失败章节一", status), chapter("chapter-retry-slot-1", "失败章节二", status)],
    };
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-retry-slot-release/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-retry-slot-release/workspace")) return workspace();
    if (url === "/api/projects/project-retry-slot-release/summary-runs" && method === "GET") return { runs: [run()] };
    if (url === "/api/summary-runs/run-retry-slot-release/process" && method === "POST") {
      const body = init.body ? JSON.parse(init.body) : {};
      processBodies.push(body);
      processGeneration += 1;
      workerPolls = 0;
      runStatus = "running";
      return { run: run() };
    }
    throw new Error(`unexpected retry slot request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });

  const result = await bridge.invoke("start_pipeline", { request: { projectId: "project-retry-slot-release" } });
  assert.equal(result.success, true);
  assert.equal(processBodies.length, 2, "the failed stage is retried as one selected batch");
  assert.deepEqual(processBodies[1].chapterIds, ["chapter-retry-slot-0", "chapter-retry-slot-1"]);
  const firstRetryIndex = events.findIndex((event) => event.event === "pipeline-retry");
  assert.ok(firstRetryIndex >= 0, "the retry event is published");
  const waitingFrame = events
    .slice(0, firstRetryIndex)
    .findLast((event) => event.event === "pipeline-progress" && event.payload.retryWaiting === true);
  assert.ok(waitingFrame, "the bridge publishes an explicit retry-wait frame");
  assert.deepEqual(waitingFrame.payload.activeChapterTitles, [], "failed chapters release the visible active pool while waiting");
  assert.deepEqual(waitingFrame.payload.activeTaskLogs, [], "retry delay does not create phantom active task logs");
  assert.equal(waitingFrame.payload.status, "running", "Pause remains available during retry delay");
});

test("summary chapter retries expose the active chapter and clear it when settled", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const events = [];
  const calls = [];
  const chapter = neutralChapter("chapter-0", "succeeded", "中性重试章节");
  const workspace = {
    project: { id: "project-neutral", name: "中性验收工程", status: "pending", currentStage: 2 },
    snapshot: { id: "snapshot-neutral", templateId: "" },
    source: { id: "source-neutral", revision: 1 },
    split: { id: "split-neutral", revision: 1 },
    summaryRun: { id: "run-neutral", status: "completed", sourceId: "source-neutral", sourceRevision: 1, splitRevision: 1 },
    chapters: [chapter],
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-neutral/settings") return { settings: settings() };
    if (url === "/api/projects/project-neutral/settings/impact" && method === "POST") return { preview: { lock: null } };
    if (url.startsWith("/api/projects/project-neutral/workspace")) return workspace;
    if (url === "/api/projects/project-neutral/summary-runs") return { runs: [workspace.summaryRun] };
    if (url === "/api/summary-runs/run-neutral/chapters/chapter-0/regenerate" && method === "POST") {
      return {
        chapter: {
          id: "chapter-0",
          title: "中性重试章节",
          summaryStatus: "succeeded",
          identificationStatus: "succeeded",
          summaryJson: JSON.stringify({ plot: "neutral" }),
          identificationJson: JSON.stringify({ scenes: [] }),
        },
      };
    }
    if (url === "/api/summary-runs/run-neutral/scene-candidates") return { candidates: [] };
    if (url === "/api/summary-runs/run-neutral/approved-scenes" && method === "POST") return { set: { scenes: [], categoryRules: [] } };
    throw new Error(`unexpected summary retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const result = await bridge.invoke("regenerate_summary", { projectId: "project-neutral", chapterIds: ["chapter-0"] });
  assert.equal(result.success, true);
  const running = events.find((event) => event.event === "pipeline-progress" && event.payload.status === "running");
  assert.ok(running, "retry progress event is emitted");
  assert.equal(running.payload.chapterId, "chapter-0");
  assert.deepEqual(running.payload.activeChapterTitles, ["中性重试章节"]);
  assert.equal(running.payload.chapterTitle, "正在重试总结：中性重试章节");
  const terminal = events.find((event) => event.event === "pipeline-progress" && event.payload.status === "pending");
  assert.ok(terminal, "retry completion clears the progress indicator");
  assert.deepEqual(terminal.payload.activeChapterTitles, []);
  assert.equal(terminal.payload.chapterId, "");
  const retryCall = calls.find((call) => call.url.endsWith("/regenerate"));
  assert.equal(JSON.parse(retryCall.init.body).useCurrentModel, true);
});

test("multi-chapter summary retries use one selected concurrent stage batch", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const calls = [];
  const events = [];
  let activePhase = "";
  let phasePolls = 0;
  let runStatus = "completed_with_issues";
  const run = {
    id: "run-batch-retry",
    status: runStatus,
    processStage: "summary",
    sourceId: "source-batch-retry",
    sourceRevision: 1,
    splitRevision: 1,
  };
  const chapter = (id, title, status) => ({
    id,
    title,
    text: `${title}原文`,
    summary: {
      summaryStatus: status,
      identificationStatus: "queued",
      summaryJson: status === "succeeded" ? JSON.stringify({ plot: title }) : "",
      identificationJson: "",
      ...(status === "provider_error" ? { errorKind: "provider_error", errorMessage: "provider request timed out" } : {}),
    },
  });
  let chapters = [
    chapter("chapter-batch-0", "批量章节一", "provider_error"),
    chapter("chapter-batch-1", "批量章节二", "provider_error"),
  ];
  const workspace = () => {
    if (activePhase) {
      phasePolls += 1;
      if (phasePolls >= 2) {
        chapters = chapters.map((item) => ({
          ...item,
          summary: {
            ...item.summary,
            summaryStatus: "succeeded",
            summaryJson: JSON.stringify({ plot: item.title }),
            errorKind: null,
            errorMessage: null,
          },
        }));
        runStatus = "completed";
        run.status = runStatus;
        activePhase = "";
      }
    }
    return {
      project: { id: "project-batch-retry", name: "批量重试工程", status: "pending", currentStage: 2 },
      snapshot: {
        id: "snapshot-batch-retry",
        mode: "semi_automatic",
        processingMode: "semi_automatic",
        configJson: JSON.stringify({ autoRetryCount: 0 }),
      },
      source: { id: "source-batch-retry", revision: 1 },
      split: { id: "split-batch-retry", revision: 1 },
      summaryRun: run,
      chapters,
    };
  };
  const requestJson = async (url, init = {}) => {
    calls.push({ url, init });
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-batch-retry/settings") return { settings: settings() };
    if (url === "/api/projects/project-batch-retry/settings/impact" && method === "POST") return { preview: { lock: null } };
    if (url.startsWith("/api/projects/project-batch-retry/workspace")) return workspace();
    if (url === "/api/projects/project-batch-retry/summary-runs") return { runs: [run] };
    if (url === "/api/summary-runs/run-batch-retry/process" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      assert.equal(body.stage, "summary");
      assert.equal(body.useCurrentModel, true);
      assert.deepEqual(new Set(body.chapterIds), new Set(["chapter-batch-0", "chapter-batch-1"]));
      activePhase = "summary";
      phasePolls = 0;
      runStatus = "running";
      run.status = runStatus;
      return { run };
    }
    if (url.endsWith("/regenerate") && method === "POST") {
      throw new Error("multi-chapter retry must not call the single-chapter endpoint");
    }
    throw new Error(`unexpected batch retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const result = await bridge.invoke("retry_failed", {
    projectId: "project-batch-retry",
    chapterIds: ["chapter-batch-0", "chapter-batch-1"],
    summaryOnly: true,
  });
  assert.equal(result.success, true);
  const processCalls = calls.filter((call) => call.url.endsWith("/process"));
  assert.equal(processCalls.length, 1);
  assert.equal(calls.some((call) => call.url.endsWith("/regenerate")), false);
  assert.ok(events.some((event) => event.event === "pipeline-progress"
    && event.payload.status === "running"
    && event.payload.activeChapterTitles?.length === 2), "batch retry publishes both active chapter logs");
});

test("identification-only retry stays on the identification stage", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const calls = [];
  const events = [];
  let identificationStatus = "provider_error";
  const run = {
    id: "run-identification-retry",
    status: "completed",
    processStage: "identification",
    sourceId: "source-identification-retry",
    sourceRevision: 1,
    splitRevision: 1,
  };
  const workspace = () => ({
    project: { id: "project-identification-retry", name: "识别重试工程", status: "pending", currentStage: 3 },
    snapshot: {
      id: "snapshot-identification-retry",
      mode: "semi_automatic",
      processingMode: "semi_automatic",
      configJson: JSON.stringify({ autoRetryCount: 0 }),
    },
    source: { id: "source-identification-retry", revision: 1 },
    split: { id: "split-identification-retry", revision: 1 },
    summaryRun: run,
    chapters: [{
      id: "chapter-identification-retry",
      title: "识别失败章节",
      order: 0,
      text: "原文识别失败章节",
      summary: {
        summaryStatus: "succeeded",
        identificationStatus,
        summaryJson: JSON.stringify({ plot: "已完成总结" }),
        identificationJson: identificationStatus === "succeeded" ? JSON.stringify({ scenes: [] }) : "",
        errorKind: identificationStatus === "succeeded" ? null : "provider_error",
        errorMessage: identificationStatus === "succeeded" ? null : "服务商连接中断",
      },
    }],
  });
  const requestJson = async (url, init = {}) => {
    calls.push({ url, init });
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-identification-retry/settings") return { settings: settings() };
    if (url === "/api/projects/project-identification-retry/settings/impact" && method === "POST") return { preview: { lock: null } };
    if (url.startsWith("/api/projects/project-identification-retry/workspace")) return workspace();
    if (url === "/api/projects/project-identification-retry/summary-runs") return { runs: [run] };
    if (url === "/api/summary-runs/run-identification-retry/chapters/chapter-identification-retry/regenerate" && method === "POST") {
      const body = JSON.parse(init.body);
      assert.equal(body.useCurrentModel, true);
      assert.equal(body.stage, "identification", "semi-automatic identification retries must select the identification lane");
      identificationStatus = "succeeded";
      return {
        chapter: {
          id: "chapter-identification-retry",
          title: "识别失败章节",
          summaryStatus: "succeeded",
          identificationStatus: "succeeded",
          summaryJson: JSON.stringify({ plot: "已完成总结" }),
          identificationJson: JSON.stringify({ scenes: [] }),
        },
      };
    }
    throw new Error(`unexpected identification retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const result = await bridge.invoke("retry_failed", {
    projectId: "project-identification-retry",
    chapterIds: ["chapter-identification-retry"],
    identificationOnly: true,
  });
  assert.equal(result.success, true);
  assert.ok(calls.some((call) => call.url.endsWith("/regenerate")), "retry_failed must dispatch chapter regeneration");
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "running"
    && event.payload.currentStage === 3), "identification retry must publish a stage-3 running state");
  assert.ok(events.some((event) => event.event === "pipeline-progress"
    && event.payload.operation === "identification"
    && event.payload.stage === 3), "identification retry must publish identification progress");
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "pending"
    && event.payload.currentStage === 3), "semi-automatic identification retry must remain at the stage-3 review gate");
});

test("summary-only retry does not follow an identification error", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const calls = [];
  const events = [];
  const run = {
    id: "run-summary-only-retry",
    status: "completed",
    processStage: "summary",
    sourceId: "source-summary-only-retry",
    sourceRevision: 1,
    splitRevision: 1,
  };
  let summaryStatus = "provider_error";
  const workspace = () => ({
    project: { id: "project-summary-only-retry", name: "总结重试工程", status: "pending", currentStage: 2 },
    snapshot: {
      id: "snapshot-summary-only-retry",
      mode: "semi_automatic",
      processingMode: "semi_automatic",
      configJson: JSON.stringify({ autoRetryCount: 0 }),
    },
    source: { id: "source-summary-only-retry", revision: 1 },
    split: { id: "split-summary-only-retry", revision: 1 },
    summaryRun: run,
    chapters: [{
      id: "chapter-summary-only-retry",
      title: "总结失败章节",
      order: 0,
      text: "原文总结失败章节",
      summary: {
        summaryStatus,
        identificationStatus: "queued",
        summaryJson: summaryStatus === "succeeded" ? JSON.stringify({ plot: "已完成总结" }) : "",
        identificationJson: "",
        errorKind: summaryStatus === "succeeded" ? null : "provider_error",
        errorMessage: summaryStatus === "succeeded" ? null : "服务商连接中断",
      },
    }],
  });
  const requestJson = async (url, init = {}) => {
    calls.push({ url, init });
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-summary-only-retry/settings") return { settings: settings() };
    if (url === "/api/projects/project-summary-only-retry/settings/impact" && method === "POST") return { preview: { lock: null } };
    if (url.startsWith("/api/projects/project-summary-only-retry/workspace")) return workspace();
    if (url === "/api/projects/project-summary-only-retry/summary-runs") return { runs: [run] };
    if (url === "/api/summary-runs/run-summary-only-retry/chapters/chapter-summary-only-retry/regenerate" && method === "POST") {
      const body = JSON.parse(init.body);
      assert.equal(body.stage, "summary", "summaryOnly retry must select the summary lane");
      assert.equal(body.identificationOnly, undefined);
      summaryStatus = "succeeded";
      return {
        chapter: {
          id: "chapter-summary-only-retry",
          title: "总结失败章节",
          summaryStatus: "succeeded",
          identificationStatus: "queued",
          summaryJson: JSON.stringify({ plot: "已完成总结" }),
          identificationJson: "",
        },
      };
    }
    throw new Error(`unexpected summary-only retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const result = await bridge.invoke("retry_failed", {
    projectId: "project-summary-only-retry",
    chapterIds: ["chapter-summary-only-retry"],
    summaryOnly: true,
  });
  assert.equal(result.success, true);
  assert.ok(calls.some((call) => call.url.endsWith("/regenerate")), "summary-only retry must dispatch chapter regeneration");
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "running"
    && event.payload.currentStage === 2), "summary-only retry must publish a stage-2 running state");
  assert.ok(events.some((event) => event.event === "pipeline-progress"
    && event.payload.operation === "summary"
    && event.payload.stage === 2), "summary-only retry must publish summary progress");
});

test("Continue from stage 3 fills an incomplete summary before identification", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const events = [];
  const processStages = [];
  let activePhase = "";
  let phasePolls = 0;
  let summaryStatus = "provider_error";
  let identificationStatus = "queued";
  let runStatus = "completed";
  const run = {
    id: "run-summary-fill",
    status: runStatus,
    processStage: "summary",
    sourceId: "source-summary-fill",
    sourceRevision: 1,
    splitRevision: 1,
  };
  const workspace = () => {
    if (activePhase) {
      phasePolls += 1;
      if (phasePolls >= 2) {
        if (activePhase === "summary") {
          summaryStatus = "succeeded";
          runStatus = "completed";
        } else {
          identificationStatus = "succeeded";
          runStatus = "completed";
        }
        activePhase = "";
      }
    }
    return {
      project: { id: "project-summary-fill", name: "总结补齐工程", status: "pending", currentStage: 3 },
      snapshot: { id: "snapshot-summary-fill", mode: "semi_automatic", processingMode: "semi_automatic" },
      source: { id: "source-summary-fill", revision: 1 },
      split: { id: "split-summary-fill", revision: 1 },
      summaryRun: run,
      chapters: [{
        id: "chapter-summary-fill",
        title: "补齐章节",
        text: "原文补齐章节",
        summary: {
          summaryStatus,
          identificationStatus,
          summaryJson: summaryStatus === "succeeded" ? JSON.stringify({ plot: "summary" }) : "",
          identificationJson: identificationStatus === "succeeded" ? JSON.stringify({ scenes: [] }) : "",
          ...(summaryStatus !== "succeeded" ? { errorKind: "provider_error", errorMessage: "服务商连接中断" } : {}),
        },
      }],
    };
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-summary-fill/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-summary-fill/workspace")) return workspace();
    if (url === "/api/projects/project-summary-fill/workbench-checkpoint" && method === "PUT") return { checkpoint: { stage: 3 } };
    if (url === "/api/projects/project-summary-fill/summary-runs" && method === "GET") return { runs: [run] };
    if (url === "/api/summary-runs/run-summary-fill/process" && method === "POST") {
      const body = init.body ? JSON.parse(init.body) : {};
      processStages.push(body.stage ?? "all");
      activePhase = body.stage ?? "all";
      phasePolls = 0;
      runStatus = "running";
      return { run };
    }
    throw new Error(`unexpected summary fill request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  // The legacy Continue handler navigates to stage 3 before invoking Start.
  // Preserve that ordering here to reproduce the Android report.
  const navigation = await bridge.invoke("goto_stage", { projectId: "project-summary-fill", stage: 3 });
  assert.equal(navigation.success, true);
  const started = await bridge.invoke("start_pipeline", { request: { projectId: "project-summary-fill" } });
  assert.equal(started.success, true);
  await new Promise((resolve) => setTimeout(resolve, 50));
  assert.deepEqual(processStages, ["summary"], "stage-3 Continue must dispatch summary when one chapter is still incomplete");
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.currentStage === 2), "incomplete summary must move the project back to stage 2");
});

test("merge checkpoint is persisted and restored during project hydration", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const project = { id: "project-merge-checkpoint", name: "合并检查点工程", status: "pending" };
  const workspace = {
    project,
    snapshot: { id: "snapshot-merge-checkpoint", mode: "semi_automatic", processingMode: "semi_automatic" },
    source: { id: "source-merge-checkpoint", revision: 1 },
    split: { revision: 1 },
    summaryRun: { id: "run-merge-checkpoint", status: "completed", processStage: "identification" },
    workbenchCheckpoint: {
      projectId: project.id,
      sourceId: "source-merge-checkpoint",
      sourceRevision: 1,
      splitRevision: 1,
      stage: 5,
    },
    chapters: [],
  };
  const requestJson = async (url) => {
    if (url === "/api/projects") return { projects: [project] };
    if (url.startsWith(`/api/projects/${project.id}/workspace`)) return workspace;
    if (url === `/api/projects/${project.id}/settings`) return { settings: settings() };
    throw new Error(`unexpected checkpoint hydration request: ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });
  const result = await bridge.invoke("list_projects");
  assert.equal(result.success, true);
  assert.equal(result.data.projects[0].currentStage, 5);
});

test("project catalog hydrates automatic mode and configured concurrency without a snapshot", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const requestJson = async (url) => {
    if (url === "/api/projects/catalog") {
      return {
        projects: [{
          id: "project-catalog-automatic",
          name: "自动目录工程",
          processingMode: "automatic",
          concurrency: 5,
          targetCharacters: 1200,
          autoRetryCount: 2,
          hasRunningTask: false,
        }],
      };
    }
    throw new Error(`unexpected catalog request: ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });
  const result = await bridge.invoke("list_projects");
  assert.equal(result.success, true);
  const project = result.data.projects[0];
  assert.equal(project.processingMode, "automatic");
  assert.equal(project.defaultMode, "auto");
  assert.equal(project.concurrency, 5);
  assert.equal(project.expandWordCount, 1200);
  assert.equal(project.autoRetryCount, 2);
});

test("Web automatic resume recognizes active rewrite work after summary run completion", async (t) => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  const previousDocument = globalThis.document;
  globalThis.window = { location: { origin: "http://renovel.test" } };
  globalThis.document = {};
  const calls = [];
  const bridge = createWorkbenchBridge({
    requestJson: async (url, init = {}) => {
      calls.push({ url, init });
      if (url.endsWith("/activity/lease")) return { acquired: false };
      throw new Error(`unexpected Web resume request: ${url}`);
    },
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });
  try {
    bridge.ensureWebExecution("project-web-resume", "completed", "automatic", [
      { chapterId: "chapter-1", stage: 4, status: "running", kind: "scene" },
    ]);
    for (let attempt = 0; attempt < 50 && !calls.length; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 5));
    }
    assert.equal(calls[0]?.url, "/api/projects/project-web-resume/activity/lease");
    assert.equal(calls[0]?.init.method, "POST");
  } finally {
    globalThis.window = previousWindow;
    globalThis.document = previousDocument;
  }
});

function createNavigationBackend(summarySkipChapterIds) {
  const calls = [];
  const events = [];
  const chapters = [
    { ...neutralChapter("chapter-0", "succeeded", "第一章"), summary: summary("succeeded") },
    { ...neutralChapter("chapter-4", "succeeded", "第五章"), summary: summary("succeeded") },
  ];
  const workspace = {
    project: { id: "project-neutral", name: "中性验收工程", status: "pending", currentStage: 4 },
    snapshot: { id: "snapshot-neutral", mode: "automatic", processingMode: "automatic", templateId: "" },
    source: { id: "source-neutral", revision: 1 },
    split: { id: "split-neutral", revision: 1 },
    summaryRun: { id: "run-neutral", status: "completed", sourceId: "source-neutral", sourceRevision: 1, splitRevision: 1 },
    summarySkipChapterIds,
    chapters,
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url.startsWith("/api/projects/project-neutral/workspace")) return workspace;
    if (url === "/api/projects/project-neutral/workbench-checkpoint" && method === "PUT") return { checkpoint: { stage: 5 } };
    if (url === "/api/projects/project-neutral/settings") return { settings: settings(summarySkipChapterIds) };
    if (url === "/api/projects/project-neutral/summary-runs") return { runs: [workspace.summaryRun] };
    if (url === "/api/summary-runs/run-neutral/scene-candidates") {
      return {
        candidates: chapters.map((chapter) => ({
          id: `candidate-${chapter.id}`,
          chapterId: chapter.id,
          reviewRequired: false,
          source: { categoryId: "neutral", startParagraphId: "p1", endParagraphId: "p1", startQuote: "中性", endQuote: "中性" },
        })),
      };
    }
    if (url === "/api/summary-runs/run-neutral/approved-scenes" && method === "POST") {
      const body = JSON.parse(init.body);
      if (body.chapterIds.includes("chapter-4")) throw new Error("skipped chapter must not be reviewed");
      calls.push({ approvedBody: body });
      return { set: { scenes: [], categoryRules: [] } };
    }
    throw new Error(`unexpected fake navigation request: ${method} ${url}`);
  };
  return {
    calls,
    events,
    bridgeOptions: {
      requestJson,
      authFetch: async () => { throw new Error("authFetch is not part of this test"); },
      iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
    },
  };
}

test("stage navigation keeps skipped summary failures out of default scene approval", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const backend = createNavigationBackend(["chapter-4"]);
  const bridge = createWorkbenchBridge(backend.bridgeOptions);
  const result = await bridge.invoke("goto_stage", { projectId: "project-neutral", stage: 5 });
  assert.equal(result.success, true);
  assert.equal(result.data?.success ?? true, true);
  const approval = backend.calls.find((call) => call.approvedBody)?.approvedBody;
  assert.deepEqual(approval.chapterIds, ["chapter-0"]);
  assert.deepEqual(approval.decisions.map((decision) => decision.chapterId ?? decision.candidateId), ["candidate-chapter-0"]);
  const checkpoint = backend.calls.find((call) => call.url?.endsWith("/workbench-checkpoint"));
  assert.equal(JSON.parse(checkpoint.init.body).stage, 5, "entering merge must persist the stage checkpoint");
});

test("stage navigation skips the approval request when every chapter is original fallback", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const backend = createNavigationBackend(["chapter-0", "chapter-4"]);
  const bridge = createWorkbenchBridge(backend.bridgeOptions);
  const result = await bridge.invoke("goto_stage", { projectId: "project-neutral", stage: 5 });
  assert.equal(result.success, true);
  assert.equal(result.data?.success ?? true, true);
  assert.equal(backend.calls.some((call) => call.approvedBody), false);
});

test("completed rewrite batches can continue to merge with original fallback chapters", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const events = [];
  const failingChapters = [
    {
      ...neutralChapter("chapter-failed", "succeeded", "失败章节"),
      needsRewrite: true,
      rewriteReason: { scenes: [{ id: "scene-failed" }] },
      currentRewrite: { status: "error", errorInfo: "provider timeout" },
    },
    {
      ...neutralChapter("chapter-short", "succeeded", "短结果章节"),
      needsRewrite: true,
      rewriteReason: { scenes: [{ id: "scene-short" }] },
      currentRewrite: { status: "completed", text: "短结果", qualityStatus: "too_short" },
    },
  ];
  // Prime the bridge's batch-terminal marker with a settled rewrite batch
  // that has no approved scene windows. The subsequent workspace deliberately
  // exposes one provider failure and one too-short candidate; Continue must
  // still enter merge and let export fall back to each source text.
  let chapters = failingChapters.map((chapter) => ({
    ...chapter,
    needsRewrite: false,
    rewriteReason: {},
    currentRewrite: {},
  }));
  const workspace = {
    project: { id: "project-neutral", name: "中性验收工程", status: "pending", currentStage: 4 },
    snapshot: { id: "snapshot-neutral", templateId: "" },
    source: { id: "source-neutral", revision: 1 },
    split: { id: "split-neutral", revision: 1 },
    summaryRun: { id: "run-neutral", status: "completed", sourceId: "source-neutral", sourceRevision: 1, splitRevision: 1 },
    chapters,
  };
  const requestJson = async (url) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url.startsWith("/api/projects/project-neutral/workspace")) return workspace;
    if (url === "/api/projects/project-neutral/settings") return { settings: settings() };
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-neutral/summary-runs") return { runs: [workspace.summaryRun] };
    if (url === "/api/summary-runs/run-neutral/scene-candidates") return { candidates: [] };
    if (url === "/api/summary-runs/run-neutral/approved-scenes") return { set: { scenes: [], categoryRules: [] } };
    throw new Error(`unexpected fake merge request: ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const rewriteResult = await bridge.invoke("start_rewrite_stage", { projectId: "project-neutral" });
  assert.equal(rewriteResult.success, true);
  chapters = failingChapters;
  const result = await bridge.invoke("start_pipeline", { request: { projectId: "project-neutral" } });
  assert.equal(result.success, true);
  assert.equal(result.data?.success ?? true, true);
  assert.ok(events.some((event) => event.event === "pipeline-project-status" && event.payload.currentStage === 5));
});

test("resuming rewrite keeps a too-short published result visible after a settings change", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const calls = [];
  const plannedChapterIds = [];
  const generatedChapterIds = [];
  const publishedChapterIds = [];
  const chapters = [
    {
      ...neutralChapter("chapter-0", "succeeded", "已完成章节"),
      needsRewrite: true,
      rewriteReason: { scenes: [{ id: "scene-0" }] },
      currentRewrite: {
        status: "current",
        text: "已完成章节的旧模型结果",
        qualityStatus: "too_short",
        qualityConfigChanged: true,
        qualityConfigChangeReason: "rewrite model changed",
      },
    },
    {
      ...neutralChapter("chapter-1", "succeeded", "待处理章节"),
      needsRewrite: true,
      rewriteReason: { scenes: [{ id: "scene-1" }] },
    },
  ];
  const workspace = {
    project: { id: "project-neutral", name: "中性验收工程", status: "pending", currentStage: 4 },
    snapshot: { id: "snapshot-neutral", templateId: "", targetCharacters: 500 },
    source: { id: "source-neutral", revision: 1, hash: "source-hash" },
    split: { id: "split-neutral", revision: 1 },
    summaryRun: { id: "run-neutral", status: "completed", sourceId: "source-neutral", sourceRevision: 1, splitRevision: 1 },
    chapters,
  };
  const approvedScenes = chapters.map((chapter) => ({
    id: `scene-${chapter.id.slice(-1)}`,
    chapterId: chapter.id,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文", endQuote: "原文" },
  }));
  const approvedSet = { scenes: approvedScenes, categoryRules: [{ id: "literary_scene", name: "叙事场景", rule: "按原文证据范围进行安全改写", enabled: true }] };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-neutral/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-neutral/workspace")) return workspace;
    if (url === "/api/projects/project-neutral/summary-runs") return { runs: [workspace.summaryRun] };
    if (url === "/api/summary-runs/run-neutral/scene-candidates") {
      return { candidates: approvedScenes.map((scene) => ({ ...scene, reviewRequired: false })) };
    }
    if (url === "/api/summary-runs/run-neutral/approved-scenes" && method === "POST") return { set: approvedSet };
    if (url === "/api/summary-runs/run-neutral/approved-scenes" && method === "GET") return { set: approvedSet };
    if (url === "/api/rewrite/plan" && method === "POST") {
      const body = JSON.parse(init.body);
      const chapterId = body.chapters[0].chapterId;
      plannedChapterIds.push(chapterId);
      return {
        plan: {
          planId: `plan-${chapterId}`,
          targetDelta: 500,
          totalTargetDelta: 500,
          skipped: false,
          windows: [{
            windowId: `window-${chapterId}`,
            targetDelta: 500,
            startByte: 0,
            endByte: 10,
            expectedOriginalHash: "original-hash",
            originalText: `原文 ${chapterId}`,
          }],
        },
      };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body);
      const chapterId = body.chapters[0].chapterId;
      generatedChapterIds.push(chapterId);
      return { replacements: [{ windowId: `window-${chapterId}`, replacement: `原文 ${chapterId} 扩写` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      const body = JSON.parse(init.body);
      const chapterId = body.chapters[0].chapterId;
      publishedChapterIds.push(chapterId);
      return { result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    throw new Error(`unexpected rewrite resume request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });

  const result = await bridge.invoke("start_rewrite_stage", { projectId: "project-neutral" });

  assert.equal(result.success, true);
  assert.deepEqual(plannedChapterIds, ["chapter-1"], "the configuration marker must not erase the published checkpoint");
  assert.deepEqual(generatedChapterIds, ["chapter-1"]);
  assert.deepEqual(publishedChapterIds, ["chapter-1"]);
});

test("automatic resume keeps published chapters out of the rewrite queue", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const calls = [];
  const events = [];
  const plannedChapterIds = [];
  const publishedChapterIds = [];
  const chapters = [
    {
      ...neutralChapter("chapter-0", "succeeded", "已完成章节"),
      needsRewrite: true,
      rewriteReason: { scenes: [{ id: "scene-0" }] },
      currentRewrite: { status: "current", text: "旧模型已发布正文", qualityStatus: "passed" },
    },
    {
      ...neutralChapter("chapter-1", "succeeded", "待处理章节"),
      needsRewrite: true,
      rewriteReason: { scenes: [{ id: "scene-1" }] },
    },
    // A stale workspace refresh can contain the same chapter row twice while
    // a previous automatic batch is being reconciled. It must still produce
    // one plan and one publication for the chapter.
    {
      ...neutralChapter("chapter-1", "succeeded", "待处理章节（重复行）"),
      needsRewrite: true,
      rewriteReason: { scenes: [{ id: "scene-1" }] },
    },
  ];
  const workspace = {
    project: { id: "project-neutral", name: "中性自动恢复工程", status: "pending", currentStage: 4 },
    snapshot: { id: "snapshot-neutral", mode: "automatic", processingMode: "automatic", templateId: "", targetCharacters: 500, concurrency: 3, configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 1 }) },
    source: { id: "source-neutral", revision: 1, hash: "source-hash" },
    split: { id: "split-neutral", revision: 1 },
    summaryRun: { id: "run-neutral", status: "completed", sourceId: "source-neutral", sourceRevision: 1, splitRevision: 1 },
    chapters,
  };
  const candidate = (chapterId) => ({
    id: `scene-${chapterId}`,
    chapterId,
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文", endQuote: "原文" },
  });
  const approvedSet = { scenes: [candidate("chapter-1")], categoryRules: [{ id: "literary_scene", name: "叙事场景", rule: "按原文证据范围进行安全改写", enabled: true }] };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-neutral/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-neutral/workspace")) return workspace;
    if (url === "/api/projects/project-neutral/summary-runs") return { runs: [workspace.summaryRun] };
    if (url === "/api/summary-runs/run-neutral/process" && method === "POST") return { run: workspace.summaryRun };
    if (url.startsWith("/api/summary-runs/run-neutral/scene-candidates")) {
      return { candidates: [candidate("chapter-1")] };
    }
    if (url === "/api/summary-runs/run-neutral/approved-scenes" && method === "POST") return { set: approvedSet };
    if (url === "/api/summary-runs/run-neutral/approved-scenes" && method === "GET") return { set: approvedSet };
    if (url === "/api/rewrite/plan" && method === "POST") {
      const body = JSON.parse(init.body);
      const chapterId = body.chapters[0].chapterId;
      plannedChapterIds.push(chapterId);
      return {
        plan: {
          planId: `plan-${chapterId}`,
          targetDelta: 500,
          totalTargetDelta: 500,
          skipped: false,
          windows: [{ windowId: `window-${chapterId}`, targetDelta: 500, startByte: 0, endByte: 10, expectedOriginalHash: "original-hash", originalText: `原文 ${chapterId}` }],
        },
      };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body);
      assert.equal(body.chapters[0].chapterId, "chapter-1");
      return { replacements: [{ windowId: "window-chapter-1", replacement: "待处理章节扩写正文" }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      const body = JSON.parse(init.body);
      publishedChapterIds.push(body.chapters[0].chapterId);
      const publishedChapter = workspace.chapters.find((chapter) => chapter.id === "chapter-1");
      publishedChapter.currentRewrite = {
        status: "current",
        text: "待处理章节扩写正文",
        qualityStatus: "passed",
      };
      return { result: { quality: [{ chapterId: "chapter-1", evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    throw new Error(`unexpected automatic resume request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });

  const result = await bridge.invoke("start_pipeline", { request: { projectId: "project-neutral" } });

  assert.equal(result.success, true);
  assert.deepEqual(plannedChapterIds, ["chapter-1"]);
  assert.deepEqual(publishedChapterIds, ["chapter-1"]);
  assert.equal(calls.some((call) => call.url.includes("chapterIds=chapter-0")), false);
  assert.equal(
    events.some((event) => event.event === "pipeline-retry"
      && event.payload.chapterId === "chapter-0"
      && event.payload.retryStage === "rewrite"),
    false,
    "a durable published chapter must not enter the automatic rewrite retry lane",
  );
  const rewriteProgress = events.filter((event) => event.event === "pipeline-progress" && event.payload.stage === 4);
  assert.ok(rewriteProgress.length > 0, "automatic rewrite emits progress");
  for (const event of rewriteProgress) {
    const keys = (event.payload.activeTaskLogs ?? []).map((task) => `${task.operation}:${task.chapterId}:${task.taskId ?? ""}`);
    assert.equal(new Set(keys).size, keys.length, "active rewrite rows are unique per operation, chapter, and subtask");
  }
  assert.equal(
    rewriteProgress.at(-1)?.payload.activeTaskLogs?.some((task) => task.chapterId === "chapter-1" && task.operation === "rewrite"),
    false,
    "a successfully published automatic chapter removes its transient rewrite rows",
  );
  assert.equal(
    rewriteProgress.at(-1)?.payload.activeTaskLogs?.some((task) => task.chapterId === "chapter-0" && task.status === "queued"),
    false,
    "a completed chapter must not leave a stale queued retry row in the final progress frame",
  );
});

test("automatic scheduler fences a published chapter while workspace lags", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const calls = [];
  const events = [];
  const plannedChapterIds = [];
  const chapter = {
    ...neutralChapter("chapter-stale", "succeeded", "发布后延迟章节"),
    needsRewrite: true,
    rewriteReason: { scenes: [{ id: "scene-stale" }] },
  };
  // The server's progress-only snapshot intentionally lags one poll behind
  // publication. The client must use its settled outcome as the write fence.
  const workspace = {
    project: { id: "project-stale", name: "发布延迟验收", status: "pending", currentStage: 4 },
    snapshot: {
      id: "snapshot-stale",
      mode: "automatic",
      processingMode: "automatic",
      templateId: "",
      targetCharacters: 500,
      concurrency: 1,
      configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
    },
    source: { id: "source-stale", revision: 1, hash: "source-hash" },
    split: { id: "split-stale", revision: 1 },
    summaryRun: { id: "run-stale", status: "completed", sourceId: "source-stale", sourceRevision: 1, splitRevision: 1 },
    chapters: [chapter],
  };
  const candidate = {
    id: "scene-stale",
    chapterId: "chapter-stale",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文", endQuote: "原文" },
  };
  const approvedSet = {
    scenes: [candidate],
    categoryRules: [{ id: "literary_scene", name: "叙事场景", rule: "按原文证据范围进行安全改写", enabled: true }],
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-stale/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-stale/workspace")) return workspace;
    if (url === "/api/projects/project-stale/summary-runs") return { runs: [workspace.summaryRun] };
    if (url.startsWith("/api/summary-runs/run-stale/scene-candidates")) return { candidates: [candidate] };
    if (url === "/api/summary-runs/run-stale/approved-scenes" && method === "POST") return { set: approvedSet };
    if (url === "/api/summary-runs/run-stale/approved-scenes" && method === "GET") return { set: approvedSet };
    if (url === "/api/rewrite/plan" && method === "POST") {
      const body = JSON.parse(init.body);
      plannedChapterIds.push(body.chapters[0].chapterId);
      if (plannedChapterIds.length > 1) throw new Error("duplicate rewrite plan submitted");
      return {
        plan: {
          planId: "plan-stale",
          targetDelta: 500,
          totalTargetDelta: 500,
          skipped: false,
          windows: [{ windowId: "window-stale", targetDelta: 500, startByte: 0, endByte: 10, expectedOriginalHash: "source-hash", originalText: "原文" }],
        },
      };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      return { replacements: [{ windowId: "window-stale", replacement: "发布后的扩写正文" }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      // Keep `workspace` stale to model a progress-only read racing the
      // durable publication response.
      return { result: { quality: [{ chapterId: "chapter-stale", evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    throw new Error(`unexpected stale-workspace request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });

  const result = await bridge.invoke("start_pipeline", { request: { projectId: "project-stale" } });

  assert.equal(result.success, true);
  assert.deepEqual(plannedChapterIds, ["chapter-stale"], "a stale progress snapshot must not enqueue a published chapter twice");
  assert.equal(events.some((event) => event.event === "pipeline-error"), false);
  assert.equal(events.some((event) => event.event === "pipeline-retry"
    && event.payload.chapterId === "chapter-stale"), false, "a published chapter must not remain in the retry log");
  assert.equal(events.some((event) => event.event === "pipeline-chapter-status"
    && event.payload.chapterId === "chapter-stale"
    && event.payload.stage === 4
    && event.payload.status === "error"), false, "a published chapter must not emit a terminal rewrite error");
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "pending"
    && event.payload.currentStage === 5));
});

test("automatic Start follows the current project mode when its summary snapshot is semi-automatic", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-current-automatic-mode";
  const runId = "run-current-automatic-mode";
  const events = [];
  const processStages = [];
  let identificationStatus = "queued";
  const run = {
    id: runId,
    status: "completed",
    sourceId: "source-current-mode",
    sourceRevision: 1,
    splitRevision: 1,
  };
  const workspace = () => ({
    project: { id: projectId, name: "模式修改恢复回归", status: "pending", currentStage: 2 },
    // Existing summary runs retain their creation-time mode by design.
    snapshot: {
      id: "snapshot-current-mode",
      mode: "semi_automatic",
      processingMode: "semi_automatic",
      concurrency: 1,
      configJson: JSON.stringify({ mode: "semi_automatic", processingMode: "semi_automatic", autoRetryCount: 0 }),
    },
    source: { id: "source-current-mode", revision: 1 },
    split: { id: "split-current-mode", revision: 1 },
    summaryRun: run,
    chapters: [{
      id: "chapter-current-mode",
      title: "已总结待识别章节",
      order: 0,
      text: "原文",
      summary: {
        summaryStatus: "succeeded",
        identificationStatus,
        summaryJson: JSON.stringify({ plot: "总结已完成" }),
        identificationJson: identificationStatus === "succeeded" ? JSON.stringify({ scenes: [] }) : "",
      },
    }],
  });
  const savedSettings = {
    ...settings(),
    strategyJson: JSON.stringify({ processingMode: "automatic", concurrency: 1, autoRetryCount: 0 }),
    configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
  };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: savedSettings };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [run] };
    if (url === `/api/summary-runs/${runId}/process` && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      processStages.push(body.stage ?? "all");
      assert.equal(body.stage, "identification", "automatic mode resumes at the unfinished post-summary stage");
      identificationStatus = "succeeded";
      return { run };
    }
    if (url === `/api/summary-runs/${runId}/scene-candidates`) return { candidates: [] };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: { scenes: [], categoryRules: [] } };
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected current-mode request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });

  const result = await bridge.invoke("start_pipeline", { request: { projectId } });

  assert.equal(result.success, true);
  assert.deepEqual(processStages, ["identification"]);
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.currentStage === 5), "the automatic run reaches a later stage after identification");
});

test("automatic mode keeps its execution alive across a transient progress disconnect", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const events = [];
  const calls = [];
  let progressReadFailures = 1;
  const workspace = {
    project: { id: "project-auto-disconnect", name: "慢中转站验收", status: "pending", currentStage: 2 },
    snapshot: {
      id: "snapshot-auto-disconnect",
      mode: "automatic",
      processingMode: "automatic",
      templateId: "",
      concurrency: 2,
      configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
    },
    source: { id: "source-auto-disconnect", revision: 1 },
    split: { id: "split-auto-disconnect", revision: 1 },
    summaryRun: {
      id: "run-auto-disconnect",
      status: "completed",
      sourceId: "source-auto-disconnect",
      sourceRevision: 1,
      splitRevision: 1,
    },
    chapters: [{
      id: "chapter-auto-disconnect",
      title: "慢中转站章节",
      order: 0,
      text: "原文",
      summary: {
        summaryStatus: "succeeded",
        identificationStatus: "succeeded",
        summaryJson: JSON.stringify({ plot: "完成" }),
        identificationJson: JSON.stringify({ scenes: [] }),
      },
    }],
  };
  const requestJson = async (url, init = {}) => {
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-auto-disconnect/settings") return { settings: settings() };
    if (url.startsWith("/api/projects/project-auto-disconnect/workspace")) {
      if (url.includes("progressOnly=true") && progressReadFailures > 0) {
        progressReadFailures -= 1;
        throw new Error("Failed to fetch");
      }
      return workspace;
    }
    if (url === "/api/projects/project-auto-disconnect/summary-runs" && method === "GET") return { runs: [workspace.summaryRun] };
    if (url === "/api/projects/project-auto-disconnect/workbench-checkpoint" && method === "PUT") return { checkpoint: { stage: 5 } };
    if (url.startsWith("/api/summary-runs/run-auto-disconnect/scene-candidates")) return { candidates: [] };
    if (url === "/api/summary-runs/run-auto-disconnect/approved-scenes" && (method === "GET" || method === "POST")) {
      return { set: { scenes: [], categoryRules: [] } };
    }
    throw new Error(`unexpected automatic disconnect request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });

  const result = await bridge.invoke("start_pipeline", { request: { projectId: "project-auto-disconnect" } });

  assert.equal(result.success, true);
  assert.equal(progressReadFailures, 0, "the failed progress read must be retried");
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "running"), "the project stays running during reconnect");
  assert.ok(events.some((event) => event.event === "pipeline-stage-complete"
    && event.payload.processingMode === "automatic"), "the automatic worker still reaches terminal stages");
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "pending"
    && event.payload.currentStage === 5), "Start is released only after durable completion");
  assert.equal(events.some((event) => event.event === "pipeline-error"), false);
  assert.ok(calls.some((call) => call.url.includes("progressOnly=true")));
});

test("automatic summary retries requeue the failed chapter after the delay", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const events = [];
  let summaryStatus = "provider_error";
  let processCalls = 0;
  const run = {
    id: "run-auto-retry",
    status: "completed_with_issues",
    sourceId: "source-auto-retry",
    sourceRevision: 1,
    splitRevision: 1,
  };
  const workspace = () => ({
    project: { id: "project-auto-retry", name: "自动重试回归", status: "pending", currentStage: 2 },
    snapshot: {
      id: "snapshot-auto-retry",
      mode: "automatic",
      processingMode: "automatic",
      concurrency: 1,
      configJson: JSON.stringify({
        mode: "automatic",
        processingMode: "automatic",
        autoRetryCount: 1,
        summaryModelConfig: { retryDelaySeconds: 0 },
      }),
    },
    source: { id: "source-auto-retry", revision: 1 },
    split: { id: "split-auto-retry", revision: 1 },
    summaryRun: { ...run, status: summaryStatus === "provider_error" ? "completed_with_issues" : "completed" },
    chapters: [{
      id: "chapter-auto-retry",
      title: "自动重试章节",
      order: 0,
      text: "自动重试原文",
      summary: {
        summaryStatus,
        identificationStatus: summaryStatus === "succeeded" ? "succeeded" : "queued",
        summaryJson: summaryStatus === "succeeded" ? JSON.stringify({ plot: "已重试" }) : "",
        identificationJson: summaryStatus === "succeeded" ? JSON.stringify({ scenes: [] }) : "",
        ...(summaryStatus === "provider_error" ? { errorKind: "provider_error", errorMessage: "服务商暂时不可用" } : {}),
      },
    }],
  });
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-auto-retry/settings") return { settings: settings() };
    if (url === "/api/projects/project-auto-retry/settings/impact" && method === "POST") return { preview: { lock: null } };
    if (url.startsWith("/api/projects/project-auto-retry/workspace")) return workspace();
    if (url === "/api/projects/project-auto-retry/summary-runs" && method === "GET") return { runs: [run] };
    if (url === "/api/summary-runs/run-auto-retry/process" && method === "POST") {
      processCalls += 1;
      assert.equal(JSON.parse(init.body).stage, "summary");
      summaryStatus = "succeeded";
      return { run: { ...run, status: "completed" } };
    }
    if (url.startsWith("/api/summary-runs/run-auto-retry/scene-candidates")) return { candidates: [] };
    if (url === "/api/summary-runs/run-auto-retry/approved-scenes" && (method === "GET" || method === "POST")) {
      return { set: { scenes: [], categoryRules: [] } };
    }
    if (url === "/api/projects/project-auto-retry/workbench-checkpoint" && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected automatic retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });

  const result = await bridge.invoke("start_pipeline", { request: { projectId: "project-auto-retry" } });

  assert.equal(result.success, true);
  assert.equal(processCalls, 1, "the retry window must requeue the failed summary task");
  assert.ok(events.some((event) => event.event === "pipeline-retry" && event.payload.retryStage === "summary"));
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "pending"
    && event.payload.currentStage === 5));
});

test("automatic rewrite failure stays active until the terminal status", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-auto-rewrite-failure";
  const runId = "run-auto-rewrite-failure";
  const events = [];
  const candidate = {
    id: "scene-auto-rewrite-failure",
    chapterId: "chapter-auto-rewrite-failure",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文" },
  };
  const chapter = {
    id: candidate.chapterId,
    title: "失败改写章节",
    order: 0,
    text: "失败改写原文",
    summary: {
      summaryStatus: "succeeded",
      identificationStatus: "succeeded",
      summaryJson: JSON.stringify({ plot: "已总结" }),
      identificationJson: JSON.stringify({ scenes: [{}] }),
    },
    needsRewrite: true,
    rewriteReason: { scenes: [{ id: candidate.id }] },
  };
  const snapshot = {
    id: "snapshot-auto-rewrite-failure",
    mode: "automatic",
    processingMode: "automatic",
    concurrency: 1,
    targetCharacters: 500,
    configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
  };
  const workspace = () => ({
    project: { id: projectId, name: "自动改写失败回归", status: "pending", currentStage: 4 },
    snapshot,
    source: { id: "source-auto-rewrite-failure", revision: 1, hash: "source-hash" },
    split: { id: "split-auto-rewrite-failure", revision: 1 },
    summaryRun: { id: runId, status: "completed", sourceId: "source-auto-rewrite-failure", sourceRevision: 1, splitRevision: 1 },
    chapters: [chapter],
  });
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [workspace().summaryRun] };
    if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) return { candidates: [candidate] };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: { scenes: [candidate], categoryRules: [] } };
    if (url === "/api/rewrite/plan" && method === "POST") return {
      plan: {
        planId: "plan-auto-rewrite-failure",
        targetDelta: 500,
        totalTargetDelta: 500,
        skipped: false,
        windows: [{ windowId: "window-auto-rewrite-failure", targetDelta: 500, startByte: 0, endByte: 10, expectedOriginalHash: "source-hash", originalText: "原文" }],
      },
    };
    if (url === "/api/rewrite/generate" && method === "POST") throw new Error("502 Bad Gateway");
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected automatic rewrite failure request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const result = await bridge.invoke("start_pipeline", { request: { projectId } });
  assert.equal(result.success, true);
  const errorIndex = events.findIndex((event) => event.event === "pipeline-error" && event.payload.stage === 4);
  assert.ok(errorIndex >= 0, "rewrite failure is reported as a stage-4 error");
  assert.equal(events[errorIndex].payload.automaticActive, true, "automatic failure keeps the execution marker");
  const stageCompleteIndex = events.findIndex((event) => event.event === "pipeline-stage-complete" && event.payload.stage === 4);
  assert.ok(stageCompleteIndex > errorIndex, "stage 4 completes only after the failed automatic task settles");
  assert.ok(events.some((event) => event.event === "pipeline-project-status"
    && event.payload.status === "completed_with_issues"
    && event.payload.currentStage === 5), "automatic failure reaches one terminal status instead of exposing Start at summary");
});

test("automatic scheduler shares slots between rewrite, identification and summary", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const events = [];
  const processWaiters = [];
  let resolvePlan;
  let generationStarted = false;
  let providerActive = 0;
  let maxProviderActive = 0;
  const trackProvider = (promise) => {
    providerActive += 1;
    maxProviderActive = Math.max(maxProviderActive, providerActive);
    return Promise.resolve(promise).finally(() => { providerActive -= 1; });
  };
  let rewritePublished = false;
  let durableRunStatus = "completed_with_issues";
  const candidate = {
    id: "scene-auto-pool",
    chapterId: "chapter-rewrite",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文" },
  };
  const chapters = {
    "chapter-rewrite": {
      id: "chapter-rewrite", title: "改写章节", order: 0, text: "改写原文",
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      needsRewrite: true, rewriteReason: { scenes: [{ id: candidate.id }] },
    },
    "chapter-identification": {
      id: "chapter-identification", title: "识别章节", order: 1, text: "识别原文",
      summary: { summaryStatus: "succeeded", identificationStatus: "queued", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: "" },
    },
    "chapter-summary": {
      id: "chapter-summary", title: "总结章节", order: 2, text: "总结原文",
      summary: { summaryStatus: "queued", identificationStatus: "succeeded", summaryJson: "", identificationJson: JSON.stringify({ scenes: [] }) },
    },
  };
  const workspace = () => ({
    project: { id: "project-auto-pool", name: "自动并发池回归", status: "pending", currentStage: 2 },
    snapshot: { id: "snapshot-auto-pool", mode: "automatic", processingMode: "automatic", concurrency: 3, targetCharacters: 500, configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }) },
    source: { id: "source-auto-pool", revision: 1, hash: "source-hash" },
    split: { id: "split-auto-pool", revision: 1 },
    summaryRun: { id: "run-auto-pool", status: durableRunStatus, sourceId: "source-auto-pool", sourceRevision: 1, splitRevision: 1 },
    chapters: Object.values(chapters).map((chapter) => ({
      ...chapter,
      ...(chapter.id === "chapter-rewrite" && rewritePublished ? { currentRewrite: { status: "current", text: "改写后的正文", qualityStatus: "passed" } } : {}),
    })),
  });
  const settingsPayload = () => ({
    ...settings(),
    strategyJson: JSON.stringify({ templateDocument: { name: "自动并发模板", identification: { categories: [] } } }),
  });
  const releaseProcesses = () => {
    durableRunStatus = "completed";
    for (const waiter of processWaiters.splice(0)) {
      const body = waiter.body;
      if (body.stage === "identification") {
        chapters["chapter-identification"].summary.identificationStatus = "succeeded";
        chapters["chapter-identification"].summary.identificationJson = JSON.stringify({ scenes: [] });
      }
      if (body.stage === "summary") {
        chapters["chapter-summary"].summary.summaryStatus = "succeeded";
        chapters["chapter-summary"].summary.summaryJson = JSON.stringify({ plot: "已总结" });
      }
      waiter.resolve({ run: { id: "run-auto-pool", status: durableRunStatus } });
    }
  };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-auto-pool/settings") return { settings: settingsPayload() };
    if (url === "/api/projects/project-auto-pool/settings/impact" && method === "POST") return { preview: { lock: null } };
    if (url.startsWith("/api/projects/project-auto-pool/workspace")) return workspace();
    if (url === "/api/projects/project-auto-pool/summary-runs" && method === "GET") return { runs: [workspace().summaryRun] };
    if (url === "/api/summary-runs/run-auto-pool/process" && method === "POST") {
      durableRunStatus = "running";
      const body = JSON.parse(init.body ?? "{}");
      return trackProvider(new Promise((resolve) => processWaiters.push({ body, resolve })));
    }
    if (url.startsWith("/api/summary-runs/run-auto-pool/scene-candidates")) return url.includes("chapter-rewrite") ? { candidates: [candidate] } : { candidates: [] };
    if (url === "/api/summary-runs/run-auto-pool/approved-scenes" && (method === "GET" || method === "POST")) return { set: { scenes: [candidate], categoryRules: [] } };
    if (url === "/api/rewrite/plan" && method === "POST") {
      return trackProvider(new Promise((resolve) => {
        resolvePlan = () => resolve({ plan: { planId: "plan-auto-pool", targetDelta: 500, totalTargetDelta: 500, skipped: false, windows: [{ windowId: "window-auto-pool", targetDelta: 500, startByte: 0, endByte: 10, expectedOriginalHash: "source-hash", originalText: "原文" }] } });
      }));
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      generationStarted = true;
      return trackProvider(Promise.resolve({ replacements: [{ windowId: "window-auto-pool", replacement: "改写后的正文" }] }));
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      rewritePublished = true;
      return { result: { quality: [{ chapterId: "chapter-rewrite", evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === "/api/projects/project-auto-pool/workbench-checkpoint" && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected automatic pool request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const execution = bridge.invoke("start_pipeline", { request: { projectId: "project-auto-pool" } });
  try {
    for (let attempt = 0; attempt < 100 && (!resolvePlan || processWaiters.length < 2); attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.equal(processWaiters.length, 2, "summary and identification should both occupy pool slots");
    assert.equal(processWaiters.some(({ body }) => (body.chapterIds ?? []).includes("chapter-rewrite")), false, "an approved rewrite chapter must never be resubmitted to identification");
    assert.ok(resolvePlan, "one rewrite chapter should occupy the remaining pool slot");
    const mixedFrame = events.find((event) => event.event === "pipeline-progress"
      && event.payload.status === "running"
      && new Set((event.payload.activeTaskLogs ?? []).map((task) => task.operation)).size === 3);
    assert.ok(mixedFrame, "the active pool must expose all three lanes together");
    const mixedRunningCount = mixedFrame.payload.activeTaskLogs.filter((task) => task.status === "running").length;
    assert.ok(mixedRunningCount <= 3, "the activity frame must never exceed the configured concurrency");
    assert.ok(
      mixedFrame.payload.activeTaskLogs
        .filter((task) => task.status === "queued")
        .every((task) => task.label.includes("（排队中）")),
      "provider waiters must be labeled as queued until a shared slot is admitted",
    );
    assert.ok(
      mixedFrame.payload.activeTaskLogs.filter((task) => task.status === "running")
        .every((task) => task.label.includes("（进行中）")),
      "every running provider slot must include a visible running suffix",
    );
    const planningFrame = events.findLast((event) => event.event === "pipeline-progress"
      && event.payload.stage === 4
      && new Set((event.payload.activeTaskLogs ?? []).map((task) => task.operation)).has("summary"));
    assert.ok(planningFrame, "the rewrite planning frame is emitted");
    assert.equal(
      planningFrame.payload.activeTaskLogs.some((task) => task.taskId === "allocation" && task.status === "running"),
      false,
      "the local rewrite plan must not be reported as a running provider allocation",
    );
    assert.ok(
      new Set((planningFrame.payload.activeTaskLogs ?? []).map((task) => task.operation)).has("summary")
        && new Set((planningFrame.payload.activeTaskLogs ?? []).map((task) => task.operation)).has("identification"),
      "a rewrite planning frame must retain the live summary and identification tasks",
    );
    resolvePlan();
    for (let attempt = 0; attempt < 100 && !generationStarted; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.equal(generationStarted, true, "a rewrite scene consumes the slot released by word allocation");
    for (let attempt = 0; attempt < 100 && !events.some((event) => event.event === "pipeline-chapter-status"
      && event.payload.stage === 4 && event.payload.status === "completed"); attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    const rewriteCompletedIndex = events.findIndex((event) => event.event === "pipeline-chapter-status"
      && event.payload.stage === 4 && event.payload.status === "completed");
    assert.ok(rewriteCompletedIndex >= 0, "the rewrite slice settles before the summary lanes");
    assert.equal(events.slice(0, rewriteCompletedIndex + 1).some((event) => event.event === "pipeline-stage-complete"
      && event.payload.stage === 4), false, "an intermediate automatic rewrite slice must not clear the shared activity log");
    const summaryStillActive = events.slice(rewriteCompletedIndex)
      .find((event) => event.event === "pipeline-progress"
        && event.payload.status === "running"
        && new Set((event.payload.activeTaskLogs ?? []).map((task) => task.operation)).has("summary")
        && new Set((event.payload.activeTaskLogs ?? []).map((task) => task.operation)).has("identification"));
    assert.ok(summaryStillActive, "summary and identification remain visible while their shared slots are active");
    assert.equal(maxProviderActive, 3, "all automatic lanes share the configured provider pool");
    releaseProcesses();
    const result = await execution;
    assert.equal(result.success, true);
  } finally {
    releaseProcesses();
    resolvePlan?.();
    await execution.catch(() => undefined);
  }
});

test("automatic ready chapters fill all three visible rewrite slots after a resume", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-auto-three-ready-rewrites";
  const runId = "run-auto-three-ready-rewrites";
  const chapterIds = ["chapter-ready-1", "chapter-ready-2", "chapter-ready-3"];
  const events = [];
  const generationCalls = [];
  const pendingGenerations = new Set();
  const published = new Set();
  let activeGenerations = 0;
  let maxActiveGenerations = 0;
  const candidates = chapterIds.map((chapterId, index) => ({
    id: `scene-ready-${index + 1}`,
    chapterId,
    reviewRequired: false,
    source: {
      categoryId: "literary_scene",
      startParagraphId: `p${index + 1}`,
      endParagraphId: `p${index + 1}`,
      startQuote: "原文",
    },
  }));
  const chapters = chapterIds.map((chapterId, index) => ({
    id: chapterId,
    title: `就绪章节${index + 1}`,
    order: index,
    text: `原文${index + 1}`,
    needsRewrite: true,
    summary: {
      summaryStatus: "succeeded",
      // The approved scene set survives a pause/restart while this read model
      // intentionally reports a stale identification state.
      identificationStatus: index === 1 ? "succeeded_with_review" : "pending",
      summaryJson: JSON.stringify({ plot: "已总结" }),
      identificationJson: JSON.stringify({ scenes: [{}] }),
    },
    rewriteReason: { scenes: [{ id: candidates[index].id }] },
  }));
  const run = {
    id: runId,
    status: "completed",
    sourceId: "source-auto-three-ready-rewrites",
    sourceRevision: 1,
    splitRevision: 1,
  };
  const snapshot = {
    id: "snapshot-auto-three-ready-rewrites",
    mode: "automatic",
    processingMode: "automatic",
    concurrency: 3,
    targetCharacters: 500,
    configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
  };
  const workspace = () => ({
    project: { id: projectId, name: "自动恢复三槽位回归", status: "pending", currentStage: 4 },
    snapshot,
    source: { id: run.sourceId, revision: 1, hash: "source-hash" },
    split: { id: "split-auto-three-ready-rewrites", revision: 1 },
    summaryRun: run,
    chapters: chapters.map((chapter) => ({
      ...chapter,
      ...(published.has(chapter.id)
        ? { summary: { ...chapter.summary, identificationStatus: "succeeded" } }
        : {}),
      ...(published.has(chapter.id)
        ? { currentRewrite: { status: "current", text: "改写正文", qualityStatus: "passed" } }
        : {}),
    })),
  });
  const approvedSet = { scenes: candidates, categoryRules: [] };
  const releaseAll = () => {
    for (const release of [...pendingGenerations]) release();
  };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) {
      return {
        settings: {
          ...settings(),
          strategyJson: JSON.stringify({ concurrency: 3, autoRetryCount: 0, templateDocument: { name: "自动恢复模板", identification: { categories: [] } } }),
        },
      };
    }
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [run] };
    if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) {
      const chapterId = decodeURIComponent(url.split("chapterIds=")[1] ?? "");
      return { candidates: candidates.filter((candidate) => !chapterId || candidate.chapterId === chapterId) };
    }
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
      return { set: approvedSet };
    }
    if (url === "/api/rewrite/plan" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      return {
        plan: {
          planId: `plan-${chapterId}`,
          targetDelta: 500,
          totalTargetDelta: 500,
          skipped: false,
          windows: [{
            windowId: `window-${chapterId}`,
            targetDelta: 500,
            startByte: 0,
            endByte: 10,
            expectedOriginalHash: "source-hash",
            originalText: "原文",
          }],
        },
      };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const chapterId = body.chapters?.[0]?.chapterId;
      const windowId = body.plan?.windows?.[0]?.windowId;
      generationCalls.push(chapterId);
      activeGenerations += 1;
      maxActiveGenerations = Math.max(maxActiveGenerations, activeGenerations);
      return new Promise((resolve) => {
        const release = () => {
          if (!pendingGenerations.delete(release)) return;
          activeGenerations -= 1;
          resolve({ replacements: [{ windowId, replacement: `改写-${chapterId}` }] });
        };
        pendingGenerations.add(release);
      });
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      published.add(chapterId);
      return { result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected automatic three-slot request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const execution = bridge.invoke("start_pipeline", { request: { projectId } });
  try {
    for (let attempt = 0; attempt < 200 && generationCalls.length < 3; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.equal(generationCalls.length, 3, "three ready rewrite chapters must occupy all three configured slots");
    assert.equal(new Set(generationCalls).size, 3, "each admitted rewrite slot must belong to a distinct ready chapter");
    assert.equal(maxActiveGenerations, 3, "the provider pool must admit three ready rewrite requests");
    assert.ok(events.some((event) => event.event === "pipeline-progress"
      && event.payload.stage === 4
      && (event.payload.activeTaskLogs ?? []).filter((task) => task.status === "running").length === 3
      && (event.payload.activeTaskLogs ?? []).filter((task) => task.operation === "rewrite").length === 3),
    "the live event panel must expose all three admitted rewrite events");
    assert.equal(events.some((event) => event.event === "pipeline-progress"
      && event.payload.stage === 4
      && (event.payload.activeTaskLogs ?? []).some((task) => task.operation === "summary" || task.operation === "identification")), false,
    "ready rewrite work must not be replaced by lower-priority summary or identification rows");
    releaseAll();
    const result = await execution;
    assert.equal(result.success, true);
  } finally {
    releaseAll();
    await execution.catch(() => undefined);
  }
});

test("automatic rewrite refills a released slot from its queued chapters", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-auto-refill";
  const runId = "run-auto-refill";
  const events = [];
  const published = new Set();
  let dynamicChapterVisible = false;
  let dynamicApprovalSaved = false;
  const detailReads = [];
  let releaseSlowGeneration;
  const candidates = [0, 1, 2].map((index) => ({
    id: `scene-auto-refill-${index}`,
    chapterId: `chapter-refill-${index}`,
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文" },
  }));
  const chapters = candidates.map((candidate, index) => ({
    id: candidate.chapterId,
    title: `改写章节${index}`,
    order: index,
    text: `原文${index}`,
    summary: {
      summaryStatus: "succeeded",
      identificationStatus: "succeeded",
      summaryJson: JSON.stringify({ plot: "已总结" }),
      identificationJson: JSON.stringify({ scenes: [{}] }),
    },
    needsRewrite: true,
    rewriteReason: { scenes: [{ id: candidate.id }] },
  }));
  const snapshot = {
    id: "snapshot-auto-refill",
    mode: "automatic",
    processingMode: "automatic",
    concurrency: 2,
    targetCharacters: 500,
    configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
  };
  const workspace = () => ({
    project: { id: projectId, name: "自动补位回归", status: "pending", currentStage: 4 },
    snapshot,
    source: { id: "source-auto-refill", revision: 1, hash: "source-hash" },
    split: { id: "split-auto-refill", revision: 1 },
    summaryRun: { id: runId, status: "completed", sourceId: "source-auto-refill", sourceRevision: 1, splitRevision: 1 },
    chapters: chapters.filter((_, index) => index < 2 || dynamicChapterVisible).map((chapter) => ({
      ...chapter,
      ...(published.has(chapter.id) ? { currentRewrite: { status: "current", text: "改写后的正文", qualityStatus: "passed" } } : {}),
    })),
  });
  const approvedSet = () => ({
    scenes: candidates.filter((_, index) => index < 2 || dynamicApprovalSaved)
      .map((candidate) => ({ ...candidate, candidateId: candidate.id })),
    categoryRules: [],
  });
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) {
      const current = workspace();
      if (url.includes("chapterId=")) detailReads.push(decodeURIComponent(url.split("chapterId=")[1]));
      if (url.includes("progressOnly=true")) {
        current.chapters = current.chapters.map(({ text, ...chapter }) => chapter);
      }
      return current;
    }
    if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [workspace().summaryRun] };
    if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) {
      const chapterId = decodeURIComponent(url.split("chapterIds=")[1] ?? "");
      return { candidates: candidates.filter((candidate) => !chapterId || candidate.chapterId === chapterId) };
    }
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
      if (method === "POST" && JSON.parse(init.body ?? "{}").chapterIds?.includes("chapter-refill-2")) dynamicApprovalSaved = true;
      return { set: approvedSet() };
    }
    if (url === "/api/rewrite/plan" && method === "POST") {
      const plannedChapter = JSON.parse(init.body ?? "{}").chapters?.[0];
      const chapterId = plannedChapter?.chapterId;
      assert.ok(plannedChapter?.text, "dynamically discovered chapters must hydrate their source before planning");
      assert.ok(JSON.parse(init.body).approvedSceneSet.scenes.every((scene) => scene.candidateId), "planning must use canonical approved scenes, not raw candidates");
      return {
        plan: {
          planId: `plan-${chapterId}`,
          targetDelta: 500,
          totalTargetDelta: 500,
          skipped: false,
          windows: [{ windowId: `window-${chapterId}`, targetDelta: 500, startByte: 0, endByte: 10, expectedOriginalHash: "source-hash", originalText: "原文" }],
        },
      };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const chapterId = body.chapters?.[0]?.chapterId;
      const response = { replacements: [{ windowId: body.plan?.windows?.[0]?.windowId, replacement: "改写后的正文" }] };
      if (chapterId === "chapter-refill-1") {
        return new Promise((resolve) => {
          releaseSlowGeneration = () => resolve(response);
        });
      }
      return response;
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      published.add(chapterId);
      if (chapterId === "chapter-refill-0") dynamicChapterVisible = true;
      return { result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected automatic refill request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const execution = bridge.invoke("start_pipeline", { request: { projectId } });
  try {
    for (let attempt = 0; attempt < 500 && !events.some((event) => event.event === "pipeline-chapter-status"
      && event.payload.chapterId === "chapter-refill-2" && event.payload.status === "running"); attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    const firstCompleted = events.findIndex((event) => event.event === "pipeline-chapter-status"
      && event.payload.chapterId === "chapter-refill-0" && event.payload.status === "completed");
    const thirdStarted = events.findIndex((event) => event.event === "pipeline-chapter-status"
      && event.payload.chapterId === "chapter-refill-2" && event.payload.status === "running");
    assert.ok(firstCompleted >= 0, "the first rewrite should settle while the second remains slow");
    assert.ok(thirdStarted > firstCompleted, "the queued rewrite must start after the first slot settles");
    assert.ok(events.some((event) => event.event === "pipeline-progress"
      && event.payload.status === "running"
      && (event.payload.activeTaskLogs ?? []).some((task) => task.chapterId === "chapter-refill-2")),
    "the replacement rewrite remains visible in active task logs");
    assert.ok(events.some((event) => event.event === "pipeline-progress"
      && (event.payload.activeTaskLogs ?? []).filter((task) => task.status === "running").length <= 2),
    "the replacement rewrite stays within the configured concurrency");
    releaseSlowGeneration?.();
    const result = await execution;
    assert.equal(result.success, true);
    assert.ok(detailReads.includes("chapter-refill-2"));
  } finally {
    releaseSlowGeneration?.();
    await execution.catch(() => undefined);
  }
});

test("automatic provider lease releases after generation while publication is still pending", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-auto-provider-lease";
  const runId = "run-auto-provider-lease";
  const chapterIds = Array.from({ length: 7 }, (_, index) => `chapter-lease-${index + 1}`);
  const events = [];
  const generationCalls = [];
  const published = new Set();
  let activeGenerations = 0;
  let maxActiveGenerations = 0;
  let firstPublishStarted = false;
  let firstPublishResolved = false;
  let releaseFirstPublish;
  const candidates = chapterIds.map((chapterId, index) => ({
    id: `scene-lease-${index + 1}`,
    chapterId,
    reviewRequired: false,
    source: {
      categoryId: "literary_scene",
      startParagraphId: `p${index + 1}`,
      endParagraphId: `p${index + 1}`,
      startQuote: "原文",
    },
  }));
  const chapters = chapterIds.map((chapterId, index) => ({
    id: chapterId,
    title: `租约章节${index + 1}`,
    order: index,
    text: `原文${index + 1}`,
    needsRewrite: true,
    summary: {
      summaryStatus: "succeeded",
      identificationStatus: "succeeded",
      summaryJson: JSON.stringify({ plot: "已总结" }),
      identificationJson: JSON.stringify({ scenes: [{}] }),
    },
    rewriteReason: { scenes: [{ id: candidates[index].id }] },
  }));
  const run = {
    id: runId,
    status: "completed",
    sourceId: "source-auto-provider-lease",
    sourceRevision: 1,
    splitRevision: 1,
  };
  const snapshot = {
    id: "snapshot-auto-provider-lease",
    mode: "automatic",
    processingMode: "automatic",
    concurrency: 3,
    targetCharacters: 500,
    configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
  };
  const workspace = () => ({
    project: { id: projectId, name: "改写租约回归", status: "pending", currentStage: 4 },
    snapshot,
    source: { id: run.sourceId, revision: 1, hash: "source-hash" },
    split: { id: "split-auto-provider-lease", revision: 1 },
    summaryRun: run,
    chapters: chapters.map((chapter) => ({
      ...chapter,
      ...(published.has(chapter.id)
        ? { currentRewrite: { status: "current", text: "改写正文", qualityStatus: "passed" } }
        : {}),
    })),
  });
  const settingsPayload = {
    ...settings(),
    strategyJson: JSON.stringify({ concurrency: 3, autoRetryCount: 0 }),
  };
  const publicationResult = (chapterId) => ({
    result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] },
  });
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settingsPayload };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [run] };
    if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) {
      const chapterId = decodeURIComponent(url.split("chapterIds=")[1] ?? "");
      return { candidates: candidates.filter((candidate) => !chapterId || candidate.chapterId === chapterId) };
    }
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
      return { set: { scenes: candidates, categoryRules: [] } };
    }
    if (url === "/api/rewrite/plan" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      return {
        plan: {
          planId: `plan-${chapterId}`,
          targetDelta: 500,
          totalTargetDelta: 500,
          skipped: false,
          windows: [{
            windowId: `window-${chapterId}`,
            targetDelta: 500,
            startByte: 0,
            endByte: 10,
            expectedOriginalHash: "source-hash",
            originalText: "原文",
          }],
        },
      };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const chapterId = body.chapters?.[0]?.chapterId;
      const windowId = body.plan?.windows?.[0]?.windowId;
      generationCalls.push(chapterId);
      activeGenerations += 1;
      maxActiveGenerations = Math.max(maxActiveGenerations, activeGenerations);
      // Leave enough time for the bridge to publish an admitted running frame;
      // the provider lease should end when this request settles, even though
      // the chapter's serialized publication is intentionally still blocked.
      await new Promise((resolve) => setTimeout(resolve, 20));
      activeGenerations -= 1;
      return { replacements: [{ windowId, replacement: `改写-${chapterId}` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const chapterId = body.chapters?.[0]?.chapterId;
      if (!firstPublishStarted) {
        firstPublishStarted = true;
        return new Promise((resolve) => {
          releaseFirstPublish = () => {
            if (firstPublishResolved) return;
            firstPublishResolved = true;
            published.add(chapterId);
            resolve(publicationResult(chapterId));
          };
        });
      }
      published.add(chapterId);
      return publicationResult(chapterId);
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected provider lease request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const execution = bridge.invoke("start_pipeline", { request: { projectId } });
  try {
    for (let attempt = 0; attempt < 500 && (!firstPublishStarted || generationCalls.length < 6); attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.equal(firstPublishStarted, true, "the first chapter must reach serialized publication");
    assert.equal(firstPublishResolved, false, "publication remains pending while later provider work is admitted");
    assert.ok(generationCalls.length >= 6, "released generation leases must admit the next ready chapters before publication settles");
    assert.equal(maxActiveGenerations, 3, "provider generation requests must still respect concurrency three");

    const liveFrames = events
      .filter((event) => event.event === "pipeline-progress" && event.payload.status === "running")
      .filter((event) => event.payload.stage === 4);
    assert.ok(liveFrames.some((event) => {
      const logs = event.payload.activeTaskLogs ?? [];
      return logs.filter((task) => task.status === "running").length === 3
        && logs.filter((task) => task.status === "queued").length <= 3;
    }), "a ready backlog must expose three running provider events while later rows remain capped at three queued");
    assert.ok(liveFrames.every((event) => {
      const logs = event.payload.activeTaskLogs ?? [];
      return logs.filter((task) => task.status === "running").length <= 3
        && logs.filter((task) => task.status === "queued").length <= 3;
    }), "lease transitions must never over-count running or queued rows");
    releaseFirstPublish?.();
    const result = await execution;
    assert.equal(result.success, true);
  } finally {
    releaseFirstPublish?.();
    await execution.catch(() => undefined);
  }
});

test("automatic rewrite failure backoff never renders the failed scene as running", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-auto-rewrite-backoff";
  const runId = "run-auto-rewrite-backoff";
  const chapterId = "chapter-rewrite-backoff";
  const scene = {
    id: "scene-rewrite-backoff",
    chapterId,
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文" },
  };
  const events = [];
  let published = false;
  let generationCalls = 0;
  const run = { id: runId, status: "completed", sourceId: "source-rewrite-backoff", sourceRevision: 1, splitRevision: 1 };
  const snapshot = {
    id: "snapshot-rewrite-backoff",
    mode: "automatic",
    processingMode: "automatic",
    concurrency: 1,
    targetCharacters: 500,
    configJson: JSON.stringify({
      mode: "automatic",
      processingMode: "automatic",
      autoRetryCount: 1,
      rewriteModelConfig: { retryDelaySeconds: 0.05 },
    }),
  };
  const workspace = () => ({
    project: { id: projectId, name: "改写失败退避回归", status: "pending", currentStage: 4 },
    snapshot,
    source: { id: run.sourceId, revision: 1, hash: "source-hash" },
    split: { id: "split-rewrite-backoff", revision: 1 },
    summaryRun: run,
    chapters: [{
      id: chapterId,
      title: "失败退避章节",
      order: 0,
      text: "原文",
      needsRewrite: true,
      summary: {
        summaryStatus: "succeeded",
        identificationStatus: "succeeded",
        summaryJson: JSON.stringify({ plot: "已总结" }),
        identificationJson: JSON.stringify({ scenes: [{}] }),
      },
      rewriteReason: { scenes: [{ id: scene.id }] },
      ...(published ? { currentRewrite: { status: "current", text: "改写正文", qualityStatus: "passed" } } : {}),
    }],
  });
  const settingsPayload = {
    ...settings(),
    strategyJson: JSON.stringify({ concurrency: 1, autoRetryCount: 1 }),
  };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settingsPayload };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [run] };
    if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) return { candidates: [scene] };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
      return { set: { scenes: [scene], categoryRules: [] } };
    }
    if (url === "/api/rewrite/plan" && method === "POST") return {
      plan: {
        planId: "plan-rewrite-backoff",
        targetDelta: 500,
        totalTargetDelta: 500,
        skipped: false,
        windows: [{ windowId: "window-rewrite-backoff", targetDelta: 500, startByte: 0, endByte: 10, expectedOriginalHash: "source-hash", originalText: "原文" }],
      },
    };
    if (url === "/api/rewrite/generate" && method === "POST") {
      generationCalls += 1;
      if (generationCalls === 1) throw new Error("simulated provider failure");
      const body = JSON.parse(init.body ?? "{}");
      return { replacements: [{ windowId: body.plan?.windows?.[0]?.windowId, replacement: "改写成功" }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      published = true;
      return { result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected rewrite backoff request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const result = await bridge.invoke("start_pipeline", { request: { projectId } });
  assert.equal(result.success, true);
  assert.equal(generationCalls, 2, "one configured scene retry should follow the initial provider failure");
  const retryIndex = events.findIndex((event) => event.event === "pipeline-retry" && event.payload.retryStage === "rewrite");
  assert.ok(retryIndex >= 0, "the provider failure must enter the retry backoff lane");
  const nextRunningIndex = events.findIndex((event, index) => index > retryIndex
    && event.event === "pipeline-scene-status"
    && event.payload.chapterId === chapterId
    && event.payload.status === "running");
  assert.ok(nextRunningIndex > retryIndex, "the retry provider request should be admitted after the backoff");
  const backoffFrames = events.slice(retryIndex + 1, nextRunningIndex)
    .filter((event) => event.event === "pipeline-progress");
  assert.ok(backoffFrames.every((event) => {
    const logs = event.payload.activeTaskLogs ?? [];
    return logs.every((task) => !(task.chapterId === chapterId && task.status === "running"));
  }), "a failed scene waiting for retry must not remain visible as a running event");
});

test("automatic mode waits for summary lanes before accepting a published rewrite checkpoint", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const events = [];
  const processWaiters = [];
  const processBodies = [];
  let summaryStatus = "queued";
  let identificationStatus = "queued";
  let durableRunStatus = "completed_with_issues";
  const run = {
    id: "run-auto-checkpoint",
    status: durableRunStatus,
    sourceId: "source-auto-checkpoint",
    sourceRevision: 1,
    splitRevision: 1,
  };
  const workspace = () => ({
    project: { id: "project-auto-checkpoint", name: "已发布检查点回归", status: "pending", currentStage: 2 },
    snapshot: {
      id: "snapshot-auto-checkpoint",
      mode: "automatic",
      processingMode: "automatic",
      concurrency: 1,
      configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
    },
    source: { id: "source-auto-checkpoint", revision: 1 },
    split: { id: "split-auto-checkpoint", revision: 1 },
    summaryRun: { ...run, status: durableRunStatus },
    chapters: [{
      id: "chapter-auto-checkpoint",
      title: "已发布章节",
      order: 0,
      text: "原文",
      currentRewrite: { status: "current", text: "已发布正文", qualityStatus: "passed" },
      summary: {
        summaryStatus,
        identificationStatus,
        summaryJson: summaryStatus === "succeeded" ? JSON.stringify({ plot: "已总结" }) : "",
        identificationJson: identificationStatus === "succeeded" ? JSON.stringify({ scenes: [] }) : "",
      },
    }],
  });
  const settingsPayload = () => ({
    ...settings(),
    strategyJson: JSON.stringify({ templateDocument: { name: "检查点模板", identification: { categories: [] } } }),
  });
  const finishNext = () => {
    const waiter = processWaiters.shift();
    assert.ok(waiter, "a summary lane must be waiting before it is released");
    if (waiter.body.stage === "summary") {
      summaryStatus = "succeeded";
    } else {
      identificationStatus = "succeeded";
      durableRunStatus = "completed";
    }
    waiter.resolve({ run: { ...run, status: durableRunStatus } });
  };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === "/api/projects/project-auto-checkpoint/settings") return { settings: settingsPayload() };
    if (url === "/api/projects/project-auto-checkpoint/settings/impact" && method === "POST") return { preview: { lock: null } };
    if (url.startsWith("/api/projects/project-auto-checkpoint/workspace")) return workspace();
    if (url === "/api/projects/project-auto-checkpoint/summary-runs" && method === "GET") return { runs: [workspace().summaryRun] };
    if (url === "/api/summary-runs/run-auto-checkpoint/process" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      processBodies.push(body);
      return new Promise((resolve) => processWaiters.push({ body, resolve }));
    }
    if (url.startsWith("/api/summary-runs/run-auto-checkpoint/scene-candidates")) return { candidates: [] };
    if (url === "/api/summary-runs/run-auto-checkpoint/approved-scenes" && (method === "GET" || method === "POST")) {
      return { set: { scenes: [], categoryRules: [] } };
    }
    if (url === "/api/projects/project-auto-checkpoint/workbench-checkpoint" && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected checkpoint request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const execution = bridge.invoke("start_pipeline", { request: { projectId: "project-auto-checkpoint" } });
  try {
    for (let attempt = 0; attempt < 100 && processWaiters.length < 1; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.equal(processBodies[0]?.stage, "summary");
    assert.equal(events.some((event) => event.event === "pipeline-project-status" && event.payload.currentStage === 5), false);
    finishNext();
    for (let attempt = 0; attempt < 100 && processWaiters.length < 1; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.equal(processBodies[1]?.stage, "identification");
    assert.equal(events.some((event) => event.event === "pipeline-project-status" && event.payload.currentStage === 5), false);
    finishNext();
    const result = await execution;
    assert.equal(result.success, true);
    assert.ok(events.some((event) => event.event === "pipeline-project-status"
      && event.payload.status === "pending"
      && event.payload.currentStage === 5));
  } finally {
    while (processWaiters.length) processWaiters.shift().resolve({ run: { ...run, status: "completed" } });
    await execution.catch(() => undefined);
  }
});

test("project settings save waits for a stopped summary worker before retrying", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const calls = [];
  let runStatus = "running";
  let lock = true;
  let putAttempts = 0;
  const run = () => ({
    id: "run-neutral",
    status: runStatus,
    sourceId: "source-neutral",
    sourceRevision: 1,
    splitRevision: 1,
  });
  const workspace = () => ({
    project: { id: "project-neutral", name: "中性验收工程" },
    snapshot: { id: "snapshot-neutral", templateId: "" },
    source: { id: "source-neutral", revision: 1 },
    split: { id: "split-neutral", revision: 1 },
    summaryRun: run(),
    chapters: [neutralChapter("chapter-0", "running", "第一章")],
  });
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url.startsWith("/api/projects/project-neutral/workspace")) return workspace();
    if (url === "/api/projects/project-neutral/settings" && method === "GET") return { settings: settings() };
    if (url === "/api/projects/project-neutral/settings" && method === "PUT") {
      putAttempts += 1;
      if (lock) throw new Error("project project-neutral is locked for summary: summary and scene identification are running");
      return { settings: settings() };
    }
    if (url === "/api/projects/project-neutral/summary-runs" && method === "GET") return { runs: [run()] };
    if (url === "/api/summary-runs/run-neutral/stop" && method === "POST") {
      runStatus = "paused";
      lock = false;
      return { run: run() };
    }
    if (url === "/api/summary-runs/run-neutral" && method === "GET") return { run: run() };
    if (url === "/api/projects/project-neutral/settings/impact" && method === "POST") {
      return { preview: { lock: lock ? { kind: "summary", reason: "summary and scene identification are running", affectedChapters: 1 } : null } };
    }
    throw new Error(`unexpected fake settings request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });

  const result = await bridge.invoke("update_project", {
    id: "project-neutral",
    data: { summaryModelId: "new-summary-model" },
  });

  assert.equal(result.success, true);
  assert.equal(putAttempts, 2, "the write retries after the stop releases the lock");
  assert.ok(calls.some((call) => call.url.endsWith("/summary-runs/run-neutral/stop")), "the stale summary run is stopped before retrying");
  assert.equal(lock, false);
});

test("project settings save waits for a terminal summary worker lock to drain", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  let lock = true;
  let impactChecks = 0;
  let putAttempts = 0;
  const run = {
    id: "run-neutral",
    status: "completed_with_issues",
    sourceId: "source-neutral",
    sourceRevision: 1,
    splitRevision: 1,
  };
  const workspace = {
    project: { id: "project-neutral", name: "中性验收工程" },
    snapshot: { id: "snapshot-neutral", templateId: "" },
    source: { id: "source-neutral", revision: 1 },
    split: { id: "split-neutral", revision: 1 },
    summaryRun: run,
    chapters: [neutralChapter("chapter-0", "succeeded", "第一章")],
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url.startsWith("/api/projects/project-neutral/workspace")) return workspace;
    if (url === "/api/projects/project-neutral/settings" && method === "GET") return { settings: settings() };
    if (url === "/api/projects/project-neutral/settings" && method === "PUT") {
      putAttempts += 1;
      if (lock) throw new Error("project project-neutral is locked for summary: summary and scene identification are running");
      return { settings: settings() };
    }
    if (url === "/api/projects/project-neutral/summary-runs" && method === "GET") return { runs: [run] };
    if (url === "/api/projects/project-neutral/settings/impact" && method === "POST") {
      impactChecks += 1;
      if (impactChecks > 1) lock = false;
      return { preview: { lock: lock ? { kind: "summary" } : null } };
    }
    throw new Error(`unexpected terminal-lock request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });

  const result = await bridge.invoke("update_project", {
    id: "project-neutral",
    data: { summaryModelId: "new-summary-model" },
  });

  assert.equal(result.success, true);
  assert.equal(putAttempts, 2);
  assert.ok(impactChecks >= 2, "a terminal run still needs to wait for its operation guard");
  assert.equal(lock, false);
});

test("project rename is persisted before the refreshed project is returned", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const calls = [];
  let project = { id: "project-neutral", name: "旧项目名称", revision: 1 };
  const workspace = () => ({
    project,
    snapshot: { id: "snapshot-neutral", templateId: "" },
    source: { id: "source-neutral", revision: 1 },
    split: { id: "split-neutral", revision: 1 },
    chapters: [],
  });
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url.startsWith("/api/projects/project-neutral/workspace") && method === "GET") return workspace();
    if (url === "/api/projects/project-neutral/settings" && method === "GET") return { settings: settings() };
    if (url === "/api/projects/project-neutral/settings" && method === "PUT") return { settings: settings() };
    if (url === "/api/projects/project-neutral" && method === "PUT") {
      const body = JSON.parse(init.body);
      assert.equal(body.name, "新项目名称");
      assert.equal(body.expectedRevision, 1);
      project = { ...project, name: body.name, revision: 2 };
      return { project };
    }
    throw new Error(`unexpected rename request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });

  const result = await bridge.invoke("update_project", {
    id: "project-neutral",
    data: { name: "新项目名称" },
  });

  assert.equal(result.success, true);
  assert.equal(result.data.name, "新项目名称");
  assert.equal(calls.filter((call) => call.url === "/api/projects/project-neutral" && call.init.method === "PUT").length, 1);
});

test("project target character settings persist below the immutable creation snapshot", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  let targetCharacters = 1000;
  let revision = 1;
  const project = { id: "project-target", name: "目标字数验收工程", revision: 1 };
  const workspace = () => ({
    project,
    snapshot: { id: "snapshot-target", templateId: "", targetCharacters: 1000 },
    source: { id: "source-target", revision: 1 },
    split: { id: "split-target", revision: 1 },
    chapters: [],
  });
  const settingsPayload = () => ({
    settings: {
      revision,
      baseJson: "{}",
      aiJson: "{}",
      strategyJson: JSON.stringify({ targetCharacters }),
      configJson: "{}",
    },
  });
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    const method = init.method ?? "GET";
    if (url.startsWith("/api/projects/project-target/workspace")) return workspace();
    if (url === "/api/projects/project-target/settings" && method === "GET") return settingsPayload();
    if (url === "/api/projects/project-target/settings" && method === "PUT") {
      const body = JSON.parse(init.body);
      assert.equal(body.expectedRevision, revision);
      targetCharacters = JSON.parse(body.strategyJson).targetCharacters;
      revision += 1;
      return settingsPayload();
    }
    throw new Error(`unexpected target settings request: ${method} ${url}`);
  };
  const options = {
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  };
  const bridge = createWorkbenchBridge(options);

  const saved = await bridge.invoke("update_project", {
    id: "project-target",
    data: { expandWordCount: 300 },
  });
  assert.equal(saved.success, true, saved.error?.message);
  assert.equal(saved.data.expandWordCount, 300);
  assert.equal(targetCharacters, 300);

  const reopened = await createWorkbenchBridge(options).invoke("get_project", { id: "project-target" });
  assert.equal(reopened.success, true, reopened.error?.message);
  assert.equal(reopened.data.project.expandWordCount, 300);
});

test("legacy Android model discovery normalizes a LAN AI2API endpoint and opts into local HTTP", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const calls = [];
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    if (url === "/api/models") return { models: [] };
    if (url === "/api/models/preview/info") {
      const body = JSON.parse(init.body);
      assert.equal(body.baseUrl, "http://192.168.1.6:8787/v1");
      assert.equal(body.allowInsecureHttp, true);
      return { models: [{ id: "gpt-4o", owned_by: "ai2api" }] };
    }
    throw new Error(`unexpected provider request: ${init.method ?? "GET"} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });

  const result = await bridge.invoke("get_ai_models", {
    config: {
      provider: "custom",
      baseUrl: "192.168.1.6:8787/v1",
      apiKey: "gateway-key",
      model: "gpt-4o",
    },
  });

  assert.equal(result.success, true);
  assert.deepEqual(result.data, [{ id: "gpt-4o", group: "ai2api" }]);
  assert.equal(calls.filter((call) => call.url === "/api/models/preview/info").length, 1);
});

test("legacy Android wizard mode values map to the persisted two-mode contract", async () => {
  const { normalizeProcessingMode } = await loadBridgeModule();
  assert.equal(normalizeProcessingMode("auto"), "automatic");
  assert.equal(normalizeProcessingMode("automatic"), "automatic");
  assert.equal(normalizeProcessingMode("semi-auto"), "semi_automatic");
  assert.equal(normalizeProcessingMode("semi_automatic"), "semi_automatic");
  assert.equal(normalizeProcessingMode("manual"), "semi_automatic");
});

test("global defaults persist independent summary and rewrite bindings", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const calls = [];
  let config = {
    revision: 7,
    providerJson: JSON.stringify({ provider: "local", defaults: { rewriteModelId: "model-old" }, keep: true }),
    credentialRefsJson: "[]",
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    calls.push({ url, init });
    const method = init.method ?? "GET";
    if (url === "/api/global-config" && method === "GET") return { config };
    if (url === "/api/global-config" && method === "PUT") {
      const body = JSON.parse(init.body);
      assert.equal(body.expectedRevision, 7);
      assert.equal(body.credentialRefsJson, "[]");
      const provider = JSON.parse(body.providerJson);
      assert.equal(provider.keep, true);
      assert.deepEqual(provider.defaults, {
        summaryModelId: "model-summary",
        rewriteModelId: "model-rewrite",
        summaryTemplateId: "template-summary",
        rewriteTemplateId: "template-rewrite",
      });
      config = { revision: 8, ...body };
      return { config };
    }
    throw new Error(`unexpected global defaults request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });

  const before = await bridge.invoke("get_global_defaults", {});
  assert.equal(before.success, true);
  assert.equal(before.data.defaults.rewriteModelId, "model-old");
  assert.equal(before.data.defaults.summaryModelId, undefined);

  const saved = await bridge.invoke("save_global_defaults", {
    defaults: {
      summaryModelId: "model-summary",
      rewriteModelId: "model-rewrite",
      summaryTemplateId: "template-summary",
      rewriteTemplateId: "template-rewrite",
    },
  });
  assert.equal(saved.success, true);
  assert.deepEqual(saved.data.defaults, {
    summaryModelId: "model-summary",
    rewriteModelId: "model-rewrite",
    summaryTemplateId: "template-summary",
    rewriteTemplateId: "template-rewrite",
  });
  assert.equal(calls.filter((call) => call.url === "/api/global-config" && call.init.method === "PUT").length, 1);
});

test("choosing a default image model preserves both text bindings and text default badges", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const textModel = { id: "text-model", provider: "custom_openai", protocol: "openai_chat_completions", modelId: "text-remote", isDefault: true };
  const imageModel = { id: "image-model", provider: "custom_image", protocol: "openai_images", modelId: "gpt-image-2" };
  let config = { revision: 1, providerJson: JSON.stringify({ defaults: { summaryModelId: "summary", rewriteModelId: "rewrite" } }), credentialRefsJson: "[]" };
  const calls = [];
  const bridge = createWorkbenchBridge({
    requestJson: async (url, init = {}) => {
      calls.push([url, init.method ?? "GET"]);
      if (url.includes("/execution/recover")) return { recovered: 0 };
      if (url === "/api/models") return { models: [imageModel, textModel] };
      if (url === "/api/models/image-model") return { model: imageModel };
      if (url === "/api/global-config") {
        if (init.method === "PUT") config = { ...JSON.parse(init.body), revision: config.revision + 1 };
        return { config };
      }
      throw new Error(`Unexpected request ${url}`);
    },
    authFetch: async () => { throw new Error("No provider calls expected"); },
    iframe: () => ({ contentWindow: { postMessage: () => undefined } }),
  });
  assert.equal((await bridge.invoke("set_default_ai_model", { id: "image-model" })).success, true);
  const defaults = JSON.parse(config.providerJson).defaults;
  assert.equal(defaults.summaryModelId, "summary");
  assert.equal(defaults.rewriteModelId, "rewrite");
  assert.equal(defaults.imageModelId, "image-model");
  const catalog = await bridge.invoke("list_ai_models", {});
  assert.equal(catalog.success, true);
  assert.equal(catalog.data.models.find(model => model.id === "image-model").isDefaultImage, true);
  assert.equal(catalog.data.models.find(model => model.id === "image-model").isDefault, false);
  assert.equal(catalog.data.models.find(model => model.id === "text-model").isDefault, true);
  assert.equal(calls.some(([url]) => url.endsWith("/default")), false);
});

test("illustration prompt default persists independently and can be explicitly cleared", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  let config={revision:1,providerJson:JSON.stringify({defaults:{summaryModelId:"summary",rewriteModelId:"rewrite",imageModelId:"image"}}),credentialRefsJson:"[]"};
  const bridge=createWorkbenchBridge({requestJson:async(url,init={})=>{
    assert.equal(url,"/api/global-config");
    if(init.method==='PUT')config={...JSON.parse(init.body),revision:config.revision+1};
    return {config};
  },authFetch:async()=>{throw Error('No provider call expected')},iframe:()=>({contentWindow:{postMessage(){}}})});
  const first=await bridge.invoke('save_global_defaults',{defaults:{illustrationPromptModelId:'drawing-text',illustrationPromptTemplateId:'drawing-system'}});
  assert.equal(first.success,true);
  assert.equal(first.data.defaults.illustrationPromptModelId,'drawing-text');
  assert.equal(first.data.defaults.illustrationPromptTemplateId,'drawing-system');
  await bridge.invoke('save_global_defaults',{defaults:{imageModelId:'other-image'}});
  const defaults=(await bridge.invoke('get_global_defaults',{})).data.defaults;
  assert.deepEqual([defaults.illustrationPromptModelId,defaults.summaryModelId,defaults.rewriteModelId,defaults.imageModelId],['drawing-text','summary','rewrite','other-image']);
  assert.equal(defaults.illustrationPromptTemplateId,'drawing-system');
  const templateCleared=await bridge.invoke('save_global_defaults',{defaults:{illustrationPromptTemplateId:''}});
  assert.equal(templateCleared.data.defaults.illustrationPromptTemplateId,undefined);
  assert.equal(templateCleared.data.defaults.illustrationPromptModelId,'drawing-text');
  assert.equal(JSON.parse(config.providerJson).defaults.illustrationPromptTemplateId,null);
  const cleared=await bridge.invoke('save_global_defaults',{defaults:{illustrationPromptModelId:''}});
  assert.equal(cleared.data.defaults.illustrationPromptModelId,undefined);
  assert.equal(JSON.parse(config.providerJson).defaults.illustrationPromptModelId,null);
  assert.equal(cleared.data.defaults.summaryModelId,'summary');
});

test("project role changes persist independently and preserve project prompt copies", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  let saved = {
    ...settings(),
    baseJson: JSON.stringify({ templateId: "old-template", templateRevision: 1, summaryTemplateId: "old-template", summaryTemplateRevision: 1 }),
    aiJson: JSON.stringify({ modelId: "old-model", summaryModelId: "old-model" }),
    strategyJson: JSON.stringify({ templateDocument: { name: "Project copy", systemPrompt: "Project edit", revision: 1 } }),
  };
  const documents = {
    "summary-template": { name: "Summary template", systemPrompt: "Summary rule", revision: 2 },
    "rewrite-template": { name: "Rewrite template", systemPrompt: "Rewrite rule", revision: 7 },
    "next-rewrite-template": { name: "Next rewrite template", systemPrompt: "Next rewrite rule", revision: 3 },
  };
  const requestJson = async (url, init = {}) => {
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/projects/project-neutral/settings") {
      if (init.method === "PUT") {
        const body = JSON.parse(init.body);
        assert.equal(body.expectedRevision, saved.revision);
        saved = { ...saved, ...body, revision: saved.revision + 1 };
      }
      return { settings: saved };
    }
    if (url.startsWith("/api/projects/project-neutral/workspace")) {
      return { project: { id: "project-neutral", name: "Project" }, snapshot: { mode: "semi_automatic", configJson: saved.baseJson }, chapters: [] };
    }
    const templateId = url.match(/^\/api\/templates\/(.+)\/document$/)?.[1];
    if (templateId && documents[templateId]) return { document: documents[templateId] };
    throw new Error(`unexpected project role request: ${init.method ?? "GET"} ${url}`);
  };
  const options = { requestJson, authFetch: async () => { throw new Error("unused"); }, iframe: () => null };
  const bridge = createWorkbenchBridge(options);
  const changed = await bridge.invoke("update_project", {
    id: "project-neutral",
    data: {
      summaryModelId: "summary-model",
      rewriteModelId: "rewrite-model",
      summaryTemplateId: "summary-template",
      rewriteTemplateId: "rewrite-template",
      templateRevision: 109,
      rewriteAllocationMode: "model",
      defaultMode: "auto",
      customPrompts: { breakthroughPrompt: "Stale global editor value" },
      roleTemplatesOnly: true,
    },
  });
  assert.equal(changed.success, true, changed.error?.message);
  assert.equal(changed.data.defaultMode, "auto");
  assert.equal(changed.data.processingMode, "automatic");
  const reopened = await createWorkbenchBridge(options).invoke("get_project_settings", { id: "project-neutral" });
  assert.equal(reopened.data.summaryModelId, "summary-model");
  assert.equal(reopened.data.rewriteModelId, "rewrite-model");
  assert.equal(reopened.data.summaryTemplateId, "summary-template");
  assert.equal(reopened.data.rewriteTemplateId, "rewrite-template");
  assert.equal(reopened.data.summaryTemplateRevision, 2);
  assert.equal(reopened.data.rewriteTemplateRevision, 7);
  assert.equal(reopened.data.rewriteAllocationMode, "model");
  assert.equal(reopened.data.processingMode, "automatic");
  const strategy = JSON.parse(saved.strategyJson);
  assert.equal(strategy.processingMode, "automatic");
  assert.equal(strategy.summaryTemplateDocument.systemPrompt, "Summary rule");
  assert.equal(strategy.rewriteTemplateDocument.systemPrompt, "Rewrite rule");

  const rewriteOnly = await bridge.invoke("update_project", {
    id: "project-neutral", data: { rewriteTemplateId: "next-rewrite-template", roleTemplatesOnly: true },
  });
  assert.equal(rewriteOnly.success, true, rewriteOnly.error?.message);
  const final = await createWorkbenchBridge(options).invoke("get_project_settings", { id: "project-neutral" });
  assert.equal(final.data.summaryTemplateId, "summary-template");
  assert.equal(final.data.summaryTemplateRevision, 2);
  assert.equal(final.data.rewriteTemplateId, "next-rewrite-template");
  assert.equal(final.data.rewriteTemplateRevision, 3);
  assert.equal(final.data.rewriteAllocationMode, "model");
  assert.equal(JSON.parse(saved.strategyJson).summaryTemplateDocument.systemPrompt, "Summary rule");
});

test("multi-scene chapters generate each scene in parallel and publish one chapter patch", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-multi-scene";
  const runId = "run-multi-scene";
  const events = [];
  const generationCalls = [];
  let activeGenerations = 0;
  let maxActiveGenerations = 0;
  const progressSnapshots = [];
  const candidate = (id) => ({ id, chapterId: "chapter-multi-scene", reviewRequired: false, source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文", endQuote: "原文" } });
  // Six calls exercise the hand-off repeatedly: three provider leases are
  // admitted first, then three more are admitted while the earlier responses
  // are still crossing the validation/publication boundary.
  const candidates = ["a", "b", "c", "d", "e", "f"].map((suffix) => candidate(`scene-${suffix}`));
  const summaryRun = { id: runId, status: "completed", sourceId: "source-multi-scene", sourceRevision: 1, splitRevision: 1 };
  const workspace = {
    project: { id: projectId, name: "多场景并行验收", status: "pending", currentStage: 4 },
    snapshot: { id: "snapshot-multi-scene", mode: "semi_automatic", processingMode: "semi_automatic", targetCharacters: 500, concurrency: 3, configJson: JSON.stringify({ autoRetryCount: 0, concurrency: 3 }) },
    source: { id: "source-multi-scene", revision: 1, hash: "source-hash" },
    split: { id: "split-multi-scene", revision: 1 }, summaryRun,
    chapters: [{ id: "chapter-multi-scene", title: "多场景章节", order: 0, text: "原文", needsRewrite: true, summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}, {}] }) }, rewriteReason: { scenes: candidates.map((item) => ({ id: item.id })) } }],
  };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace;
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [summaryRun] };
    if (url === `/api/summary-runs/${runId}/scene-candidates`) return { candidates };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: { scenes: candidates, categoryRules: [] } };
    if (url === "/api/rewrite/plan" && method === "POST") return { plan: { planId: "plan-multi-scene", targetDelta: 500, totalTargetDelta: 500, skipped: false, windows: [84, 84, 84, 84, 82, 82].map((targetDelta, index) => ({ windowId: `window-${["a", "b", "c", "d", "e", "f"][index]}`, targetDelta, startByte: index * 5, endByte: (index + 1) * 5, expectedOriginalHash: "source-hash", originalText: "原文" })) } };
    if (url === "/api/rewrite/allocate" && method === "POST") return { groups: [84, 84, 84, 84, 82, 82].map((targetDelta, index) => ({ windowIds: [`window-${["a", "b", "c", "d", "e", "f"][index]}`], budgets: [{ windowId: `window-${["a", "b", "c", "d", "e", "f"][index]}`, targetDelta }] })) };
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body);
      const windowId = body.plan.windows[0].windowId;
      generationCalls.push(windowId);
      activeGenerations += 1;
      maxActiveGenerations = Math.max(maxActiveGenerations, activeGenerations);
      await new Promise((resolve) => setTimeout(resolve, 25));
      activeGenerations -= 1;
      return { replacements: [{ windowId, replacement: `改写-${windowId}` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      const body = JSON.parse(init.body);
      assert.equal(body.plan.windows.length, 6);
      assert.deepEqual(JSON.parse(body.responseJson).replacements.map((item) => item.windowId), ["window-a", "window-b", "window-c", "window-d", "window-e", "window-f"]);
      return { result: { quality: [{ chapterId: "chapter-multi-scene", evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected multi-scene request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => {
      events.push(message);
      if (message.event === "pipeline-progress") {
        progressSnapshots.push({
          generationCalls: generationCalls.length,
          activeGenerations,
          running: (message.payload.activeTaskLogs ?? []).filter((task) => task.status === "running").length,
        });
      }
    } } }),
  });
  const result = await bridge.invoke("start_rewrite_stage", { projectId });
  assert.equal(result.success, true);
  assert.deepEqual(generationCalls.sort(), ["window-a", "window-b", "window-c", "window-d", "window-e", "window-f"]);
  assert.equal(maxActiveGenerations, 3, "the configured provider concurrency must be enforced");
  const rewriteProgressFrames = events
    .filter((item) => item.event === "pipeline-progress")
    .map((item) => item.payload.activeTaskLogs?.filter((task) => task.operation === "rewrite") ?? []);
  const maxDisplayedRunning = Math.max(...rewriteProgressFrames.map((logs) => logs.filter((task) => task.status === "running").length));
  assert.ok(maxDisplayedRunning <= 3, `rewrite events must show at most 3 admitted tasks, got ${maxDisplayedRunning}`);
  assert.ok(
    rewriteProgressFrames.some((logs) => logs.some((task) => task.taskId === "allocation"
      && task.status === "running"
      && task.label.includes("字数分配")
      && task.label.includes("（进行中）"))),
    "the initial word allocation must publish its admitted running state",
  );
  assert.ok(
    rewriteProgressFrames.some((logs) => logs.some((task) => task.status === "running"
      && task.label.includes("场景改写")
      && task.label.includes("（进行中）"))),
    "an admitted scene rewrite must remain visible with the running suffix",
  );
  assert.ok(rewriteProgressFrames.some((logs) => logs.filter((task) => task.status === "queued").length >= 1), "queued scenes remain visible until a provider slot is admitted");
  const maxDisplayedQueued = Math.max(...rewriteProgressFrames.map((logs) => logs.filter((task) => task.status === "queued").length));
  assert.ok(maxDisplayedQueued <= 3, `rewrite events must show at most 3 queued tasks, got ${maxDisplayedQueued}`);
  assert.ok(
    rewriteProgressFrames.every((logs) => logs.every((task) => task.status !== "completed" && task.status !== "reused")),
    "successful allocation and scene rows are omitted from the live event panel",
  );
  const sceneOneStates = events
    .filter((item) => item.event === "pipeline-progress")
    .flatMap((item) => item.payload.activeTaskLogs ?? [])
    .filter((task) => task.taskId === "scene:window-a")
    .map((task) => task.status);
  assert.ok(sceneOneStates.includes("queued"), "a scene must be visible while waiting for a provider slot");
  assert.ok(sceneOneStates.includes("running"), "a scene must transition to the running state after admission");
  // The provider lease can settle before response validation finishes. The
  // released scene must leave the running set before the next queued scene is
  // admitted, otherwise the desktop footer briefly reports more than the
  // configured three concurrent events.
  const leaseReleaseFrame = progressSnapshots.find((snapshot) => (
    snapshot.generationCalls === 3 && snapshot.activeGenerations === 0 && snapshot.running === 2
  ));
  assert.ok(leaseReleaseFrame, "the provider lease release boundary must publish a progress frame");
  assert.ok(leaseReleaseFrame.running <= 2, "released provider scenes must not remain running during response validation");
  assert.ok(progressSnapshots.every((snapshot) => snapshot.running <= 3), "the live event panel must never exceed configured provider concurrency");
  const finalRewriteLogs = events
    .filter((item) => item.event === "pipeline-progress")
    .at(-1)?.payload.activeTaskLogs?.filter((task) => task.operation === "rewrite") ?? [];
  assert.deepEqual(finalRewriteLogs, [], "a fully published chapter leaves no rewrite event rows behind");
  assert.ok(events.some((event) => event.event === "pipeline-scene-status" && event.payload.status === "completed"));
});

test("automatic rewrite gates the next chapter until the current chapter scenes settle", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-automatic-chapter-gate";
  const runId = "run-automatic-chapter-gate";
  const events = [];
  const generationCalls = [];
  const releaseByChapter = new Map();
  const published = new Set();
  const chapterIds = ["chapter-gate-1", "chapter-gate-2"];
  const secondAllocationGate = Promise.withResolvers();
  const candidates = chapterIds.flatMap((chapterId) => [0, 1, 2].map((index) => ({
    id: `scene-${chapterId}-${index}`,
    chapterId,
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: `p${index + 1}`, endParagraphId: `p${index + 1}`, startQuote: "原文" },
  })));
  const chapters = chapterIds.map((chapterId, order) => ({
    id: chapterId,
    title: `顺序章节${order + 1}`,
    order,
    text: `原文${order + 1}`,
    needsRewrite: true,
    summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}, {}, {}] }) },
    rewriteReason: { scenes: candidates.filter((candidate) => candidate.chapterId === chapterId).map((candidate) => ({ id: candidate.id })) },
  }));
  const run = { id: runId, status: "completed", sourceId: "source-automatic-chapter-gate", sourceRevision: 1, splitRevision: 1 };
  const snapshot = {
    id: "snapshot-automatic-chapter-gate",
    mode: "automatic",
    processingMode: "automatic",
    concurrency: 3,
    targetCharacters: 500,
    configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
  };
  const workspace = () => ({
    project: { id: projectId, name: "自动章节顺序回归", status: "pending", currentStage: 4 },
    snapshot,
    source: { id: "source-automatic-chapter-gate", revision: 1, hash: "source-hash" },
    split: { id: "split-automatic-chapter-gate", revision: 1 },
    summaryRun: run,
    chapters: chapters.map((chapter) => ({
      ...chapter,
      ...(published.has(chapter.id) ? { currentRewrite: { status: "current", text: "改写正文", qualityStatus: "passed" } } : {}),
    })),
  });
  const settingsPayload = () => ({
    ...settings(),
    strategyJson: JSON.stringify({ concurrency: 3, templateDocument: { name: "自动章节顺序模板", identification: { categories: [] } } }),
  });
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settingsPayload() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [run] };
    if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) {
      const chapterId = decodeURIComponent(url.split("chapterIds=")[1] ?? "");
      return { candidates: chapterId ? candidates.filter((candidate) => candidate.chapterId === chapterId) : candidates };
    }
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
      return { set: { scenes: candidates, categoryRules: [] } };
    }
    if (url === "/api/rewrite/plan" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      return {
        plan: {
          planId: `plan-${chapterId}`,
          targetDelta: 500,
          totalTargetDelta: 500,
          skipped: false,
          windows: [166, 166, 168].map((targetDelta, index) => ({ windowId: `window-${chapterId}-${index}`, targetDelta, startByte: index * 5, endByte: (index + 1) * 5, expectedOriginalHash: "source-hash", originalText: "原文" })),
        },
      };
    }
    if (url === "/api/rewrite/allocate" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      // Keep the second allocation in flight while the first chapter takes
      // the other slots. Releasing it then admits the first chapter's queued
      // third scene without depending on which allocation timer fires first.
      if (chapterId === chapterIds[1]) await secondAllocationGate.promise;
      return { groups: [166, 166, 168].map((targetDelta, index) => ({ windowIds: [`window-${chapterId}-${index}`], budgets: [{ windowId: `window-${chapterId}-${index}`, targetDelta }] })) };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const chapterId = body.chapters?.[0]?.chapterId;
      const windowId = body.plan?.windows?.[0]?.windowId;
      generationCalls.push({ chapterId, windowId });
      return new Promise((resolve) => {
        const pending = releaseByChapter.get(chapterId) ?? [];
        pending.push(() => resolve({ replacements: [{ windowId, replacement: `改写-${windowId}` }] }));
        releaseByChapter.set(chapterId, pending);
        if (chapterId === chapterIds[0] && pending.length === snapshot.concurrency - 1) secondAllocationGate.resolve();
      });
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      published.add(chapterId);
      return { result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected chapter gate request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const execution = bridge.invoke("start_pipeline", { request: { projectId } });
  try {
    for (let attempt = 0; attempt < 1000 && (releaseByChapter.get(chapterIds[0])?.length ?? 0) < 3; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.equal(releaseByChapter.get(chapterIds[0])?.length, 3, "the first chapter should occupy all three scene slots");
    assert.equal(generationCalls.some((call) => call.chapterId === chapterIds[1]), false, "the next chapter must wait behind the first chapter scene batch");
    assert.ok(events.some((event) => event.event === "pipeline-progress"
      && (event.payload.activeTaskLogs ?? []).some((task) => task.label.includes("场景改写") && task.status === "running")), "the running scene rows must be visible during the gate");
    assert.ok(events.some((event) => event.event === "pipeline-progress"
      && (event.payload.activeTaskLogs ?? []).filter((task) => task.status === "running").length === 3),
    "three ready scene calls must expose exactly the configured three running events");
    releaseByChapter.get(chapterIds[0]).splice(0).forEach((release) => release());
    for (let attempt = 0; attempt < 1000 && (releaseByChapter.get(chapterIds[1])?.length ?? 0) < 3; attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.equal(releaseByChapter.get(chapterIds[1])?.length, 3, "the second chapter should start after the first chapter settles");
    assert.deepEqual(generationCalls.slice(0, 3).map((call) => call.chapterId), [chapterIds[0], chapterIds[0], chapterIds[0]]);
    releaseByChapter.get(chapterIds[1]).splice(0).forEach((release) => release());
    const result = await execution;
    assert.equal(result.success, true);
  } finally {
    secondAllocationGate.resolve();
    for (const releases of releaseByChapter.values()) releases.splice(0).forEach((release) => release());
    // A failed timing assertion must not wait forever for a later gated
    // chapter. Cancel admission before awaiting cleanup, preserving the
    // original assertion so full-suite contention is reported as a failure.
    if (published.size < chapterIds.length) await bridge.invoke("cancel_pipeline", { projectId });
    await execution.catch(() => undefined);
  }
});

test("automatic scene retries are independent and preserve successful products after chapter failure", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  const values = new Map();
  globalThis.window = {
    location: { origin: "http://renovel.test" },
    localStorage: {
      getItem(key) { return values.has(key) ? values.get(key) : null; },
      setItem(key, value) { values.set(key, String(value)); },
      removeItem(key) { values.delete(key); },
    },
  };
  const projectId = "project-independent-scene-retries";
  const runId = "run-independent-scene-retries";
  const events = [];
  const generationCounts = new Map();
  let planCalls = 0;
  let allocationCalls = 0;
  let publishCalls = 0;
  let automaticPhase = true;
  let published = false;
  const windowIds = ["window-a", "window-b", "window-c"];
  const candidates = windowIds.map((windowId, index) => ({
    id: `scene-${windowId}`,
    chapterId: "chapter-independent-scene-retries",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: `p${index + 1}`, endParagraphId: `p${index + 1}`, startQuote: "原文", endQuote: "原文" },
  }));
  const run = { id: runId, status: "completed", sourceId: "source-independent-scene-retries", sourceRevision: 1, splitRevision: 1 };
  let snapshot = {
    id: "snapshot-independent-scene-retries",
    mode: "automatic",
    processingMode: "automatic",
    targetCharacters: 500,
    concurrency: 3,
    rewriteModelId: "model-a",
    rewriteTemplateId: "template-a",
    rewriteTemplateRevision: 1,
    configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 3, rewriteModelConfig: { retryDelaySeconds: 0 } }),
  };
  const workspace = () => ({
    project: { id: projectId, name: "场景独立重试验收", status: published ? "pending" : "pending", currentStage: published ? 5 : 4 },
    snapshot,
    source: { id: "source-independent-scene-retries", revision: 1, hash: "source-hash" },
    split: { id: "split-independent-scene-retries", revision: 1 },
    summaryRun: run,
    chapters: [{
      id: "chapter-independent-scene-retries",
      title: "场景独立重试章节",
      order: 0,
      text: "原文",
      needsRewrite: true,
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}, {}, {}] }) },
      rewriteReason: { scenes: candidates.map((candidate) => ({ id: candidate.id })) },
      ...(published ? { currentRewrite: { status: "current", text: "最终正文", qualityStatus: "passed" } } : {}),
    }],
  });
  const settingsPayload = {
    revision: 1,
    baseJson: "{}",
    aiJson: "{}",
    strategyJson: JSON.stringify({ autoRetryCount: 3, concurrency: 3 }),
    configJson: "{}",
  };
  const approvedSet = { scenes: candidates, categoryRules: [] };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settingsPayload };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [run] };
    if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) return { candidates };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: approvedSet };
    if (url === "/api/rewrite/plan" && method === "POST") {
      planCalls += 1;
      return {
        plan: {
          planId: "plan-independent-scene-retries",
          targetDelta: 500,
          totalTargetDelta: 500,
          skipped: false,
          windows: windowIds.map((windowId, index) => ({ windowId, targetDelta: index === 2 ? 168 : 166, startByte: index * 5, endByte: (index + 1) * 5, expectedOriginalHash: "source-hash", originalText: "原文" })),
        },
      };
    }
    if (url === "/api/rewrite/allocate" && method === "POST") {
      allocationCalls += 1;
      return { groups: windowIds.map((windowId, index) => ({ windowIds: [windowId], budgets: [{ windowId, targetDelta: index === 2 ? 168 : 166 }] })) };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body);
      const windowId = body.plan.windows[0].windowId;
      const count = (generationCounts.get(windowId) ?? 0) + 1;
      generationCounts.set(windowId, count);
      // During the automatic run, B and C fail every independent attempt.
      // After the chapter is terminal, a user retry makes only those failed
      // scenes succeed; A must remain cached and untouched.
      if (automaticPhase && ["window-b", "window-c"].includes(windowId)) throw new Error("502 Bad Gateway");
      return { replacements: [{ windowId, replacement: `改写-${windowId}` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      publishCalls += 1;
      published = true;
      return { result: { quality: [{ chapterId: "chapter-independent-scene-retries", evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected independent-scene retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });

  const automatic = await bridge.invoke("start_pipeline", { request: { projectId } });
  assert.equal(automatic.success, true);
  assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 4, "window-c": 4 }, "each failed scene gets its own initial attempt plus three retries");
  assert.equal(planCalls, 1);
  assert.equal(allocationCalls, 1);
  assert.equal(publishCalls, 0, "the chapter must not publish a partial atomic patch");
  assert.ok(
    events.some((event) => event.event === "pipeline-progress"
      && event.payload.stage === 4
      && event.payload.activeTaskLogs?.some((task) => task.taskId === "allocation"
        && task.status === "running"
        && task.label.includes("字数分配"))),
    "automatic multi-scene rewrites must expose the model-backed word allocation event",
  );
  assert.ok(events.some((event) => event.event === "pipeline-project-status" && event.payload.status === "completed_with_issues" && event.payload.currentStage === 5));
  for (const windowId of ["window-b", "window-c"]) {
    const retries = events
      .filter((event) => event.event === "pipeline-retry" && event.payload.retryStage === "rewrite" && event.payload.windowId === windowId)
      .map((event) => event.payload.attempt);
    assert.deepEqual(retries, [1, 2, 3], `${windowId} must have an independent retry sequence`);
  }

  // Recreate the bridge like a desktop/Android restart after the user changes
  // the rewrite model and presses Start again.  The automatic scheduler must
  // resume the failed scene checkpoints instead of re-running allocation.
  automaticPhase = false;
  snapshot = { ...snapshot, rewriteModelId: "model-b", rewriteTemplateId: "template-b", rewriteTemplateRevision: 2 };
  const resumedBridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const retried = await resumedBridge.invoke("start_pipeline", { request: { projectId } });
  assert.equal(retried.success, true);
  assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 5, "window-c": 5 }, "a user retry resets only failed scene counters and reuses successful scene output");
  assert.equal(planCalls, 1, "retry must reuse the saved word allocation plan");
  assert.equal(allocationCalls, 1, "retry must reuse the saved allocation groups");
  assert.equal(publishCalls, 1);
  globalThis.window = previousWindow;
});

test("a failed scene retry reuses successful scenes without regenerating the chapter", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const projectId = "project-scene-retry";
  const runId = "run-scene-retry";
  const generationCounts = new Map();
  const events = [];
  let publishCount = 0;
  let failWindowB = true;
  const candidate = (id) => ({ id, chapterId: "chapter-scene-retry", reviewRequired: false, source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文", endQuote: "原文" } });
  const candidates = [candidate("scene-a"), candidate("scene-b")];
  const summaryRun = { id: runId, status: "completed", sourceId: "source-scene-retry", sourceRevision: 1, splitRevision: 1 };
  const workspace = {
    project: { id: projectId, name: "场景失败重试验收", status: "pending", currentStage: 4 },
    snapshot: { id: "snapshot-scene-retry", mode: "semi_automatic", processingMode: "semi_automatic", targetCharacters: 500, configJson: JSON.stringify({ autoRetryCount: 0 }) },
    source: { id: "source-scene-retry", revision: 1, hash: "source-hash" },
    split: { id: "split-scene-retry", revision: 1 }, summaryRun,
    chapters: [{ id: "chapter-scene-retry", title: "场景失败章节", order: 0, text: "原文", needsRewrite: true, summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}, {}] }) }, rewriteReason: { scenes: candidates.map((item) => ({ id: item.id })) } }],
  };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace;
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [summaryRun] };
    if (url === `/api/summary-runs/${runId}/scene-candidates`) return { candidates };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: { scenes: candidates, categoryRules: [] } };
    if (url === "/api/rewrite/plan" && method === "POST") return { plan: { planId: "plan-scene-retry", targetDelta: 500, totalTargetDelta: 500, skipped: false, windows: [{ windowId: "window-a", targetDelta: 250, startByte: 0, endByte: 5, expectedOriginalHash: "source-hash", originalText: "原文" }, { windowId: "window-b", targetDelta: 250, startByte: 5, endByte: 10, expectedOriginalHash: "source-hash", originalText: "原文" }] } };
    if (url === "/api/rewrite/allocate" && method === "POST") return { groups: [{ windowIds: ["window-a", "window-b"], budgets: [{ windowId: "window-a", targetDelta: 250 }, { windowId: "window-b", targetDelta: 250 }] }] };
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body);
      const windowId = body.plan.windows[0].windowId;
      generationCounts.set(windowId, (generationCounts.get(windowId) ?? 0) + 1);
      if (windowId === "window-b" && failWindowB) { failWindowB = false; throw new Error("502 Bad Gateway"); }
      return { replacements: [{ windowId, replacement: `改写-${windowId}` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      publishCount += 1;
      return { result: { quality: [{ chapterId: "chapter-scene-retry", evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected scene retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({ requestJson, authFetch: async () => { throw new Error("authFetch is not part of this test"); }, iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }) });
  const first = await bridge.invoke("start_rewrite_stage", { projectId });
  assert.equal(first.success, true);
  assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 1 });
  assert.equal(publishCount, 0);
  const firstRewriteLogs = events
    .filter((item) => item.event === "pipeline-progress")
    .at(-1)?.payload.activeTaskLogs?.filter((task) => task.operation === "rewrite") ?? [];
  assert.equal(
    firstRewriteLogs.some((task) => task.label.includes("场景改写1") && (task.status === "completed" || task.status === "reused")),
    false,
    "a successful scene must not remain in the live event panel after its sibling fails",
  );
  assert.ok(
    firstRewriteLogs.every((task) => task.status !== "error" && task.status !== "completed" && task.status !== "reused"),
    "failed and successful scene rows are both omitted from the live event panel",
  );
  assert.ok(events.some((event) => event.event === "pipeline-scene-status" && event.payload.status === "error"), "the failure remains available in the durable scene status stream");
  assert.ok(firstRewriteLogs.filter((task) => task.label.includes("场景改写")).every((task) => !task.label.includes("window-")));
  const retryStartIndex = events.length;
  const retry = await bridge.invoke("retry_failed", { projectId, chapterIds: ["chapter-scene-retry"] });
  assert.equal(retry.success, true);
  assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 2 });
  assert.equal(publishCount, 1);
  const retryProgressFrames = events
    .slice(retryStartIndex)
    .filter((item) => item.event === "pipeline-progress")
    .map((item) => item.payload.activeTaskLogs?.filter((task) => task.operation === "rewrite") ?? []);
  assert.ok(
    retryProgressFrames.every((logs) => logs.every((task) => task.status !== "completed" && task.status !== "reused")),
    "successful retry rows are omitted from the live event panel",
  );
  const retryRewriteLogs = events
    .filter((item) => item.event === "pipeline-progress")
    .at(-1)?.payload.activeTaskLogs?.filter((task) => task.operation === "rewrite") ?? [];
  assert.deepEqual(retryRewriteLogs, [], "a successful retry also removes the chapter rewrite rows");
  const regenerated = await bridge.invoke("regenerate_rewrite", { projectId, chapterIds: ["chapter-scene-retry"] });
  assert.equal(regenerated.success, true);
  assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 2, "window-b": 3 });
  assert.equal(publishCount, 2);
});

test("quality retry clears durable scene products before calling the model again", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const projectId = "project-quality-retry-scene-cache";
  const runId = "run-quality-retry-scene-cache";
  const chapterId = "chapter-quality-retry-scene-cache";
  const candidate = { id: "scene-quality-retry", chapterId, reviewRequired: false, source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文" } };
  const summaryRun = { id: runId, status: "completed", sourceId: "source-quality-retry", sourceRevision: 1, splitRevision: 1 };
  const checkpoints = new Map();
  const deleted = [];
  let generationCalls = 0;
  let publishCalls = 0;
  let published = false;
  const workspace = () => ({
    project: { id: projectId, name: "质量重试缓存验收", status: "pending", currentStage: 4 },
    snapshot: { id: "snapshot-quality-retry", mode: "semi_automatic", processingMode: "semi_automatic", targetCharacters: 500, configJson: JSON.stringify({ autoRetryCount: 0 }) },
    source: { id: "source-quality-retry", revision: 1, hash: "source-hash" },
    split: { id: "split-quality-retry", revision: 1 },
    summaryRun,
    chapters: [{
      id: chapterId,
      title: "质量重试章节",
      order: 0,
      text: "原文",
      needsRewrite: true,
      ...(published ? { currentRewrite: { status: "current", text: "短的改写", textAvailable: true, qualityStatus: "too_short" } } : {}),
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      rewriteReason: { scenes: [{ id: candidate.id }] },
    }],
  });
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.endsWith("/activity/lease")) return { acquired: true };
    if (url.endsWith("/activity/retry") && method === "POST") return { chapterIds: JSON.parse(init.body).chapterIds ?? [] };
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [summaryRun] };
    if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) return { candidates: [candidate] };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: { scenes: [candidate], categoryRules: [] } };
    if (url === "/api/rewrite/plan" && method === "POST") return { plan: { planId: "plan-quality-retry", targetDelta: 500, totalTargetDelta: 500, skipped: false, windows: [{ windowId: "window-quality-retry", targetDelta: 500, startByte: 0, endByte: 5, expectedOriginalHash: "source-hash", originalText: "原文" }] } };
    if (url === "/api/rewrite/allocate" && method === "POST") return { groups: [{ windowIds: ["window-quality-retry"], budgets: [{ windowId: "window-quality-retry", targetDelta: 500 }] }] };
    if (url.startsWith("/api/rewrite/checkpoints?") && method === "GET") return { checkpoints: [...checkpoints.values()] };
    if (url === "/api/rewrite/checkpoints" && method === "POST") {
      const body = JSON.parse(init.body);
      checkpoints.set(`${body.chapterId}:${body.kind}:${body.windowId}`, body);
      return { checkpoint: body };
    }
    if (url.startsWith("/api/rewrite/checkpoints?") && method === "DELETE") {
      const query = new URL(url, "http://renovel.test").searchParams;
      deleted.push({ chapterId: query.get("chapterId"), kind: query.get("kind") });
      for (const [key, checkpoint] of checkpoints) {
        if (query.get("kind") && checkpoint.kind !== query.get("kind")) continue;
        if (query.get("chapterId") && checkpoint.chapterId !== query.get("chapterId")) continue;
        checkpoints.delete(key);
      }
      return { deleted: 1 };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      generationCalls += 1;
      return { replacements: [{ windowId: "window-quality-retry", replacement: `模型输出-${generationCalls}` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      publishCalls += 1;
      published = true;
      return { result: { quality: [{ chapterId, evaluation: { status: "too_short", actualDelta: 100 } }] } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected quality retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({ requestJson, authFetch: async () => { throw new Error("authFetch is not part of this test"); }, iframe: () => ({ contentWindow: { postMessage() {} } }) });
  const first = await bridge.invoke("start_rewrite_stage", { projectId });
  assert.equal(first.success, true, first.error?.message);
  assert.equal(generationCalls, 1);
  assert.equal(publishCalls, 1);
  assert.ok([...checkpoints.values()].some(checkpoint => checkpoint.kind === "allocation"));
  assert.ok([...checkpoints.values()].some(checkpoint => checkpoint.kind === "scene"));

  const retry = await bridge.invoke("retry_failed", { projectId, chapterIds: [chapterId], rewriteOnly: true, qualityRetry: true });
  assert.equal(retry.success, true, retry.error?.message);
  assert.equal(generationCalls, 2, "quality retry must call the model instead of reusing the scene response");
  assert.equal(publishCalls, 2);
  assert.ok(deleted.some(item => item.chapterId === chapterId && item.kind === "scene"), "quality retry must delete only scene checkpoints");
  assert.ok([...checkpoints.values()].some(checkpoint => checkpoint.kind === "allocation"), "word allocation checkpoint remains reusable");
});

test("rewrite retries honor the project strategy count when the snapshot is stale", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-strategy-retry-count";
  const runId = "run-strategy-retry-count";
  const events = [];
  const candidate = {
    id: "scene-strategy-retry-count",
    chapterId: "chapter-strategy-retry-count",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文", endQuote: "原文" },
  };
  const summaryRun = { id: runId, status: "completed", sourceId: "source-strategy-retry-count", sourceRevision: 1, splitRevision: 1 };
  const workspace = {
    project: { id: projectId, name: "策略重试次数验收", status: "pending", currentStage: 4 },
    // The old immutable snapshot says 0, while the current project settings
    // intentionally say 3. Execution must use the settings value.
    snapshot: { id: "snapshot-strategy-retry-count", mode: "semi_automatic", processingMode: "semi_automatic", targetCharacters: 500, configJson: JSON.stringify({ autoRetryCount: 0, rewriteModelConfig: { retryDelaySeconds: 0 } }) },
    source: { id: "source-strategy-retry-count", revision: 1, hash: "source-hash" },
    split: { id: "split-strategy-retry-count", revision: 1 },
    summaryRun,
    chapters: [{
      id: candidate.chapterId,
      title: "策略重试章节",
      order: 0,
      text: "原文",
      needsRewrite: true,
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      rewriteReason: { scenes: [{ id: candidate.id }] },
    }],
  };
  const settingsPayload = {
    revision: 1,
    baseJson: "{}",
    aiJson: "{}",
    strategyJson: JSON.stringify({ autoRetryCount: 3 }),
    configJson: "{}",
  };
  let generationCalls = 0;
  let publishCalls = 0;
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settingsPayload };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace;
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [summaryRun] };
    if (url === `/api/summary-runs/${runId}/scene-candidates`) return { candidates: [candidate] };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: { scenes: [candidate], categoryRules: [] } };
    if (url === "/api/rewrite/plan" && method === "POST") return {
      plan: {
        planId: "plan-strategy-retry-count",
        targetDelta: 500,
        totalTargetDelta: 500,
        skipped: false,
        windows: [{ windowId: "window-strategy-retry-count", targetDelta: 500, startByte: 0, endByte: 5, expectedOriginalHash: "source-hash", originalText: "原文" }],
      },
    };
    if (url === "/api/rewrite/allocate" && method === "POST") return { groups: [{ windowIds: ["window-strategy-retry-count"], budgets: [{ windowId: "window-strategy-retry-count", targetDelta: 500 }] }] };
    if (url === "/api/rewrite/generate" && method === "POST") {
      generationCalls += 1;
      if (generationCalls <= 3) throw new Error('provider returned an empty response (finish reason: Some("stop"))');
      return { replacements: [{ windowId: "window-strategy-retry-count", replacement: "重试成功的改写" }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      publishCalls += 1;
      return { result: { quality: [{ chapterId: candidate.chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    throw new Error(`unexpected strategy retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const result = await bridge.invoke("start_rewrite_stage", { projectId });
  assert.equal(result.success, true);
  assert.equal(generationCalls, 4, "three configured retries should follow the initial failed generation");
  assert.equal(publishCalls, 1);
  const retryEvents = events.filter((event) => event.event === "pipeline-retry" && event.payload.retryStage === "rewrite");
  assert.equal(retryEvents.length, 3);
  assert.deepEqual(retryEvents.map((event) => event.payload.attempt), [1, 2, 3]);
});

test("failed scene products survive bridge reload and retry_failed selects only the failed chapter", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  const values = new Map();
  globalThis.window = {
    location: { origin: "http://renovel.test" },
    localStorage: {
      getItem: (key) => values.get(key) ?? null,
      setItem: (key, value) => { values.set(key, String(value)); },
      removeItem: (key) => { values.delete(key); },
    },
  };
  const projectId = "project-durable-scene-retry";
  const runId = "run-durable-scene-retry";
  const generationCounts = new Map();
  let allocationCalls = 0;
  let failWindowB = true;
  let publishCount = 0;
  const candidates = ["scene-a", "scene-b"].map((id) => ({
    id,
    chapterId: "chapter-durable-scene-retry",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文", endQuote: "原文" },
  }));
  const summaryRun = { id: runId, status: "completed", sourceId: "source-durable-scene-retry", sourceRevision: 1, splitRevision: 1 };
  const workspace = {
    project: { id: projectId, name: "持久场景失败重试", status: "pending", currentStage: 4 },
    snapshot: { id: "snapshot-durable-scene-retry", mode: "semi_automatic", processingMode: "semi_automatic", targetCharacters: 500, configJson: JSON.stringify({ autoRetryCount: 0 }) },
    source: { id: "source-durable-scene-retry", revision: 1, hash: "source-hash" },
    split: { id: "split-durable-scene-retry", revision: 1 },
    summaryRun,
    chapters: [{
      id: "chapter-durable-scene-retry",
      title: "持久失败章节",
      order: 0,
      text: "原文",
      needsRewrite: true,
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}, {}] }) },
      rewriteReason: { scenes: candidates.map((item) => ({ id: item.id })) },
    }],
  };
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace;
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [summaryRun] };
    if (url === `/api/summary-runs/${runId}/scene-candidates`) return { candidates };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: { scenes: candidates, categoryRules: [] } };
    if (url === "/api/rewrite/plan" && method === "POST") return { plan: { planId: "plan-durable-scene-retry", targetDelta: 500, totalTargetDelta: 500, skipped: false, windows: ["a", "b"].map((suffix, index) => ({ windowId: `window-${suffix}`, targetDelta: 250, startByte: index * 5, endByte: (index + 1) * 5, expectedOriginalHash: "source-hash", originalText: "原文" })) } };
    if (url === "/api/rewrite/allocate" && method === "POST") {
      allocationCalls += 1;
      return { groups: ["a", "b"].map((suffix) => ({ windowIds: [`window-${suffix}`], budgets: [{ windowId: `window-${suffix}`, targetDelta: 250 }] })) };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body);
      const windowId = body.plan.windows[0].windowId;
      generationCounts.set(windowId, (generationCounts.get(windowId) ?? 0) + 1);
      if (windowId === "window-b" && failWindowB) { failWindowB = false; throw new Error("502 Bad Gateway"); }
      return { replacements: [{ windowId, replacement: `改写-${windowId}` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      publishCount += 1;
      return { result: { quality: [{ chapterId: "chapter-durable-scene-retry", evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected durable retry request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({ requestJson, authFetch: async () => { throw new Error("authFetch is not part of this test"); }, iframe: () => ({ contentWindow: { postMessage() {} } }) });
  try {
    const first = await bridge.invoke("start_rewrite_stage", { projectId });
    assert.equal(first.success, true);
    assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 1 });
    assert.equal(allocationCalls, 1);
    const reloadedBridge = createWorkbenchBridge({ requestJson, authFetch: async () => { throw new Error("authFetch is not part of this test"); }, iframe: () => ({ contentWindow: { postMessage() {} } }) });
    const retry = await reloadedBridge.invoke("retry_failed", { projectId, rewriteOnly: true });
    assert.equal(retry.success, true);
    assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 2 });
    assert.equal(allocationCalls, 1, "retry_failed must reuse the persisted allocation");
    assert.equal(publishCount, 1);
  } finally {
    globalThis.window = previousWindow;
  }
});

test("automatic single-chapter regeneration keeps its user priority inside the shared pool", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  globalThis.window ??= { location: { origin: "http://renovel.test" } };
  const projectId = "project-auto-single-rewrite";
  const runId = "run-auto-single-rewrite";
  const events = [];
  const planCalls = [];
  const generationCalls = [];
  const stopCalls = [];
  let releaseNormal;
  const publishedChapters = new Set();
  const candidate = (chapterId) => ({
    id: `scene-${chapterId}`,
    chapterId,
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文" },
  });
  const chapters = {
    normal: {
      id: "chapter-normal",
      title: "普通改写章节",
      order: 0,
      text: "普通原文",
      needsRewrite: true,
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      rewriteReason: { scenes: [{ id: "scene-chapter-normal" }] },
    },
    manual: {
      id: "chapter-manual",
      title: "单章重新改写",
      order: 1,
      text: "单章原文",
      // A successful chapter no longer needs automatic rewrite, but it must
      // remain eligible for explicit manual regeneration through the same
      // shared concurrency pool.
      needsRewrite: false,
      currentRewrite: { status: "current", text: "旧的改写正文", qualityStatus: "passed" },
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      rewriteReason: { scenes: [{ id: "scene-chapter-manual" }] },
    },
    manualTwo: {
      id: "chapter-manual-two",
      title: "第二个重新改写章节",
      order: 2,
      text: "第二个单章原文",
      needsRewrite: true,
      // This chapter is already in the ordinary automatic backlog when the
      // user clicks manual regeneration. The request must promote that
      // reservation into the FIFO manual lane instead of being acknowledged
      // as an already queued duplicate.
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      rewriteReason: { scenes: [{ id: "scene-chapter-manual-two" }] },
    },
  };
  const run = { id: runId, status: "completed", sourceId: "source-auto-single-rewrite", sourceRevision: 1, splitRevision: 1 };
  const settingsPayload = {
    ...settings(),
    strategyJson: JSON.stringify({ concurrency: 1, templateDocument: { name: "自动单章模板", identification: { categories: [] } } }),
  };
  const workspace = () => ({
    project: { id: projectId, name: "自动单章优先级", status: "running", currentStage: 2 },
    snapshot: { id: "snapshot-auto-single-rewrite", mode: "automatic", processingMode: "automatic", concurrency: 1, targetCharacters: 500, configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }) },
    source: { id: "source-auto-single-rewrite", revision: 1, hash: "source-hash" },
    split: { id: "split-auto-single-rewrite", revision: 1 },
    summaryRun: run,
    chapters: Object.values(chapters).map((chapter) => ({
      ...chapter,
      ...(publishedChapters.has(chapter.id) ? { currentRewrite: { status: "current", text: `新的${chapter.title}正文`, qualityStatus: "passed" } } : {}),
    })),
  });
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settingsPayload };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [run] };
    if (url === `/api/summary-runs/${runId}/scene-candidates` || url.startsWith(`/api/summary-runs/${runId}/scene-candidates?`)) {
      const chapterId = decodeURIComponent(url.split("chapterIds=")[1] ?? "");
      return { candidates: chapterId ? [candidate(chapterId)] : Object.keys(chapters).map((id) => candidate(`chapter-${id}`)) };
    }
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
      return { set: { scenes: [candidate("chapter-normal"), candidate("chapter-manual"), candidate("chapter-manual-two")], categoryRules: [] } };
    }
    if (url === "/api/rewrite/plan" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const chapterId = body.chapters?.[0]?.chapterId;
      planCalls.push(chapterId);
      return { plan: { planId: `plan-${chapterId}`, targetDelta: 500, totalTargetDelta: 500, skipped: false, windows: [{ windowId: `window-${chapterId}`, targetDelta: 500, startByte: 0, endByte: 10, expectedOriginalHash: "source-hash", originalText: "原文" }] } };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const chapterId = body.chapters?.[0]?.chapterId;
      generationCalls.push(chapterId);
      if (chapterId === "chapter-normal") {
        return new Promise((resolve) => { releaseNormal = () => resolve({ replacements: [{ windowId: `window-${chapterId}`, replacement: "新的普通正文" }] }); });
      }
      return { replacements: [{ windowId: `window-${chapterId}`, replacement: "新的单章正文" }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      publishedChapters.add(chapterId);
      return { result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url === `/api/summary-runs/${runId}/stop` && method === "POST") {
      stopCalls.push(url);
      return { run: { ...run, status: "paused" } };
    }
    if (url === `/api/projects/${projectId}/workbench-checkpoint` && method === "PUT") return { checkpoint: { stage: 5 } };
    if (url === "/api/models") return { models: [] };
    throw new Error(`unexpected automatic single rewrite request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: (message) => events.push(message) } }),
  });
  const execution = bridge.invoke("start_pipeline", { request: { projectId } });
  try {
    for (let attempt = 0; attempt < 200 && !generationCalls.includes("chapter-normal"); attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.deepEqual(generationCalls, ["chapter-normal"], "the normal rewrite occupies the only pool slot first");
    const queued = await bridge.invoke("regenerate_rewrite", { projectId, chapterIds: ["chapter-manual-two", "chapter-manual"] });
    assert.equal(queued.success, true);
    assert.equal(queued.data?.queued, true);
    assert.deepEqual(stopCalls, [], "a single-chapter regeneration must not stop the automatic run");
    assert.deepEqual(generationCalls, ["chapter-normal"], "the user request waits behind the occupied slot");
    const duplicate = await bridge.invoke("regenerate_rewrite", { projectId, chapterIds: ["chapter-manual-two"] });
    assert.equal(duplicate.success, true);
    assert.equal(duplicate.data?.alreadyQueued, true, "duplicate manual clicks are acknowledged without a second queue entry");
    releaseNormal?.();
    for (let attempt = 0; attempt < 200 && !generationCalls.includes("chapter-manual"); attempt += 1) {
      await new Promise((resolve) => setTimeout(resolve, 10));
    }
    assert.deepEqual(generationCalls, ["chapter-normal", "chapter-manual-two", "chapter-manual"], "manual chapters run in click FIFO order before another automatic rewrite");
    const result = await execution;
    assert.equal(result.success, true);
    assert.deepEqual(planCalls, ["chapter-normal", "chapter-manual-two", "chapter-manual"]);
    assert.ok(events.some((event) => event.event === "pipeline-chapter-status"
      && event.payload.chapterId === "chapter-manual"
      && event.payload.status === "queued"
      && event.payload.priority === "user"));
  } finally {
    releaseNormal?.();
    await execution.catch(() => undefined);
  }
});

test("automatic manual regeneration drains ten queued chapters without early terminal completion", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  const storageValues = new Map();
  globalThis.window = {
    location: { origin: "http://renovel.test" },
    localStorage: {
      getItem: key => storageValues.get(key) ?? null,
      setItem: (key, value) => storageValues.set(key, String(value)),
      removeItem: key => storageValues.delete(key),
    },
  };
  const projectId = "project-auto-ten-manual-rewrites";
  const runId = "run-auto-ten-manual-rewrites";
  const manualIds = Array.from({ length: 10 }, (_, index) => `manual-${index}`);
  const events = [];
  const generationCalls = [];
  const published = new Set();
  const releaseManual = new Map();
  let releaseNormal;
  let holdManual = true;
  let activeGenerations = 0;
  let maxActiveGenerations = 0;
  const candidate = chapterId => ({
    id: `scene-${chapterId}`,
    chapterId,
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文" },
  });
  const chapters = [
    {
      id: "normal",
      title: "普通自动章节",
      order: 0,
      text: "普通原文",
      needsRewrite: true,
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      rewriteReason: { scenes: [{ id: "scene-normal" }] },
    },
    ...manualIds.map((id, order) => ({
      id,
      title: `手动章节${order + 1}`,
      order: order + 1,
      text: `原文${order + 1}`,
      needsRewrite: false,
      currentRewrite: { status: "current", text: `旧正文${order + 1}`, qualityStatus: "passed" },
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      rewriteReason: { scenes: [{ id: `scene-${id}` }] },
    })),
  ];
  const run = { id: runId, status: "completed", sourceId: "source-auto-ten-manual", sourceRevision: 1, splitRevision: 1 };
  const workspace = () => ({
    project: { id: projectId, name: "十章手动队列", status: "running", currentStage: 4 },
    snapshot: {
      id: "snapshot-auto-ten-manual",
      mode: "automatic",
      processingMode: "automatic",
      concurrency: 3,
      targetCharacters: 500,
      configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", autoRetryCount: 0 }),
    },
    source: { id: "source-auto-ten-manual", revision: 1, hash: "source-hash" },
    split: { id: "split-auto-ten-manual", revision: 1 },
    summaryRun: run,
    chapters: chapters.map(chapter => ({
      ...chapter,
      ...(published.has(chapter.id) ? { currentRewrite: { status: "current", text: `新正文${chapter.id}`, qualityStatus: "passed" } } : {}),
    })),
  });
  const releaseHeldManual = () => {
    holdManual = false;
    for (const resolve of releaseManual.values()) resolve();
    releaseManual.clear();
  };
  const bridge = createWorkbenchBridge({
    requestJson: async (url, init = {}) => {
      const method = init.method ?? "GET";
      if (url.includes("/execution/recover")) return { recovered: 0 };
      if (url === "/api/models") return { models: [] };
      if (url === `/api/projects/${projectId}/settings`) return { settings: { ...settings(), strategyJson: JSON.stringify({ concurrency: 3, autoRetryCount: 0 }) } };
      if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
      if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [run] };
      if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) return { candidates: chapters.map(chapter => candidate(chapter.id)) };
      if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
        return { set: { scenes: chapters.map(chapter => candidate(chapter.id)), categoryRules: [] } };
      }
      if (url === "/api/rewrite/plan" && method === "POST") {
        const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
        return { plan: { planId: `plan-${chapterId}`, targetDelta: 500, totalTargetDelta: 500, skipped: false, windows: [{ windowId: `window-${chapterId}`, targetDelta: 500, startByte: 0, endByte: 6, expectedOriginalHash: "source-hash", originalText: "原文" }] } };
      }
      if (url === "/api/rewrite/generate" && method === "POST") {
        const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
        generationCalls.push(chapterId);
        activeGenerations += 1;
        maxActiveGenerations = Math.max(maxActiveGenerations, activeGenerations);
        try {
          if (chapterId === "normal") {
            await new Promise((resolve, reject) => {
              releaseNormal = resolve;
              init.signal?.addEventListener("abort", () => reject(new DOMException("Aborted", "AbortError")), { once: true });
            });
          } else if (chapterId === "manual-4") {
            throw new Error("provider returned HTTP 400");
          } else if (holdManual) {
            await new Promise(resolve => releaseManual.set(chapterId, resolve));
          }
          return { replacements: [{ windowId: `window-${chapterId}`, replacement: `新正文${chapterId}` }] };
        } finally {
          activeGenerations -= 1;
        }
      }
      if (url === "/api/rewrite/publish" && method === "POST") {
        const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
        published.add(chapterId);
        return { result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
      }
      if (url.endsWith("/workbench-checkpoint") && method === "PUT") return { checkpoint: { stage: 5 } };
      throw new Error(`unexpected ten-chapter queue request: ${method} ${url}`);
    },
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage: event => events.push(event) } }),
  });
  const execution = bridge.invoke("start_pipeline", { request: { projectId } });
  try {
    for (let attempt = 0; attempt < 300 && !releaseNormal; attempt += 1) await new Promise(resolve => setTimeout(resolve, 10));
    assert.equal(typeof releaseNormal, "function", "the automatic chapter must occupy the running pool");
    const queuedResponses = [];
    for (const chapterId of manualIds) {
      queuedResponses.push(await bridge.invoke("regenerate_rewrite", { projectId, chapterIds: [chapterId] }));
    }
    assert.ok(queuedResponses.every(response => response.success && response.data?.queued));
    const queuedResume = JSON.parse(storageValues.get(`renovel.rewrite-resume.v1.${projectId}`));
    assert.deepEqual(queuedResume.manualRewriteQueue, manualIds);
    const liveFrames = events.filter(event => event.event === "pipeline-progress" && event.payload.status === "running");
    assert.ok(liveFrames.some(event => (event.payload.activeTaskLogs ?? []).filter(task => task.status === "queued").length <= 3));
    releaseNormal?.();
    for (let attempt = 0; attempt < 300 && (activeGenerations < 3 || generationCalls.length < 4); attempt += 1) {
      await new Promise(resolve => setTimeout(resolve, 10));
    }
    assert.equal(activeGenerations, 3);
    assert.deepEqual(generationCalls.slice(0, 4), ["normal", "manual-0", "manual-1", "manual-2"]);
    releaseHeldManual();
    const terminal = await execution;
    assert.equal(terminal.success, true);
    assert.equal(maxActiveGenerations, 3);
    assert.deepEqual(generationCalls.filter(id => id.startsWith("manual-")), manualIds);
    assert.equal(published.has("manual-4"), false, "the simulated API failure remains a terminal queue outcome");
    const lastManualTerminal = Math.max(...events.map((event, index) => event.event === "pipeline-chapter-status"
      && manualIds.includes(event.payload.chapterId)
      && ["completed", "error"].includes(event.payload.status) ? index : -1));
    const stageComplete = events.findIndex(event => event.event === "pipeline-stage-complete" && event.payload.stage === 4);
    assert.ok(stageComplete > lastManualTerminal, "the automatic terminal event must follow every manual chapter outcome");
    const settledResume = JSON.parse(storageValues.get(`renovel.rewrite-resume.v1.${projectId}`));
    assert.deepEqual(settledResume.manualRewriteQueue, []);
  } finally {
    releaseNormal?.();
    releaseHeldManual();
    await execution.catch(() => undefined);
    globalThis.window = previousWindow;
  }
});

test("manual regeneration hands off when the rewrite worker closes during checkpoint preparation", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  globalThis.window = { location: { origin: "http://renovel.test" } };
  const projectId = "project-manual-close-race";
  const runId = "run-manual-close-race";
  const generationCalls = [];
  const published = new Set();
  const candidate = chapterId => ({
    id: `scene-${chapterId}`,
    chapterId,
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p1", endParagraphId: "p1", startQuote: "原文" },
  });
  const chapters = [
    {
      id: "initial",
      title: "先行章节",
      order: 0,
      text: "先行原文",
      needsRewrite: true,
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      rewriteReason: { scenes: [{ id: "scene-initial" }] },
    },
    {
      id: "manual",
      title: "竞态手动章节",
      order: 1,
      text: "手动原文",
      needsRewrite: false,
      currentRewrite: { status: "current", text: "旧正文", qualityStatus: "passed" },
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}] }) },
      rewriteReason: { scenes: [{ id: "scene-manual" }] },
    },
  ];
  const run = { id: runId, status: "completed", sourceId: "source-manual-close-race", sourceRevision: 1, splitRevision: 1 };
  const workspace = () => ({
    project: { id: projectId, name: "改写关闭竞态", status: "running", currentStage: 4 },
    snapshot: {
      id: "snapshot-manual-close-race",
      mode: "automatic",
      processingMode: "automatic",
      concurrency: 1,
      targetCharacters: 500,
      configJson: JSON.stringify({ mode: "automatic", processingMode: "automatic", concurrency: 1, autoRetryCount: 0 }),
    },
    source: { id: "source-manual-close-race", revision: 1, hash: "source-hash" },
    split: { id: "split-manual-close-race", revision: 1 },
    summaryRun: run,
    chapters: chapters.map(chapter => ({
      ...chapter,
      ...(published.has(chapter.id) ? { currentRewrite: { status: "current", text: `新正文${chapter.id}`, qualityStatus: "passed" } } : {}),
    })),
  });
  let bridge;
  let queuedRequest;
  let holdWorkspaceRead = false;
  let releaseWorkspaceRead;
  let resolveWorkspaceReadStarted;
  const workspaceReadStarted = new Promise(resolve => { resolveWorkspaceReadStarted = resolve; });
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: { ...settings(), strategyJson: JSON.stringify({ concurrency: 1, autoRetryCount: 0 }) } };
    if (url === `/api/projects/${projectId}/workspace?view=index` && holdWorkspaceRead) {
      holdWorkspaceRead = false;
      resolveWorkspaceReadStarted();
      await new Promise(resolve => { releaseWorkspaceRead = resolve; });
    }
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs` && method === "GET") return { runs: [run] };
    if (url.startsWith(`/api/summary-runs/${runId}/scene-candidates`)) return { candidates: chapters.map(chapter => candidate(chapter.id)) };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
      return { set: { scenes: chapters.map(chapter => candidate(chapter.id)), categoryRules: [] } };
    }
    if (url.startsWith("/api/rewrite/checkpoints")) return {};
    if (url === "/api/rewrite/plan" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      return { plan: { planId: `plan-${chapterId}`, targetDelta: 500, totalTargetDelta: 500, skipped: false, windows: [{ windowId: `window-${chapterId}`, targetDelta: 500, startByte: 0, endByte: 6, expectedOriginalHash: "source-hash", originalText: "原文" }] } };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      generationCalls.push(chapterId);
      return { replacements: [{ windowId: `window-${chapterId}`, replacement: `新正文${chapterId}` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      published.add(chapterId);
      if (chapterId === "initial") {
        holdWorkspaceRead = true;
        queuedRequest = bridge.invoke("regenerate_rewrite", { projectId, chapterIds: ["manual"] });
      }
      return { result: { quality: [{ chapterId, evaluation: { status: "passed", actualDelta: 500 } }] } };
    }
    if (url.endsWith("/workbench-checkpoint") && method === "PUT") return { checkpoint: { stage: 5 } };
    throw new Error(`unexpected close-race request: ${method} ${url}`);
  };
  bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage() {} } }),
  });
  const execution = bridge.invoke("start_pipeline", { request: { projectId } });
  try {
    await workspaceReadStarted;
    await new Promise(resolve => setTimeout(resolve, 25));
    releaseWorkspaceRead?.();
    const queued = await queuedRequest;
    assert.equal(queued.success, true);
    assert.equal(queued.data?.queued, true);
    for (let attempt = 0; attempt < 300 && !generationCalls.includes("manual"); attempt += 1) {
      await new Promise(resolve => setTimeout(resolve, 10));
    }
    assert.deepEqual(generationCalls, ["initial", "manual"]);
    const result = await execution;
    assert.equal(result.success, true);
  } finally {
    releaseWorkspaceRead?.();
    await queuedRequest?.catch(() => undefined);
    await execution.catch(() => undefined);
    globalThis.window = previousWindow;
  }
});

test("switching rewrite model and template preserves successful scene products", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  const values = new Map();
  globalThis.window = {
    location: { origin: "http://renovel.test" },
    localStorage: {
      getItem(key) { return values.has(key) ? values.get(key) : null; },
      setItem(key, value) { values.set(key, String(value)); },
      removeItem(key) { values.delete(key); },
    },
  };
  const projectId = "project-model-template-resume";
  const runId = "run-model-template-resume";
  const candidates = ["a", "b"].map((suffix) => ({
    id: `scene-${suffix}`,
    chapterId: "chapter-model-template-resume",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: `p-${suffix}`, endParagraphId: `p-${suffix}`, startQuote: "原文", endQuote: "原文" },
  }));
  const summaryRun = { id: runId, status: "completed", sourceId: "source-model-template-resume", sourceRevision: 1, splitRevision: 1 };
  let snapshot = {
    id: "snapshot-model-template-resume",
    mode: "semi_automatic",
    processingMode: "semi_automatic",
    targetCharacters: 800,
    rewriteModelId: "model-a",
    rewriteTemplateId: "template-a",
    rewriteTemplateRevision: 1,
    configJson: JSON.stringify({ autoRetryCount: 0, rewriteModelConfig: { retryDelaySeconds: 0 } }),
  };
  const workspace = () => ({
    project: { id: projectId, name: "模型模板切换恢复", status: "pending", currentStage: 4 },
    snapshot,
    source: { id: "source-model-template-resume", revision: 1, hash: "source-hash" },
    split: { id: "split-model-template-resume", revision: 1 },
    summaryRun,
    chapters: [{
      id: "chapter-model-template-resume",
      title: "模型模板切换章节",
      order: 0,
      text: "原文",
      needsRewrite: true,
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}, {}] }) },
      rewriteReason: { scenes: candidates.map((candidate) => ({ id: candidate.id })) },
    }],
  });
  const generationCounts = new Map();
  let planCalls = 0;
  let allocationCalls = 0;
  let publishCalls = 0;
  let failWindowB = true;
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [summaryRun] };
    if (url === `/api/summary-runs/${runId}/scene-candidates`) return { candidates };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: { scenes: candidates, categoryRules: [] } };
    if (url === "/api/rewrite/plan" && method === "POST") {
      planCalls += 1;
      return { plan: { planId: "plan-model-template-resume", targetDelta: 800, totalTargetDelta: 800, skipped: false, windows: ["a", "b"].map((suffix) => ({ windowId: `window-${suffix}`, targetDelta: 400, startByte: 0, endByte: 5, expectedOriginalHash: "source-hash", originalText: "原文" })) } };
    }
    if (url === "/api/rewrite/allocate" && method === "POST") {
      allocationCalls += 1;
      return { groups: ["a", "b"].map((suffix) => ({ windowIds: [`window-${suffix}`], budgets: [{ windowId: `window-${suffix}`, targetDelta: 400 }] })) };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const windowId = body.plan.windows[0].windowId;
      generationCounts.set(windowId, (generationCounts.get(windowId) ?? 0) + 1);
      if (windowId === "window-b" && failWindowB) throw new Error("502 Bad Gateway");
      return { replacements: [{ windowId, replacement: `改写-${windowId}` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      publishCalls += 1;
      return { result: { quality: [{ chapterId: "chapter-model-template-resume", evaluation: { status: "passed", actualDelta: 800 } }] } };
    }
    throw new Error(`unexpected model/template resume request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage() {} } }),
  });
  try {
    const first = await bridge.invoke("start_rewrite_stage", { projectId });
    assert.equal(first.success, true);
    assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 1 });
    assert.equal(planCalls, 1);
    assert.equal(allocationCalls, 1);
    assert.equal(publishCalls, 0);

    snapshot = { ...snapshot, rewriteModelId: "model-b", rewriteTemplateId: "template-b", rewriteTemplateRevision: 2 };
    failWindowB = false;
    const retry = await bridge.invoke("retry_failed", { projectId, chapterIds: ["chapter-model-template-resume"], rewriteOnly: true });
    assert.equal(retry.success, true);
    assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 2 }, "only the failed scene may use the new model/template");
    assert.equal(planCalls, 1, "a model/template switch must reuse the source-bound plan");
    assert.equal(allocationCalls, 1, "a model/template switch must reuse the source-bound allocation");
    assert.equal(publishCalls, 1);
  } finally {
    globalThis.window = previousWindow;
  }
});

test("semi-automatic Start reuses durable allocation and scenes after a settings switch", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  const values = new Map();
  globalThis.window = {
    location: { origin: "http://renovel.test" },
    localStorage: {
      getItem(key) { return values.has(key) ? values.get(key) : null; },
      setItem(key, value) { values.set(key, String(value)); },
      removeItem(key) { values.delete(key); },
    },
  };
  const projectId = "project-semi-durable-settings-resume";
  const runId = "run-semi-durable-settings-resume";
  const sceneA = {
    id: "scene-a",
    chapterId: "chapter-semi-durable-settings-resume",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p-a", endParagraphId: "p-a", startQuote: "原文", endQuote: "原文" },
  };
  const sceneB = {
    id: "scene-b",
    chapterId: "chapter-semi-durable-settings-resume",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: "p-b", endParagraphId: "p-b", startQuote: "原文", endQuote: "原文" },
  };
  const initialCandidates = [sceneA, sceneB];
  const reorderedCandidates = [
    { ...sceneB, source: { endQuote: "切换后的原文证据", startQuote: "切换后的原文证据", endParagraphId: "p-b", startParagraphId: "p-b", categoryId: "literary_scene" } },
    { ...sceneA, source: { endQuote: "切换后的原文证据", startQuote: "切换后的原文证据", endParagraphId: "p-a", startParagraphId: "p-a", categoryId: "literary_scene" } },
  ];
  const summaryRun = { id: runId, status: "completed", sourceId: "source-semi-durable-settings-resume", sourceRevision: 1, splitRevision: 1 };
  let snapshot = {
    id: "snapshot-semi-durable-settings-resume",
    mode: "semi_automatic",
    processingMode: "semi_automatic",
    targetCharacters: 800,
    rewriteModelId: "model-a",
    rewriteTemplateId: "template-a",
    rewriteTemplateRevision: 1,
    configJson: JSON.stringify({ autoRetryCount: 0, rewriteModelConfig: { retryDelaySeconds: 0 } }),
  };
  let reordered = false;
  const workspace = () => ({
    project: { id: projectId, name: "半自动持久恢复", status: "pending", currentStage: 4 },
    snapshot,
    source: reordered
      ? { hash: "source-hash", revision: 1, id: "source-semi-durable-settings-resume" }
      : { id: "source-semi-durable-settings-resume", revision: 1, hash: "source-hash" },
    split: reordered
      ? { revision: 1, id: "split-semi-durable-settings-resume" }
      : { id: "split-semi-durable-settings-resume", revision: 1 },
    summaryRun,
    workbenchCheckpoint: {
      sourceId: "source-semi-durable-settings-resume",
      sourceRevision: 1,
      splitRevision: 1,
      stage: 4,
    },
    chapters: [{
      id: "chapter-semi-durable-settings-resume",
      title: "半自动持久恢复章节",
      order: 0,
      text: "原文",
      needsRewrite: true,
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}, {}] }) },
      rewriteReason: { scenes: initialCandidates.map((candidate) => ({ id: candidate.id })) },
    }],
  });
  const serverCheckpoints = [];
  let checkpointReads = 0;
  const generationCounts = new Map();
  let allocationCalls = 0;
  let planCalls = 0;
  let publishCalls = 0;
  let failWindowB = true;
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url.startsWith("/api/rewrite/checkpoints") && method === "GET") {
      checkpointReads += 1;
      return { checkpoints: checkpointReads === 1 ? [] : serverCheckpoints };
    }
    if (url === "/api/rewrite/checkpoints" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      serverCheckpoints.push(body);
      return { checkpoint: body };
    }
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace();
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [summaryRun] };
    if (url === `/api/summary-runs/${runId}/scene-candidates`) return { candidates: reordered ? reorderedCandidates : initialCandidates };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
      return { set: { scenes: reordered ? reorderedCandidates : initialCandidates, categoryRules: [] } };
    }
    if (url === "/api/rewrite/plan" && method === "POST") {
      planCalls += 1;
      return { plan: { planId: "plan-semi-durable-settings-resume", targetDelta: 800, totalTargetDelta: 800, skipped: false, windows: ["a", "b"].map((suffix) => ({ windowId: `window-${suffix}`, targetDelta: 400, startByte: 0, endByte: 5, expectedOriginalHash: "source-hash", originalText: "原文" })) } };
    }
    if (url === "/api/rewrite/allocate" && method === "POST") {
      allocationCalls += 1;
      return { groups: ["a", "b"].map((suffix) => ({ windowIds: [`window-${suffix}`], budgets: [{ windowId: `window-${suffix}`, targetDelta: 400 }] })) };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const windowId = body.plan.windows[0].windowId;
      generationCounts.set(windowId, (generationCounts.get(windowId) ?? 0) + 1);
      if (windowId === "window-b" && failWindowB) throw new Error("502 Bad Gateway");
      return { replacements: [{ windowId, replacement: `改写-${windowId}` }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      publishCalls += 1;
      return { result: { quality: [{ chapterId: "chapter-semi-durable-settings-resume", evaluation: { status: "passed", actualDelta: 800 } }] } };
    }
    throw new Error(`unexpected semi durable resume request: ${method} ${url}`);
  };
  try {
    const firstBridge = createWorkbenchBridge({ requestJson, authFetch: async () => { throw new Error("authFetch is not part of this test"); }, iframe: () => ({ contentWindow: { postMessage() {} } }) });
    const first = await firstBridge.invoke("start_rewrite_stage", { projectId });
    assert.equal(first.success, true);
    assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 1 });
    assert.equal(allocationCalls, 1);
    assert.equal(publishCalls, 0);
    assert.ok(serverCheckpoints.some((checkpoint) => checkpoint.kind === "allocation" && checkpoint.status === "succeeded"));
    assert.ok(serverCheckpoints.some((checkpoint) => checkpoint.kind === "scene" && checkpoint.windowId === "window-a" && checkpoint.status === "succeeded"));

    // Settings are changed in the project dialog and the WebView bridge is
    // recreated. The next workspace deliberately changes object and scene
    // ordering to model the desktop/Android DTO differences seen in resume.
    snapshot = { ...snapshot, rewriteModelId: "model-b", rewriteTemplateId: "template-b", rewriteTemplateRevision: 2 };
    reordered = true;
    failWindowB = false;
    values.clear();
    const resumedBridge = createWorkbenchBridge({ requestJson, authFetch: async () => { throw new Error("authFetch is not part of this test"); }, iframe: () => ({ contentWindow: { postMessage() {} } }) });
    const resumed = await resumedBridge.invoke("start_pipeline", { request: { projectId } });
    assert.equal(resumed.success, true);
    assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 2 }, "Start must regenerate only the unfinished scene");
    assert.equal(planCalls, 2, "a cold bridge may rebuild the deterministic source plan");
    assert.equal(allocationCalls, 1, "a model/template switch must reuse durable word allocation");
    assert.equal(publishCalls, 1);
  } finally {
    globalThis.window = previousWindow;
  }
});

test("rewrite checkpoint records per-scene generation context and independent retry counts", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  const values = new Map();
  globalThis.window = {
    location: { origin: "http://renovel.test" },
    localStorage: {
      getItem(key) { return values.has(key) ? values.get(key) : null; },
      setItem(key, value) { values.set(key, String(value)); },
      removeItem(key) { values.delete(key); },
    },
  };
  const projectId = "project-scene-checkpoint-metadata";
  const runId = "run-scene-checkpoint-metadata";
  const candidates = ["a", "b"].map((suffix) => ({
    id: `scene-${suffix}`,
    chapterId: "chapter-scene-checkpoint-metadata",
    reviewRequired: false,
    source: { categoryId: "literary_scene", startParagraphId: `p-${suffix}`, endParagraphId: `p-${suffix}`, startQuote: "原文", endQuote: "原文" },
  }));
  const summaryRun = { id: runId, status: "completed", sourceId: "source-scene-checkpoint-metadata", sourceRevision: 1, splitRevision: 1 };
  const snapshot = {
    id: "snapshot-scene-checkpoint-metadata",
    mode: "semi_automatic",
    processingMode: "semi_automatic",
    targetCharacters: 900,
    rewriteModelId: "model-checkpoint",
    rewriteTemplateId: "template-checkpoint",
    rewriteTemplateRevision: 7,
    configJson: JSON.stringify({ autoRetryCount: 0, rewriteModelConfig: { retryDelaySeconds: 0 } }),
  };
  const workspace = {
    project: { id: projectId, name: "场景 checkpoint 元数据", status: "pending", currentStage: 4 },
    snapshot,
    source: { id: "source-scene-checkpoint-metadata", revision: 1, hash: "source-hash" },
    split: { id: "split-scene-checkpoint-metadata", revision: 1 },
    summaryRun,
    chapters: [{
      id: "chapter-scene-checkpoint-metadata",
      title: "场景 checkpoint 章节",
      order: 0,
      text: "原文",
      needsRewrite: true,
      summary: { summaryStatus: "succeeded", identificationStatus: "succeeded", summaryJson: JSON.stringify({ plot: "已总结" }), identificationJson: JSON.stringify({ scenes: [{}, {}] }) },
      rewriteReason: { scenes: candidates.map((candidate) => ({ id: candidate.id })) },
    }],
  };
  const serverCheckpoints = [];
  let checkpointReads = 0;
  let planCalls = 0;
  let allocationCalls = 0;
  let publishCalls = 0;
  let failWindowB = true;
  const generationCounts = new Map();
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url.startsWith("/api/rewrite/checkpoints") && method === "GET") {
      checkpointReads += 1;
      return { checkpoints: checkpointReads === 1 ? [] : serverCheckpoints };
    }
    if (url === "/api/rewrite/checkpoints" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      serverCheckpoints.push(body);
      return { checkpoint: body };
    }
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace;
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [summaryRun] };
    if (url === `/api/summary-runs/${runId}/scene-candidates`) return { candidates };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) return { set: { scenes: candidates, categoryRules: [] } };
    if (url === "/api/rewrite/plan" && method === "POST") {
      planCalls += 1;
      return { plan: { planId: "plan-scene-checkpoint-metadata", targetDelta: 900, totalTargetDelta: 900, skipped: false, windows: ["a", "b"].map((suffix) => ({ windowId: `window-${suffix}`, targetDelta: 450, startByte: 0, endByte: 5, expectedOriginalHash: "source-hash", originalText: "原文" })) } };
    }
    if (url === "/api/rewrite/allocate" && method === "POST") {
      allocationCalls += 1;
      return { groups: ["a", "b"].map((suffix) => ({ windowIds: [`window-${suffix}`], budgets: [{ windowId: `window-${suffix}`, targetDelta: 450 }] })) };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      const windowId = body.plan.windows[0].windowId;
      generationCounts.set(windowId, (generationCounts.get(windowId) ?? 0) + 1);
      if (windowId === "window-b" && failWindowB) {
        failWindowB = false;
        throw new Error("502 Bad Gateway");
      }
      return { replacements: [{ windowId, replacement: "成功片段" }] };
    }
    if (url === "/api/rewrite/publish" && method === "POST") {
      publishCalls += 1;
      return { result: { quality: [{ chapterId: "chapter-scene-checkpoint-metadata", evaluation: { status: "passed", actualDelta: 900 } }] } };
    }
    throw new Error(`unexpected checkpoint metadata request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage() {} } }),
  });
  try {
    const result = await bridge.invoke("start_rewrite_stage", { projectId });
    assert.equal(result.success, true);
    const raw = values.get(`renovel.rewrite-resume.v1.${projectId}`);
    assert.ok(raw, "a failed chapter must leave a durable resume record");
    const parsed = JSON.parse(raw);
    const attempt = parsed.attempts.find((item) => item.chapterId === "chapter-scene-checkpoint-metadata");
    assert.equal(parsed.version, 2);
    assert.ok(attempt.sceneGenerationContexts.some(([windowId]) => windowId === "window-a"), "successful scenes keep their generation context");
    assert.equal(attempt.sceneGenerationContexts.some(([windowId]) => windowId === "window-b"), false, "failed scenes do not create a successful product checkpoint");
    assert.deepEqual(attempt.retryCounts, [["scene:window-b", 1]], "each failed scene owns an independent retry counter");
    assert.ok(serverCheckpoints.some((checkpoint) => checkpoint.kind === "allocation" && checkpoint.status === "succeeded"));
    assert.ok(serverCheckpoints.some((checkpoint) => checkpoint.kind === "scene" && checkpoint.windowId === "window-a" && checkpoint.status === "succeeded"));
    assert.ok(serverCheckpoints.some((checkpoint) => checkpoint.kind === "scene" && checkpoint.windowId === "window-b" && checkpoint.status === "failed"));

    values.clear();
    const reloadedBridge = createWorkbenchBridge({
      requestJson,
      authFetch: async () => { throw new Error("authFetch is not part of this test"); },
      iframe: () => ({ contentWindow: { postMessage() {} } }),
    });
    const resumed = await reloadedBridge.invoke("retry_failed", {
      projectId,
      chapterIds: ["chapter-scene-checkpoint-metadata"],
      rewriteOnly: true,
    });
    assert.equal(resumed.success, true);
    assert.equal(planCalls, 2, "a cold resume replans the structure when only the durable scene checkpoint is available");
    assert.equal(allocationCalls, 1, "a cold resume reuses the durable allocation checkpoint");
    assert.deepEqual(Object.fromEntries(generationCounts), { "window-a": 1, "window-b": 2 }, "a cold resume regenerates only the failed scene");
    assert.equal(publishCalls, 1);
  } finally {
    globalThis.window = previousWindow;
  }
});

test("semi-automatic rewrite starts the first scene before planning a 960-chapter book", async () => {
  const { createWorkbenchBridge } = await loadBridgeModule();
  const previousWindow = globalThis.window;
  const values = new Map();
  globalThis.window = {
    location: { origin: "http://renovel.test" },
    localStorage: {
      getItem(key) { return values.has(key) ? values.get(key) : null; },
      setItem(key, value) { values.set(key, String(value)); },
      removeItem(key) { values.delete(key); },
    },
  };
  const projectId = "project-semi-960-start";
  const runId = "run-semi-960-start";
  const candidates = Array.from({ length: 960 }, (_, index) => ({
    id: `scene-${index}`,
    chapterId: `chapter-${index}`,
    reviewRequired: false,
    source: {
      categoryId: "literary_scene",
      startParagraphId: `p-${index}`,
      endParagraphId: `p-${index}`,
      startQuote: "原文",
      endQuote: "原文",
    },
  }));
  const summaryRun = { id: runId, status: "completed", sourceId: "source-semi-960-start", sourceRevision: 1, splitRevision: 1 };
  const workspace = {
    project: { id: projectId, name: "960章半自动启动验收", status: "pending", currentStage: 4 },
    snapshot: {
      id: "snapshot-semi-960-start",
      mode: "semi_automatic",
      processingMode: "semi_automatic",
      concurrency: 1,
      targetCharacters: 800,
      configJson: JSON.stringify({ autoRetryCount: 0, concurrency: 1, rewriteModelConfig: { retryDelaySeconds: 0 } }),
    },
    source: { id: "source-semi-960-start", revision: 1, hash: "source-hash" },
    split: { id: "split-semi-960-start", revision: 1, chapterCount: 960 },
    summaryRun,
    chapters: candidates.map((candidate, index) => ({
      id: candidate.chapterId,
      title: `第${index + 1}章`,
      order: index,
      text: "原文",
      needsRewrite: true,
      summary: {
        summaryStatus: "succeeded",
        identificationStatus: "succeeded",
        summaryJson: JSON.stringify({ plot: "已总结" }),
        identificationJson: JSON.stringify({ scenes: [{}] }),
      },
      rewriteReason: { scenes: [{ id: candidate.id }] },
    })),
  };
  let planCalls = 0;
  let generationCalls = 0;
  let signalForGeneration;
  let resolveGenerationStarted;
  const generationStarted = new Promise((resolve) => { resolveGenerationStarted = resolve; });
  const requestJson = async (url, init = {}) => {
    const method = init.method ?? "GET";
    if (url.includes("/execution/recover")) return { recovered: 0 };
    if (url === "/api/models") return { models: [] };
    if (url === `/api/projects/${projectId}/settings`) return { settings: settings() };
    if (url.startsWith(`/api/projects/${projectId}/workspace`)) return workspace;
    if (url === `/api/projects/${projectId}/summary-runs`) return { runs: [summaryRun] };
    if (url === `/api/summary-runs/${runId}/scene-candidates`) return { candidates };
    if (url === `/api/summary-runs/${runId}/approved-scenes` && (method === "GET" || method === "POST")) {
      return { set: { scenes: candidates, categoryRules: [] } };
    }
    if (url.startsWith("/api/rewrite/checkpoints") && method === "GET") return { checkpoints: [] };
    if (url === "/api/rewrite/checkpoints" && method === "POST") {
      const body = JSON.parse(init.body ?? "{}");
      return { checkpoint: body };
    }
    if (url === "/api/rewrite/plan" && method === "POST") {
      planCalls += 1;
      // Model the per-chapter local API cost without making the test depend on
      // the production display delay that caused the original freeze.
      await new Promise((resolve) => setTimeout(resolve, 1));
      const chapterId = JSON.parse(init.body ?? "{}").chapters?.[0]?.chapterId;
      return {
        plan: {
          planId: `plan-${chapterId}`,
          targetDelta: 800,
          totalTargetDelta: 800,
          skipped: false,
          windows: [{ windowId: `window-${chapterId}`, targetDelta: 800, startByte: 0, endByte: 5, expectedOriginalHash: "source-hash", originalText: "原文" }],
        },
      };
    }
    if (url === "/api/rewrite/generate" && method === "POST") {
      generationCalls += 1;
      signalForGeneration = init.signal;
      resolveGenerationStarted();
      return new Promise((resolve, reject) => {
        if (init.signal?.aborted) {
          reject(new DOMException("改写已停止", "AbortError"));
          return;
        }
        init.signal?.addEventListener("abort", () => reject(new DOMException("改写已停止", "AbortError")), { once: true });
        void resolve;
      });
    }
    if (url.startsWith("/api/rewrite/plans/") && url.endsWith("/cancel") && method === "POST") return { cancelled: true };
    throw new Error(`unexpected 960-chapter rewrite request: ${method} ${url}`);
  };
  const bridge = createWorkbenchBridge({
    requestJson,
    authFetch: async () => { throw new Error("authFetch is not part of this test"); },
    iframe: () => ({ contentWindow: { postMessage() {} } }),
  });
  const execution = bridge.invoke("start_rewrite_stage", { projectId });
  try {
    await Promise.race([
      generationStarted,
      new Promise((_, reject) => setTimeout(() => reject(new Error("first rewrite scene did not start promptly")), 500)),
    ]);
    assert.equal(generationCalls, 1);
    assert.ok(planCalls < 960, `the first scene must start before all plans are built; planCalls=${planCalls}`);
    assert.ok(signalForGeneration, "the provider request must be cancellable");
    const cancelled = await bridge.invoke("cancel_pipeline", { projectId });
    assert.equal(cancelled.success, true);
    await execution;
  } finally {
    if (generationCalls === 0) await bridge.invoke("cancel_pipeline", { projectId }).catch(() => undefined);
    await execution.catch(() => undefined);
    globalThis.window = previousWindow;
  }
});
