import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { runInNewContext } from "node:vm";
import { versionAssetReferences } from "../../../scripts/legacy-asset-cache-keys.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const read = (file) => readFile(path.join(root, file), "utf8");

test("legacy Workbench cache versions replace existing query values without duplication", () => {
  const asset = "Progress-DLX7DR-T.js";
  assert.equal(
    versionAssetReferences(`import("./${asset}?v=20261031-layout-category")`, asset, "2.3.7"),
    `import("./${asset}?v=2.3.7")`,
  );
  assert.equal(
    versionAssetReferences(`"assets/${asset}","${asset}?v=2.3.7"`, asset, "2.3.7"),
    `"assets/${asset}?v=2.3.7","${asset}?v=2.3.7"`,
  );
  const wizard = "Wizard-DMWAeO_F.js";
  assert.equal(
    versionAssetReferences(`"${wizard}?web-txt=revision-2"`, wizard, "2.3.8-web1"),
    `"${wizard}?web-txt=revision-2"`,
  );
  assert.equal(
    versionAssetReferences(`"${wizard}?v=2.3.7-web1"`, wizard, "2.3.8-web1"),
    `"${wizard}?v=2.3.8-web1"`,
  );
});

test("legacy Web iframe refreshes a stale host bridge before saving allocation mode", async () => {
  const frontend = await read("apps/ui/src/workbench-frontend.tsx");
  const webImport = await read("apps/ui/public/workbench/web-import.js");
  const workbenchIndex = await read("apps/ui/public/workbench/index.html");
  assert.match(frontend, /Object\.defineProperty\(bridgeRef\.current, "allocationModeBridgeVersion", \{ value: 1 \}\)/);
  assert.match(webImport, /hostBridge\.allocationModeBridgeVersion !== 1/);
  assert.match(webImport, /window\.parent\.location\.reload\(\)/);
  assert.match(webImport, /window\.parent\.sessionStorage\.getItem\(hostVersionRefreshKey\) !== "1"/);
  assert.match(workbenchIndex, /web-import\.js\?v=2\.3\.8-web1/);

  const run = (bridgeVersion, refreshAttempted, native = false) => {
    let reloads = 0;
    const values = new Map(refreshAttempted ? [["renovel-workbench-host-allocation-mode-v1", "1"]] : []);
    const parent = {
      __RENOVEL_WORKBENCH__: bridgeVersion === null ? undefined : { allocationModeBridgeVersion: bridgeVersion },
      __TAURI_INTERNALS__: native ? {} : undefined,
      location: { reload: () => { reloads += 1; } },
      sessionStorage: {
        getItem: key => values.get(key) ?? null,
        setItem: (key, value) => values.set(key, value),
        removeItem: key => values.delete(key),
      },
    };
    const appended = [];
    runInNewContext(webImport, {
      window: { parent },
      document: { createElement: () => ({ set type(value) {}, set textContent(value) { this.text = value; } }), head: { appendChild: value => appended.push(value) } },
      JSON,
    });
    return { reloads, appended: appended.length, values };
  };

  const staleHost = run(0, false);
  assert.equal(staleHost.reloads, 1);
  assert.equal(staleHost.appended, 0);
  assert.equal(staleHost.values.get("renovel-workbench-host-allocation-mode-v1"), "1");
  assert.deepEqual(run(1, false), { reloads: 0, appended: 1, values: new Map() });
  assert.equal(run(0, true).reloads, 0);
  assert.equal(run(0, false, true).reloads, 0);
});

test("mobile Web workbench follows the visual viewport below browser chrome", async () => {
  const frontend = await read("apps/ui/src/workbench-frontend.tsx");
  const hostStyles = await read("apps/ui/src/styles.css");
  const workbenchIndex = await read("apps/ui/public/workbench/index.html");
  assert.match(frontend, /isNativeRuntime\(\) && !isAndroidRuntime\(\)/);
  assert.match(frontend, /Math\.min\(window\.innerHeight, viewport\.height\)/);
  assert.match(frontend, /host\?\.style\.setProperty\("height"/);
  assert.match(frontend, /root\?\.style\.setProperty\("height"/);
  assert.match(hostStyles, /\.novel-workbench-frame[\s\S]*height: 100svh/);
  assert.match(workbenchIndex, /viewport-fit=cover/);
  assert.match(workbenchIndex, /interactive-widget=resizes-content/);
});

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

test("rewrite generation allocates multi-window chapters before parallel scene publication", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const workbench = await read("apps/ui/src/workbench.tsx");

  assert.match(bridge, /\/api\/rewrite\/allocate/);
  assert.match(workbench, /\/api\/rewrite\/allocate/);
  assert.match(bridge, /const sceneGroups[^=]*= allocationGroups\.flatMap/);
  assert.match(bridge, /const generationTasks = sceneGroups\.map\(async/);
  assert.match(bridge, /Promise\.allSettled\(generationTasks\)/);
  assert.match(bridge, /rewriteSceneResults/);
  assert.match(bridge, /status: "reused"/);
  assert.match(bridge, /场景改写失败/);
  assert.match(bridge, /const createPriorityModelRequest =/);
  assert.match(bridge, /const modelRequest = execution\.modelRequest \?\? createPriorityModelRequest/);
  assert.match(bridge, /modelRequest\(stage,/);
  assert.match(bridge, /modelRequest\(4,/);
  assert.match(bridge, /const compactActiveTaskLogs =/);
  assert.match(bridge, /const activeTaskLogKey =/);
  assert.match(bridge, /const key = activeTaskLogKey\(normalized\)/);
  assert.match(bridge, /taskName\.startsWith\("场景改写"\)/);
  assert.match(bridge, /candidate\.priority > selected\.priority/);
  assert.match(bridge, /rewriteTasks\.length === 0/);
  assert.match(bridge, /attempt\.binding/);
  assert.match(bridge, /command === "regenerate_rewrite"/);
  assert.match(bridge, /plan: childPlan/);
  assert.match(bridge, /duplicateWindowCount/);
  assert.match(bridge, /scenePlanId/);
  assert.match(bridge, /Scene generation is valid only after the chapter's word/);
  assert.match(bridge, /defaultRewriteAllocation\(childPlan, job\.windows\)/);
});

test("local rewrite planning bypasses the provider pool and fences stale published retries", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const planCall = bridge.indexOf('request<{ plan?: unknown }>("/api/rewrite/plan"');
  assert.ok(planCall >= 0, "the deterministic rewrite planner must remain an explicit local request");
  const planSetup = bridge.slice(Math.max(0, planCall - 1_200), planCall);
  assert.doesNotMatch(planSetup, /rewriteModelRequest\(/, "local planning must not consume a provider-pool slot");
  assert.match(bridge, /automaticRewriteIsPublished/);
  assert.match(bridge, /pendingChapters\?\.delete\(chapterId\)/);
  assert.match(bridge, /execution\.pendingChapters\?\.delete\(job\.chapterId\)/);
});

test("legacy stage rollback clears execution fences and can advance after a backward click", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  assert.match(bridge, /resetProjectExecutionState/);
  assert.match(bridge, /value\.cleanupAfter === true/);
  assert.match(bridge, /summary-runs\/\$\{encodeURIComponent\(runId\)\}\/stop/);
  assert.match(progress, /a\.value<=Ee\.value&&\(await E\.gotoStage/);
  assert.match(bridge, /let rewriteReady = await executeRewrite\(projectId, requestedIds\.size \? requestedIds : undefined, \{/);
  assert.match(bridge, /const nextStage = recoveryStage \?\? 4/);
  assert.match(bridge, /if \(rewriteBatchTerminal\.get\(projectId\) === true \|\| workspaceRewriteIsReady\(workspace, skippedChapterIds\)\)/);
  assert.match(bridge, /currentStage: 5/);
  assert.match(bridge, /explicit Continue action/);
  assert.match(bridge, /rewriteReady = rewriteBatchTerminal\.get\(projectId\) === true/);
  assert.match(bridge, /rewriteBatchTerminal\.set\(projectId, true\)/);
  assert.match(bridge, /return true;/);
  assert.match(bridge, /const USABLE_REWRITE_QUALITY = new Set/);
  assert.match(bridge, /status: rewriteTextAvailable \|\| text !== original \? "completed"/);
  assert.match(bridge, /qualityWarning: qualityShortfall/);
  // A rollback can leave the selected stage at 4 with a pending project even
  // though every chapter has a result. The legacy panel must expose Continue
  // in that state; a too-short result remains completed and keeps an optional
  // quality-repair affordance.
  assert.match(progress, /Rt=S\(\(\)=>a\.value===k\.REWRITE/);
  assert.match(progress, /M\.percentage===100&&M\.total>0/);
  assert.match(progress, /isQualityTooShort\(g\.value,fe\)/);
  assert.match(progress, /Wt=S\(\(\)=>a\.value===k\.REWRITE/);
  assert.match(progress, /!Wt\.value/);
  // The merge stage itself must expose a visible rollback action. Selecting
  // AI rewrite used to show the action only as an icon, while selecting merge
  // exposed no rollback control at all.
  assert.match(progress, /a\.value===k\.MERGE_BOOK&&V===k\.MERGE_BOOK/);
  assert.match(progress, /回退到AI改写/);
  assert.match(progress, /const M=a\.value===k\.MERGE_BOOK\?k\.REWRITE:a\.value/);
  // Continue calls update_project while refreshing the project DTO. That
  // response must retain the bridge-owned stage override, or stage 5 is
  // silently replaced by legacyProject's default stage 2 and rollback hides.
  assert.match(bridge, /return result\(\{ \.\.\.withProjectOverrides\(project\), customPrompts/);
  // Restarting from a previously reached merge checkpoint must pin stage 4
  // before the first refresh/provider request, not only after completion.
  assert.match(bridge, /case "start_rewrite_stage": \{[\s\S]*?projectStageOverrides\.set\(projectId, 4\);[\s\S]*?projectStatusOverrides\.set\(projectId, "running"\)/);
  // Automatic pause/resume keeps the durable rewrite stage and the already
  // admitted chapter order instead of rebuilding a fresh front-of-queue batch.
  assert.match(bridge, /initialAutomaticStage/);
  assert.match(bridge, /automaticRewriteQueueOrder/);
  assert.match(bridge, /persistAutomaticRewriteQueueOrder/);
});

test("legacy identification stage waits for the explicit Continue action", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const pipeline = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  assert.match(bridge, /data\.mode \?\? data\.defaultMode/);
  assert.match(bridge, /normalizeProcessingMode/);
  assert.match(bridge, /ensureSemiAutomaticIdentification/);
  assert.match(bridge, /continueToIdentification/);
  assert.match(pipeline, /async start\(t,e,s\)/);
  assert.match(pipeline, /request:\{projectId:t,\.\.\.s\}/);
  assert.match(progress, /continueToIdentification:!0/);
  assert.match(progress, /pendingCount=ae\.filter/);
  assert.doesNotMatch(progress, /RENOVEL semi-automatic identification stage entry/);
  assert.doesNotMatch(progress, /a\.value===k\.IDENTIFY&&g\.value\?\.defaultMode==="semi-auto"[\s\S]*?void N\(\)/);
  assert.doesNotMatch(progress, /o\.value&&d\.value&&!c\.showStopButton\?/);
  assert.match(progress, /Boolean\(0\)\?/);
  assert.match(progress, /M===k\.IDENTIFY&&g\.value\?\.defaultMode==="semi-auto"\)\{a\.value=k\.IDENTIFY,j\.value=!0;await E\.start\(l\.value,"semi-auto",\{continueToIdentification:!0\}\)/);
  assert.doesNotMatch(progress, /M===k\.IDENTIFY&&g\.value\?\.defaultMode==="semi-auto"\)\{await E\.gotoStage/);
  assert.match(progress, /pending\.value>0&&i\.value===0\?"继续处理未完成章节":"重试失败章节"/);
});

test("automatic paused workspaces keep identification and rewrite navigation available", async () => {
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const pipeline = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const patcher = await read("scripts/patch-legacy-progress.mjs");
  assert.match(progress, /h\.project\?\.defaultMode==="auto"&&a\.value!==Y\.RUNNING&&s\.value>=k\.SUMMARIZE&&u\.stage<k\.MERGE_BOOK/);
  assert.match(progress, /n=S\(\(\)=>r\.isManualMode\|\|r\.selectedStage===k\.REWRITE\|\|r\.currentStage===k\.REWRITE\)/);
  // Live processing rows remain visible; only the static stage failure list is removed.
  assert.match(progress, /data-renovel-active-task-logs|class:"active-task-logs"/);
  assert.doesNotMatch(progress, /class:"failure-list"/);
  assert.match(pipeline, /a\.currentStage!==4/);
  assert.match(pipeline, /a\.taskId\|\|a\.windowId\|\|a\.sceneIndex/);
  assert.match(patcher, /automatic paused stages remain navigable/);
  assert.match(patcher, /rewrite action follows selected stage/);
});

test("summary retry classifies localized gateway and transport failures as transient", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.ok(bridge.includes("http\\s+5\\d{2}\\b"));
  assert.match(bridge, /上游网关超时/);
  assert.match(bridge, /提供商连接失败/);
  assert.match(bridge, /请求连接中断/);
  assert.match(bridge, /响应体读取失败/);
  assert.match(bridge, /连接建立失败/);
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
  assert.match(bridge, /mapped === "completed"\s+&& payloadAvailable !== true\s+&& !hasStructuredPayload/);
  // The workbench bundle uses `error`, not the server's `failed` label.
  assert.match(bridge, /SUMMARY_FAILURE_STATUSES/);
  assert.match(bridge, /return "error";/);
  assert.match(bridge, /const nextStage = await runSummary\(projectId, "summary", new Map\(\), useCurrentSummaryModel\)/);
  assert.match(bridge, /summaryProgressError\(latestProgress, phase\)/);
  assert.match(bridge, /code: stage === 2 \? "SUMMARY_INCOMPLETE" : "IDENTIFICATION_INCOMPLETE"/);
});

test("summary and identification failures expose chapter details and distinct events", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const pipeline = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  assert.match(bridge, /failedChapterIds/);
  assert.match(bridge, /failureDetails/);
  assert.match(bridge, /stageName: stage === 2 \? "内容总结" : "场景识别"/);
  assert.match(bridge, /operation: "summary"/);
  assert.match(bridge, /operation: "identification"/);
  assert.match(bridge, /chapterIds: progressError\?\.chapterIds/);
  assert.match(bridge, /summaryExecutions/);
  assert.match(bridge, /cancelRequested/);
  assert.match(bridge, /locked for summary/);
  assert.match(bridge, /stopActiveSummaryRun/);
  assert.match(bridge, /case "skip_summary_failures"/);
  assert.match(bridge, /summarySkipChapterIds/);
  assert.match(bridge, /summary_failed_keep_original/);
  assert.match(progress, /失败章节/);
  assert.match(progress, /skip_summary_failures/);
  assert.match(progress, /跳过失败章节/);
  assert.match(progress, /SUMMARY_INCOMPLETE/);
  assert.match(pipeline, /Promise\.race/);
  assert.match(pipeline, /stageName:e\.payload\.stageName/);
});

test("legacy summary recovery stays stage-aware after a cold restart", async () => {
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const patchScript = await read("scripts/patch-legacy-progress.mjs");

  // The shared side panel must derive its failure list from the selected
  // stage. A stage-3 selection must not filter a stage-2-only list and render
  // an empty recovery section after the project is rehydrated.
  assert.match(progress, /activeStage=S\(\(\)=>identifyView\.value\?k\.IDENTIFY:k\.SUMMARIZE\)/);
  assert.match(progress, /visibleFailures=S\(\(\)=>v\.value\)/);
  assert.match(progress, /stageStatus\?\.\[activeStage\.value\]\?\.status===x\.ERROR/);
  assert.doesNotMatch(progress, /class:"failure-list"/);
  assert.match(patchScript, /summaryFailureMarker/);

  // Detail retry actions use the stage-specific status, command payload, and
  // wording for both summary and scene identification recovery.
  assert.match(progress, /identificationOnly:identifyView\.value/);
  assert.match(progress, /identifyView\.value\?"场景识别失败":"总结失败"/);
  assert.match(progress, /identifyView\.value\?" 修复场景定位 ":" 修复章节总结 "/);
  assert.match(progress, /z\.success\(identifyView\.value\?"场景识别任务已提交":"总结任务已提交"\)/);
  assert.match(progress, /重试识别失败章节/);
  assert.match(progress, /skip=async\(\)=>\{if\(!r\.currentProject\?\.id\|\|f\.value\.length===0\)return/);
  assert.match(progress, /chapterIds:f\.value\.map\(s=>s\.id\)/);
  assert.match(progress, /f\.value\.length>0\?\(p\(\),w\("div",\{key:5,class:"action-section"/);

  // The checked-in bundle is generated by this patch script, so keep the
  // migration contract close to the artifact it produces.
  assert.match(patchScript, /activeStage=S\(\(\)=>identifyView\.value\?k\.IDENTIFY:k\.SUMMARIZE\)/);
  assert.match(patchScript, /identificationOnly:!0/);
  assert.match(patchScript, /visibleFailures\.value\.length>0/);
});

test("native workbench hydrates saved credentials before legacy model calls", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /loadNativeCredential/);
  assert.match(bridge, /const hydrateNativeModelCredentials = async/);
  assert.match(bridge, /mode: "hydrate"/);
  assert.match(bridge, /const loadModelCatalog = async/);
  assert.match(bridge, /await hydrateNativeModelCredentials\(models\)/);
  assert.match(bridge, /const models = await loadModelCatalog\(\)/);
});

test("Android bridge commands use the Tauri plugin namespace", async () => {
  const native = await read("apps/ui/src/native.ts");
  assert.match(native, /plugin:renovel-mobile-bridge\\|\$\{command\}/);
  assert.match(native, /isAndroidRuntime\(\) && command\.startsWith\("mobile_"\)/);
  assert.match(native, /apiBasePromise = null/);
});

test("Android bridge capability uses the plugin default permission set", async () => {
  const permissions = await read("apps/native/tauri-plugin-android-bridge/permissions/default.toml");
  assert.match(permissions, /^\[default\]/m);
  assert.match(permissions, /allow-mobile-open-document/);
  assert.match(permissions, /allow-mobile-set-credential/);
  assert.doesNotMatch(permissions, /commands\.allow/);
});

test("legacy model add creates independent rows and edits only the selected UUID", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const requestedModelId = stringValue\(data\.model, ""\)\.trim\(\)/);
  assert.match(bridge, /const requestedDisplayName = stringValue\(data\.name, requestedModelId \|\| "模型"\)\.trim\(\)/);
  assert.match(bridge, /modelId \? `\/api\/models\/\$\{encodeURIComponent\(modelId\)\}` : "\/api\/models"/);
  assert.match(bridge, /method: modelId \? "PUT" : "POST"/);
  assert.doesNotMatch(bridge, /stringValue\(model\.provider\)\.trim\(\)\.toLowerCase\(\) === provider\.toLowerCase\(\)/);
  assert.doesNotMatch(bridge, /stringValue\(model\.modelId \?\? model\.model_id\)\.trim\(\) === requestedModelId/);
});

test("legacy template import validates the virtual file and refreshes a returned template", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /value\.filePath \?\? value\.path/);
  assert.match(bridge, /模板文件为空/);
  assert.match(bridge, /new TextDecoder\("utf-8", \{ fatal: true \}\)/);
  assert.match(bridge, /模板文件不是有效 JSON 对象/);
  assert.match(bridge, /模板导入成功但服务端没有返回模板 ID/);
  assert.match(bridge, /PROMPT_TEMPLATE_IMPORT_SKIPPED/);
  assert.match(bridge, /templates\.set\(template\.id, template\)/);
  assert.match(bridge, /if \(isAndroidRuntime\(\)\) \{/);
  assert.match(bridge, /Android's Tauri ActivityCallback/);
  assert.match(bridge, /browserSelect\(\);/);
  const native = await read("apps/ui/src/native.ts");
  assert.match(native, /if \(isAndroidRuntime\(\)\) \{/);
  assert.match(native, /input\.type = "file"/);
  assert.match(native, /用户取消选择文件/);
});

test("model discovery honors the unsaved key before any saved same-endpoint model", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /function hasInlineApiKey/);
  assert.match(bridge, /const sameConnection = hasInlineApiKey\(config\)\s*\?\s*undefined/);
  assert.match(bridge, /const savedModels = hasInlineApiKey\(config\)\s*\?\s*\[\]/);
  assert.match(bridge, /credentialRef: stringValue\(config\.credentialRef\)/);
  assert.match(bridge, /const credentialMatches = !selectedCredentialRef/);
  assert.match(bridge, /candidates\.length === 1 \? candidates\[0\] : undefined/);
});

test("project settings save binds the selected model and refreshes the durable workspace", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const writeProjectSettings = async|async function writeProjectSettings/);
  assert.match(bridge, /ai\.modelId = rewriteModelId/);
  assert.match(bridge, /ai\.summaryModelId = patch\.summaryModelId/);
  assert.match(bridge, /rewriteModelId: stringValue\(data\.rewriteModelId\)/);
  assert.match(bridge, /strategy\.targetCharacters = patch\.targetCharacters/);
  assert.match(bridge, /strategy\.concurrency = patch\.concurrency/);
  assert.match(bridge, /modelId: stringValue\(data\.modelId\)\.trim\(\) \|\| undefined/);
  assert.match(bridge, /const refreshed: Record<string, unknown> = await options\.requestJson<Record<string, unknown>>/);
  assert.match(bridge, /const project = legacyProject\(record\(refreshed\.project\), record\(refreshed\.snapshot\)/);
});

test("project hydration shows the effective snapshot model after a settings switch", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const effectiveModelId = stringValue\(frozenSnapshot\.modelId \?\? frozenSnapshot\.model_id/);
  assert.match(bridge, /modelId: effectiveModelId/);
  assert.match(bridge, /settings dialog aligned with the model used by the next run/);
});

test("project creation and settings expose independent summary and rewrite model roles", async () => {
  const app = await read("apps/ui/src/App.tsx");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const legacyBridge = await read("apps/ui/public/workbench/bridge.js");
  const settings = await read("crates/application/src/settings.rs");
  assert.match(app, /总结模型/);
  assert.match(app, /改写模型/);
  assert.match(app, /summaryModelId/);
  assert.match(app, /rewriteModelId/);
  assert.match(bridge, /modelId, summaryModelId, rewriteModelId,/);
  assert.match(bridge, /const rewriteModelId = stringValue\(data\.rewriteModelId\)/);
  assert.match(bridge, /imageModelId/);
  assert.match(bridge, /\/api\/rewrite\/allocate/);
  assert.match(bridge, /case "get_project_settings"/);
  assert.match(bridge, /preserveExplicitRolesOnLegacyModel/);
  assert.match(bridge, /hasExplicitRoleUpdate/);
  assert.match(legacyBridge, /renovel-summary-model/);
  assert.match(legacyBridge, /renovel-rewrite-model/);
  assert.match(legacyBridge, /get_project_settings/);
  assert.match(legacyBridge, /patch\.summaryModelId = summaryValue/);
  assert.match(legacyBridge, /patch\.rewriteModelId = rewriteValue/);
  assert.match(legacyBridge, /\[0-9a-f\]\{8\}-\[0-9a-f\]\{4\}/i);
  assert.match(legacyBridge, /location\.pathname/);
  assert.match(legacyBridge, /resolveRoleProjectId/);
  assert.match(legacyBridge, /list_projects/);
  assert.match(app, /总结模板/);
  assert.match(app, /改写模板/);
  assert.match(app, /summaryTemplateId/);
  assert.match(app, /rewriteTemplateId/);
  assert.match(bridge, /summaryTemplateDocument/);
  assert.match(bridge, /rewriteTemplateDocument/);
  assert.match(bridge, /summaryTemplateRevision/);
  assert.match(bridge, /rewriteTemplateRevision/);
  assert.match(legacyBridge, /renovel-summary-template/);
  assert.match(legacyBridge, /renovel-rewrite-template/);
  assert.match(legacyBridge, /默认模板/);
  assert.match(legacyBridge, /生图提示词默认模板/);
  assert.match(legacyBridge, /renovel-illustration-prompt-template/);
  assert.match(legacyBridge, /默认模型（供应商独立配置）/);
  assert.match(legacyBridge, /提示词默认模型 \/ 供应商/);
  assert.match(legacyBridge, /默认生图模型 \/ 供应商/);
  assert.match(legacyBridge, /renovel-image-model/);
  assert.match(legacyBridge, /imageModelId: String\(image\.select\.value \|\| ""\)/);
  assert.match(legacyBridge, /imageModelList/);
  assert.match(legacyBridge, /illustrationPromptModelId/);
  assert.match(legacyBridge, /get_global_defaults/);
  assert.match(legacyBridge, /save_global_defaults/);
  assert.match(legacyBridge, /roleScope/);
  assert.match(legacyBridge, /提示词策略/);
  assert.match(legacyBridge, /selectedTemplateRevision/);
  assert.match(legacyBridge, /data-revision/);
  assert.match(settings, /canonical_template_json/);
});

test("legacy wizard keeps role selections after the model step is unmounted", async () => {
  const legacyBridge = await read("apps/ui/public/workbench/bridge.js");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(legacyBridge, /var roleSelections = \{ summary: "", rewrite: "" \}/);
  assert.match(legacyBridge, /summary\.select\.addEventListener\("change"/);
  assert.match(legacyBridge, /rewrite\.select\.addEventListener\("change"/);
  assert.match(legacyBridge, /var summaryValue = summary && summary\.value \? String\(summary\.value\) : roleSelections\.summary/);
  assert.match(legacyBridge, /var rewriteValue = rewrite && rewrite\.value \? String\(rewrite\.value\) : roleSelections\.rewrite/);
  assert.match(legacyBridge, /patch\.summaryModelId = summaryValue/);
  assert.match(legacyBridge, /patch\.rewriteModelId = rewriteValue/);
  assert.match(legacyBridge, /patch\.roleModelsOnly = true/);
  assert.match(bridge, /const roleModelsOnly = data\.roleModelsOnly === true/);
});

test("quality-short published bodies stay completed and remain repairable", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const qualityShortfall = qualityStatus === "too_short"/);
  assert.match(bridge, /const needsRewrite = !summarySkipped && chapter\.rewriteKeptOriginal !== true && \(hasSummary/);
  assert.match(bridge, /\["passed", "too_short", "too_long", "no_scene_skipped"\]\.includes\(qualityStatus\)/);
  assert.match(bridge, /USABLE_REWRITE_QUALITY = new Set\(\["passed", "too_short"/);
  assert.match(bridge, /qualityStatus: qualityStatus \|\| null/);
  assert.match(bridge, /qualityConfigChanged/);
  assert.match(bridge, /measuredStatus/);
});

test("modern workbench shows the measured status beside a changed configuration marker", async () => {
  const source = await read("apps/ui/src/workbench.tsx");
  assert.match(source, /qualityConfigChanged\?/);
  assert.match(source, /配置已变化/);
  assert.match(source, /qualityConfigChangeReason/);
});

test("skipped summary failures remain original and are excluded from rewrite", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /function summarySkipChapterIdsFromSettings/);
  assert.match(bridge, /strategy\.summarySkipChapterIds/);
  assert.match(bridge, /summarySkipped/);
  assert.match(bridge, /ignored: true, skipReason: "summary_failed_keep_original"/);
  assert.match(bridge, /filter\(\(chapter\) => !skippedChapterIds\.has\(stringValue\(chapter\.id\)\)\)/);
  assert.match(bridge, /chapters\.every\(\(chapter\) => skippedChapterIds\.has\(stringValue\(chapter\.id\)\)/);
  assert.match(bridge, /stage: 4/);
});

test("summary retry stops the prior worker before per-chapter regeneration", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const settledStatus = await stopActiveSummaryRun\(projectId\)/);
  assert.match(bridge, /return invoke\("regenerate_summary", \{\s*projectId,\s*chapterIds: retryChapterIds,\s*identificationOnly,/s);
  assert.match(bridge, /message\.toLowerCase\(\)\.includes\("locked for summary"\)/);
  assert.match(bridge, /processSettled = true/);
  assert.match(bridge, /useCurrentModel: true/);
  assert.match(bridge, /const summaryRegenerationExecutions = new Map/);
  assert.match(bridge, /alreadyRunning: true/);
});

test("a newly created running summary run still dispatches its worker", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const start = bridge.indexOf("let processSettled = phaseReady && (phase !== \"all\" || terminalStatuses.has(runStatus))");
  const end = bridge.indexOf("type SummaryRefresh", start);
  assert.ok(start >= 0 && end > start);
  const processDispatch = bridge.slice(start, end);
  assert.match(processDispatch, /void options\.requestJson\(`\/api\/summary-runs\/\$\{encodeURIComponent\(stringValue\(run\.id\)\)\}\/process`/);
  assert.doesNotMatch(processDispatch, /requestWithTransientRetry/);
  assert.doesNotMatch(processDispatch, /const activeRun = \["running", "processing"\]/);
});

test("terminal summary failures publish a pending progress frame", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /terminal progress\/stage event/);
  assert.match(bridge, /activeChapterTitles: \[\]/);
  assert.match(bridge, /completedChapterCount: stage === 2 \? latestProgress\.summaryCompleted : latestProgress\.identificationCompleted/);
  assert.match(bridge, /status: "pending", currentStage: stage/);
});

test("summary retries publish the active chapter and clear it in finally", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const retryChapterTitles = new Map<string, string>\(\)/);
  assert.match(bridge, /chapterTitle: `\$\{phase === "identification" \? "正在重试识别" : "正在重试总结"\}：\$\{chapterTitle\}`/);
  assert.match(bridge, /activeChapterTitles: \[chapterTitle\]/);
  assert.match(bridge, /activeChapterTitles: \[\]/);
  assert.match(bridge, /projectStageOverrides\.set\(projectId, nextStage\)/);
});

test("automatic processing keeps separate chapter task logs internally and renders live rows", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const pipeline = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const patchScript = await read("scripts/patch-legacy-progress.mjs");
  assert.match(bridge, /type ActiveTaskLog =/);
  assert.match(bridge, /activeTaskLog\(4, chapterId/);
  assert.match(bridge, /activeTaskLogs: logs/);
  assert.match(bridge, /status: "completed"[\s\S]*?clearRewriteTaskLogs\(job\.chapterId\)/);
  assert.match(bridge, /等待重试：/);
  assert.match(bridge, /automaticExecutions\.get\(projectId\)\?\.activeSummaryTaskLogs/);
  assert.match(bridge, /activeTaskLogs,/);
  assert.match(pipeline, /activeTaskLogsByProject/);
  assert.match(pipeline, /setProjectActiveTaskLogs/);
  assert.match(progress, /data-renovel-active-task-logs|class:"active-task-logs"/);
  assert.doesNotMatch(progress, /class:"failure-list"/);
  assert.match(progress, /刷新改写章节详情失败/);
  assert.doesNotMatch(patchScript, /compiledActiveTaskLogRender|active processing tasks/);
  assert.match(patchScript, /patched\.includes\(patch\.replacement\)/);
});

test("active task logs stay project-scoped and are cleared when that project stops", async () => {
  const source = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const listeners = new Map();
  const context = {
    u: (_name, definition) => definition,
    r: async (event, callback) => { listeners.set(event, callback); return () => undefined; },
    l: async () => ({ success: true }),
    n: { EXTRACT_BOOK: 1 },
    p: { RUNNING: "running", PENDING: "pending" },
    i: { RUNNING: "running" },
    o: () => ({ updateProjectStatus: () => undefined }),
    Date,
    Set,
    console,
  };
  const definition = runInNewContext(
    `${source.replace(/^import.*?;import.*?;/, "").replace(/export\{g as usePipelineStore\};/, "")}\ng;`,
    context,
  );
  const store = { ...definition.state(), ...definition.actions };
  await store.initEventListeners();
  const summaryTask = { stage: 2, operation: "summary", chapterId: "chapter-1", chapterTitle: "第一章", label: "内容总结：第一章" };
  const rewriteTask = { stage: 4, operation: "rewrite", chapterId: "chapter-1", chapterTitle: "第一章", label: "AI改写：第一章" };
  listeners.get("pipeline-progress")({ payload: { projectId: "project-a", status: "running", activeTaskLogs: [summaryTask] } });
  listeners.get("pipeline-progress")({ payload: { projectId: "project-b", status: "running", activeTaskLogs: [rewriteTask] } });
  assert.equal(store.activeTaskLogsByProject["project-a"][0].operation, "summary");
  assert.equal(store.activeTaskLogsByProject["project-b"][0].operation, "rewrite");
  listeners.get("pipeline-cancelled")({ payload: { projectId: "project-a" } });
  assert.equal(store.activeTaskLogsByProject["project-a"].length, 0);
  assert.equal(store.activeTaskLogsByProject["project-b"].length, 1);
});

test("active task store deduplicates repeated chapter rows by operation", async () => {
  const source = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const listeners = new Map();
  const context = {
    u: (_name, definition) => definition,
    r: async (event, callback) => { listeners.set(event, callback); return () => undefined; },
    l: async () => ({ success: true }),
    n: { EXTRACT_BOOK: 1 },
    p: { RUNNING: "running", PENDING: "pending" },
    i: { RUNNING: "running" },
    o: () => ({ updateProjectStatus: () => undefined }),
    Date,
    Set,
    console,
  };
  const definition = runInNewContext(
    `${source.replace(/^import.*?;import.*?;/, "").replace(/export\{g as usePipelineStore\};/, "")}\ng;`,
    context,
  );
  const store = { ...definition.state(), ...definition.actions };
  await store.initEventListeners();
  const summaryTask = { stage: 2, operation: "summary", chapterId: "chapter-1", chapterTitle: "第一章", label: "内容总结：第一章" };
  const rewriteTask = { stage: 4, operation: "rewrite", chapterId: "chapter-1", chapterTitle: "第一章", label: "AI改写：第一章" };
  listeners.get("pipeline-progress")({ payload: {
    projectId: "project-a",
    status: "running",
    activeTaskLogs: [summaryTask, { ...summaryTask }, rewriteTask, { ...rewriteTask }],
  } });
  assert.deepEqual(
    Array.from(store.activeTaskLogsByProject["project-a"], (task) => `${task.operation}:${task.chapterId}`),
    ["summary:chapter-1", "rewrite:chapter-1"],
    "the same chapter may run in different lanes, but each lane is rendered once",
  );
});

test("active task store replaces the previous progress snapshot instead of accumulating history", async () => {
  const source = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const listeners = new Map();
  const context = {
    u: (_name, definition) => definition,
    r: async (event, callback) => { listeners.set(event, callback); return () => undefined; },
    l: async () => ({ success: true }),
    n: { EXTRACT_BOOK: 1 },
    p: { RUNNING: "running", PENDING: "pending" },
    i: { RUNNING: "running" },
    o: () => ({ updateProjectStatus: () => undefined }),
    Date,
    Set,
    console,
  };
  const definition = runInNewContext(
    `${source.replace(/^import.*?;import.*?;/, "").replace(/export\{g as usePipelineStore\};/, "")}\ng;`,
    context,
  );
  const store = { ...definition.state(), ...definition.actions };
  await store.initEventListeners();
  const progress = listeners.get("pipeline-progress");
  progress({ payload: {
    projectId: "project-a",
    status: "running",
    activeTaskLogs: [{ stage: 4, operation: "rewrite", chapterId: "chapter-1", taskId: "scene-1", status: "running" }],
  } });
  progress({ payload: {
    projectId: "project-a",
    status: "running",
    activeTaskLogs: [{ stage: 4, operation: "rewrite", chapterId: "chapter-2", taskId: "scene-1", status: "running" }],
  } });
  assert.deepEqual(
    Array.from(store.activeTaskLogsByProject["project-a"], (task) => task.chapterId),
    ["chapter-2"],
    "a progress event is the current snapshot, so completed chapters cannot remain as fake running rows",
  );
});

test("pipeline chapter status events stay isolated per project and chapter", async () => {
  const source = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const listeners = new Map();
  const context = {
    u: (_name, definition) => definition,
    r: async (event, callback) => { listeners.set(event, callback); return () => undefined; },
    l: async () => ({ success: true }),
    n: { EXTRACT_BOOK: 1 },
    p: { RUNNING: "running", PENDING: "pending", COMPLETED: "completed", ERROR: "error" },
    i: { RUNNING: "running", PENDING: "pending" },
    o: () => ({ updateProjectStatus: () => undefined }),
    Date,
    Set,
    Object,
    Number,
    console,
  };
  const definition = runInNewContext(
    `${source.replace(/^import.*?;import.*?;/, "").replace(/export\{g as usePipelineStore\};/, "")}\ng;`,
    context,
  );
  const store = { ...definition.state(), ...definition.actions };
  await store.initEventListeners();
  const progress = listeners.get("pipeline-progress");
  progress({ payload: { projectId: "project-a", chapterId: "chapter-1", status: "running", stage: 4, activeTaskLogs: [] } });
  progress({ payload: { projectId: "project-a", chapterId: "chapter-2", status: "running", stage: 4, activeTaskLogs: [] } });
  progress({ payload: { projectId: "project-b", chapterId: "chapter-1", status: "error", stage: 4, activeTaskLogs: [] } });

  assert.equal(store.lastChapterStageStatus, null, "the aggregate must be the source of truth");
  assert.equal(store.chapterStageStatusesByProject["project-a"]["chapter-1"].status, "running");
  assert.equal(store.chapterStageStatusesByProject["project-a"]["chapter-2"].status, "running");
  assert.equal(store.chapterStageStatusesByProject["project-b"]["chapter-1"].status, "error");
  assert.ok(
    store.chapterStageStatusesByProject["project-b"]["chapter-1"].sequence
      > store.chapterStageStatusesByProject["project-a"]["chapter-2"].sequence,
  );
});

test("active chapter titles exclude terminal history and expose only the first three queued chapters", async () => {
  const source = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const listeners = new Map();
  const context = {
    u: (_name, definition) => definition,
    r: async (event, callback) => { listeners.set(event, callback); return () => undefined; },
    l: async () => ({ success: true }),
    n: { EXTRACT_BOOK: 1 },
    p: { RUNNING: "running", PENDING: "pending", COMPLETED: "completed", ERROR: "error" },
    i: { RUNNING: "running", PENDING: "pending" },
    o: () => ({ updateProjectStatus: () => undefined }),
    Date,
    Set,
    Object,
    Number,
    console,
  };
  const definition = runInNewContext(
    `${source.replace(/^import.*?;import.*?;/, "").replace(/export\{g as usePipelineStore\};/, "")}\ng;`,
    context,
  );
  const store = { ...definition.state(), ...definition.actions };
  await store.initEventListeners();
  listeners.get("pipeline-progress")({ payload: {
    projectId: "project-a",
    status: "running",
    activeChapterTitles: ["历史终态章节", "过期标题"],
    activeTaskLogs: [
      { stage: 4, operation: "rewrite", chapterId: "running", chapterTitle: "运行章节", status: "running" },
      { stage: 4, operation: "rewrite", chapterId: "done", chapterTitle: "完成章节", status: "completed" },
      { stage: 4, operation: "rewrite", chapterId: "failed", chapterTitle: "失败章节", status: "error" },
      { stage: 4, operation: "rewrite", chapterId: "queued-1", chapterTitle: "排队一", status: "queued" },
      { stage: 4, operation: "rewrite", chapterId: "queued-2", chapterTitle: "排队二", status: "queued" },
      { stage: 4, operation: "rewrite", chapterId: "queued-3", chapterTitle: "排队三", status: "queued" },
      { stage: 4, operation: "rewrite", chapterId: "queued-4", chapterTitle: "排队四", status: "queued" },
      { stage: 4, operation: "rewrite", chapterId: "queued-1", chapterTitle: "排队一", taskId: "scene-2", status: "queued" },
    ],
  } });

  assert.deepEqual(Array.from(store.activeChapterTitlesByProject["project-a"]), ["运行章节", "排队一", "排队二", "排队三"]);
});

test("rewrite details hydrate the selected compact chapter from the per-chapter event map", async () => {
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  assert.match(progress, /chapterStageStatusesByProject\?\.\[l\.value\]/);
  assert.match(progress, /刷新改写章节详情失败/);
  assert.match(progress, /Z\("get_chapter",\{id:ae,projectId:l\.value\}/);
  assert.doesNotMatch(progress, /lastChapterStageStatus/);
});

test("rewrite text rendering does not invoke either recovery action", async () => {
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const detail = progress.slice(progress.indexOf('hn=ie({__name:"StageDetailRewrite"'), progress.indexOf('}),Ye=le(hn'));
  const handlers = detail.slice(detail.indexOf("N=async()=>"), detail.indexOf(",I=async v=>"));
  const calls = [];
  const actions = runInNewContext(`(()=>{const ${handlers};return {title:O(r.selectedChapter.title),retry:retrySelectedRewrite,regenerate:N}})()`, {
    O: String,
    r: { projectId: "project", selectedChapter: { id: "chapter", title: "第一章" } },
    Z: async (command, args) => { calls.push({ command, args }); return { success: true }; },
    h: { updateChapterStageStatus() {} }, m: { async getChapters() {} }, z: { success() {}, error() {} },
    x: { RUNNING: "running" }, k: { REWRITE: 4 },
  });
  assert.equal(actions.title, "第一章");
  assert.equal(calls.length, 0, "a title interpolation must never submit a command");
  await actions.retry();
  assert.equal(calls[0].command, "retry_failed");
  assert.equal(calls[0].args.rewriteOnly, true);
  await actions.regenerate();
  assert.equal(calls[1].command, "regenerate_rewrite");
  assert.match(detail, /onClick:retrySelectedRewrite/);
  assert.doesNotMatch(handlers, /status:x.RUNNING/, "a settled command must not overwrite the terminal chapter event");
});

test("project failure statistics refresh without a selected chapter", async () => {
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const marker = "q(()=>E.chapterStageStatusesByProject?.[l.value]||{},";
  const start = progress.indexOf(marker) + marker.length;
  const callback = progress.slice(start, progress.indexOf(",q(()=>E.lastPipelineComplete", start) - 1);
  const timers = [];
  let refreshed = 0;
  const watcher = runInNewContext(`(${callback})`, {
    Re: { value: [] }, f: { value: "" }, De: null,
    ye: async () => { refreshed += 1; },
    setTimeout: (fn) => { timers.push(fn); return 1; },
  });
  await watcher({ other: { chapterId: "unselected-failed-chapter", sequence: 1 } });
  await watcher({ other: { chapterId: "unselected-failed-chapter", sequence: 2 } });
  assert.equal(timers.length, 1, "frequent events must not postpone the refresh");
  await timers[0]();
  assert.equal(refreshed, 1);
});

test("rewrite statistics stay project-wide across paged chapter navigation", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const project = await read("apps/ui/public/workbench/assets/project-CxYZdS6r.js");
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const patch = await read("scripts/patch-legacy-progress.mjs");
  assert.match(bridge, /rewriteStatistics/);
  assert.match(project, /rewriteStatistics:n/);
  assert.match(progress, /rewriteStatistics/);
  assert.match(progress, /v\.value\?\.qualityShortfall/);
  assert.match(progress, /v\.value\?\.failed/);
  assert.match(progress, /const chapters=await h\.getChapters\(h\.currentProject\.id,!0\)/);
  assert.match(project, /o\(t\?"get_project":"list_chapters"/);
  assert.match(patch, /project-level aggregate/);
  assert.match(patch, /all quality retry chapters/);
  assert.match(patch, /project-wide quality retry chapters/);
});

test("quality retry uses the shared retry pool instead of the FIFO manual lane", async () => {
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const patch = await read("scripts/patch-legacy-progress.mjs");
  assert.match(progress, /Z\("retry_failed",\{projectId:h\.currentProject\.id,chapterIds:u,rewriteOnly:!0,qualityRetry:!0\}\)/);
  assert.doesNotMatch(progress, /Z\("regenerate_rewrite",\{projectId:h\.currentProject\.id,chapterIds:u\}\)/);
  assert.match(patch, /qualityRetryCommandReplacement/);
});

test("quality retry rehydrates too-short chapter IDs from the durable workspace", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /value\.qualityRetry === true/);
  assert.match(bridge, /executionWorkspacePath\(projectId\)/);
  assert.match(bridge, /evaluation\.status \?\? rewrite\.qualityStatus \?\? rewrite\.quality_status/);
  assert.match(bridge, /status === "too_short"/);
  assert.match(bridge, /rewriteExecution\.forceChapterIds \?\?= new Set\(\)/);
  assert.match(bridge, /rewriteExecution\.forceChapterIds\.add\(chapterId\)/);
});

test("automatic terminal detection waits for queued quality retries", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /if \(execution\.retrying\.has\(keyFor\(4, chapterId\)\)\) return false/);
  assert.match(bridge, /execution\.queuedRewrite\.size > 0\s*\|\| execution\.retrying\.size > 0/);
});

test("rewrite chapter navigation retains compact rows after a cold restart", async () => {
  const patch = await read("scripts/patch-legacy-progress.mjs");
  assert.match(patch, /isRewriteChapter=J=>/);
  assert.match(patch, /J\.currentRewrite!=null/);
  assert.match(patch, /J\.rewriteTextAvailable===!0/);
  assert.match(patch, /J\.rewriteScenes!=null/);
  assert.match(patch, /J\.rewriteFailure!=null/);
  assert.match(patch, /B!=null&&W!=="pending"/);
  assert.match(patch, /same chapter universe/);
});

test("retaining a chapter error cannot turn a running automatic project into pending", async () => {
  const project = await read("apps/ui/public/workbench/assets/project-CxYZdS6r.js");
  const start = project.indexOf("mergeProjectError=") + "mergeProjectError=".length;
  const merge = runInNewContext(`(${project.slice(start, project.indexOf(',m=h("project"', start))})`, { n: { PENDING: "pending" } });
  const errorInfo = { message: "one rewrite chapter failed" };
  const updated = merge({ id: "p", status: "running" }, { id: "p", status: "pending", errorInfo });
  assert.equal(updated.status, "running");
  assert.equal(updated.errorInfo, errorInfo);
  const pipeline = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  assert.match(pipeline, /e\.payload\.automaticActive\|\|this\.updateChapterStageStatus/);
});

test("rewrite progress listeners are ready before route reads and do not regress running rows", async () => {
  const pipeline = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const patchScript = await read("scripts/patch-legacy-progress.mjs");
  assert.match(pipeline, /listenersPromise:null/);
  assert.match(pipeline, /if\(this\.listenersPromise\)return this\.listenersPromise/);
  assert.match(pipeline, /setProjectActiveTaskLogs\(t,e\)\{if\(!t\)return;const s=\[\],n=new Set/);
  assert.doesNotMatch(pipeline, /activeTaskLogsByProject\[t\]\|\|\[\]\)\.map/);
  assert.match(progress, /await E\.initEventListeners\(\);if\(l\.value\)\{await F\(\);await ye\(\);\}/);
  assert.match(progress, /data-renovel-active-task-logs|class:"active-task-logs"/);
  assert.match(patchScript, /listener single-flight/);
  assert.match(patchScript, /Progress events are complete snapshots/);
});

test("technical retry excludes too-short rewrite results", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  assert.match(bridge, /const TECHNICAL_REWRITE_FAILURE_STATUSES = new Set/);
  assert.match(bridge, /function chapterHasDurableRewriteFailure/);
  assert.match(bridge, /rewriteScenes: Object\.keys\(rewriteScenes\)/);
  assert.match(bridge, /qualityShortfall \|\| hasDurableRewriteFailure/);
  assert.match(bridge, /return TECHNICAL_REWRITE_FAILURE_STATUSES\.has\(status\) && qualityStatus !== "too_short"/);
  assert.match(bridge, /if \(isTechnicalRewriteFailure\(rewrite, chapter\)\) requestedIds\.add\(chapterId\)/);
  assert.match(bridge, /isTechnicalRewriteFailure\(record\(chapter\.currentRewrite \?\? chapter\.current_rewrite\), chapter\)/);
  assert.match(bridge, /content_filter/);
  assert.match(progress, /h\.currentChapters\.filter\((?:g|Be)=>(?:g|Be)\.needsRewrite&&!isQualityTooShort\(h\.currentProject,(?:g|Be)\)&&(?:g|Be)\.stageStatus\?\.\[4\]\?\.status===x\.ERROR/);
});

test("legacy update_chapter cannot authorize a chapter without source-bound scenes", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /case "update_chapter"/);
  assert.doesNotMatch(bridge, /scene-candidates\?chapterIds=/);
  assert.match(bridge, /scene-candidates`/);
  assert.match(bridge, /NO_APPROVED_SCENE/);
});

test("completed identification persists default scene approvals before rewrite", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const persistDefaultSceneReview = async/);
  // Skipped summary failures keep their source text and cannot satisfy the
  // scene-review service's succeeded-identification precondition. They must
  // be excluded from the automatic approval request before merge navigation.
  assert.match(bridge, /const skippedChapterIds = await readSummarySkipChapterIds\(options\.requestJson, projectId\);[\s\S]*?filter\(\(chapter\) => !skippedChapterIds\.has\(stringValue\(chapter\.id\)\)\)/);
  assert.match(bridge, /filter\(\(candidate\) => !skippedChapterIds\.has\(stringValue\(candidate\.chapterId \?\? candidate\.chapter_id\)\)\)/);
  assert.match(bridge, /approved-scenes/);
  assert.match(bridge, /await persistDefaultSceneReview\(projectId, stringValue\(run\.id\)\)/);
  assert.match(bridge, /const nextStage = await ensureSemiAutomaticIdentification\(projectId, undefined, useCurrentSummaryModel(?:, executionEpoch)?\)/);
  assert.match(bridge, /SCENE_APPROVAL_FAILED/);
});

test("stage navigation restores default scene approvals after identification", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /case "goto_stage":/);
  assert.match(bridge, /if \(stage >= 3\)/);
  assert.match(bridge, /progress\.identificationReady/);
  assert.match(bridge, /await persistDefaultSceneReview\(projectId, stringValue\(run\.id\)\)/);
});

test("retry configuration is visible in both modern and legacy project settings", async () => {
  const app = await read("apps/ui/src/App.tsx");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const projectDialog = await read("apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js");
  const wizard = await read("apps/ui/public/workbench/assets/Wizard-DMWAeO_F.js");
  assert.match(app, /label="重试次数"/);
  assert.match(app, /label="重试间隔（秒）"/);
  assert.match(bridge, /retryDelayMsFromConfig/);
  assert.match(bridge, /autoRetryCount/);
  assert.match(bridge, /autoRetryCount: numberValue\(data\.autoRetryCount, NaN\)/);
  assert.match(projectDialog, /retry-count-field/);
  assert.match(projectDialog, /autoRetryCount/);
  assert.match(wizard, /retry-count-field/);
  assert.match(wizard, /autoRetryCount/);
  assert.equal((projectDialog.match(/class:"field retry-count-field"/g) ?? []).length, 1);
  assert.equal((wizard.match(/class:"field retry-count-field"/g) ?? []).length, 1);
  assert.match(projectDialog, /"data-renovel-retry-count":"project"/);
  assert.match(wizard, /"data-renovel-retry-count":"wizard"/);
});

test("allocation mode is visible and persisted in legacy desktop, Web, and Android entry points", async () => {
  const app = await read("apps/ui/src/App.tsx");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const dialog = await read("apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js");
  const wizard = await read("apps/ui/public/workbench/assets/Wizard-DMWAeO_F.js");
  const wizardCss = await read("apps/ui/public/workbench/assets/Wizard-DA7O3k4k.css");
  const patchScript = await read("scripts/patch-legacy-rewrite-budget.mjs");

  assert.match(app, /字数分配模式/);
  assert.equal((app.match(/<span>字数分配模式<\/span>/g) ?? []).length, 1);
  assert.match(dialog, /"data-renovel-allocation-mode":"project"/);
  assert.match(dialog, /rewriteAllocationMode:o\.rewriteAllocationMode/);
  assert.match(dialog, /rewriteAllocationMode=t\.data\.rewriteAllocationMode==="model"\?"model":"proportional"/);
  assert.match(wizard, /"data-renovel-allocation-mode":"wizard"/);
  assert.match(wizard, /class:"ped-select allocation-mode-select"/);
  assert.match(wizard, /rewriteAllocationMode:i\.rewriteAllocationMode\?\?"proportional"/);
  assert.match(wizardCss, /\.allocation-mode-select\[data-v-14951355\]/);
  assert.match(bridge, /rewriteAllocationMode: normalizeRewriteAllocationMode\(data\.rewriteAllocationMode\)/);
  assert.match(bridge, /rewriteAllocationMode: data\.rewriteAllocationMode === undefined \? undefined : normalizeRewriteAllocationMode\(data\.rewriteAllocationMode\)/);
  assert.match(patchScript, /data-renovel-allocation-mode/);
});

test("processing mode can be changed in modern and shared project settings", async () => {
  const app = await read("apps/ui/src/App.tsx");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const dialog = await read("apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js");
  const modePatch = await read("scripts/patch-legacy-modes.mjs");
  const settingsPatch = await read("scripts/patch-legacy-rewrite-budget.mjs");

  assert.match(app, /<SegmentedControl label="运行模式"/);
  assert.match(app, /processingModeChanged/);
  assert.match(bridge, /processingMode: data\.processingMode === undefined && data\.defaultMode === undefined/);
  assert.match(bridge, /strategy\.processingMode = normalizeProcessingMode\(patch\.processingMode\)/);
  assert.match(bridge, /config\.processingMode = normalizeProcessingMode\(patch\.processingMode\)/);
  assert.match(dialog, /onClick:\(\)=>!p\.value&&\(o\.defaultMode="auto"\)/);
  assert.match(dialog, /onClick:\(\)=>!p\.value&&\(o\.defaultMode="semi-auto"\)/);
  assert.doesNotMatch(dialog, /mode-card-sm[^\]]*disabled:!0/);
  assert.match(modePatch, /运行期间锁定，空闲时可切换/);
  assert.match(settingsPatch, /defaultMode:o\.defaultMode/);
});

test("legacy model management exposes one provider retry interval field", async () => {
  const modelManagement = await read("apps/ui/public/workbench/assets/ModelManagement-CGJkAAxC.js");
  assert.match(modelManagement, /重试间隔（秒）/);
  assert.match(modelManagement, /retryDelaySeconds/);
  assert.equal((modelManagement.match(/data-renovel-retry-delay/g) ?? []).length, 1);
  assert.equal((modelManagement.match(/retry-delay-field/g) ?? []).length, 1);
});

test("legacy model selectors refresh immediately after catalog mutations", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  const workbenchBridge = await read("apps/ui/src/workbench-bridge.ts");
  const modelManagement = await read("apps/ui/public/workbench/assets/ModelManagement-CGJkAAxC.js");
  const patchScript = await read("scripts/patch-legacy-modes.mjs");
  assert.match(bridge, /var roleModelGeneration = 0/);
  assert.match(bridge, /if \(generation === roleModelGeneration\) roleModelCache = models/);
  assert.match(bridge, /function invalidateRoleModelCatalog\(\)/);
  assert.match(bridge, /command === "create_ai_model"/);
  assert.match(bridge, /command === "update_ai_model"/);
  assert.match(bridge, /command === "delete_ai_model"/);
  assert.match(bridge, /if \(modelCatalogMutation && response && response\.success\) invalidateRoleModelCatalog\(\)/);
  assert.match(bridge, /renovel-model-catalog-changed/);
  assert.match(modelManagement, /window\.dispatchEvent\(new Event\("renovel-model-catalog-changed"\)\)/);
  assert.match(patchScript, /model catalog refresh event/);
  assert.match(workbenchBridge, /options\.requestJson<\{ models\?: unknown\[\] \}>\("\/api\/models", \{ cache: "no-store" \}\)/);
});

test("multi-window rewrite runs scenes in parallel and retains successful scene results", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const pipeline = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  assert.match(bridge, /allocationGroups = await retryAutomatic\("allocation"/);
  assert.match(bridge, /const sceneGroups[^=]*= allocationGroups\.flatMap/);
  assert.match(bridge, /const generationTasks = sceneGroups\.map\(async/);
  assert.match(bridge, /Promise\.allSettled\(generationTasks\)/);
  assert.match(bridge, /rewriteSceneResults/);
  assert.match(bridge, /status: "reused"/);
  assert.match(bridge, /场景改写失败/);
  assert.match(bridge, /模型响应校验失败/);
  assert.match(bridge, /const delayMs = stage === "allocation"/);
  assert.match(bridge, /if \(isAbort\(error\) \|\| !isRetryableAutomaticError\(error\)/);
  assert.match(progress, /"show-continue-button":!h\.value&&g\.value\?\.defaultMode==="semi-auto"/);
  assert.match(progress, /"show-stop-button":!h\.value&&\(It\.value\|\|g\.value\?\.defaultMode==="auto"&&u\.value\)/);
  assert.match(progress, /a\.value===Ee\.value&&Ee\.value>=k\.SUMMARIZE&&Ee\.value<k\.MERGE_BOOK/);
  assert.match(pipeline, /a\.automaticActive\?true:!1/);
});

test("pause clears visible execution state and lets settings unlock immediately", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const projectDialog = await read("apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js");
  const pipeline = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const patchScript = await read("scripts/patch-legacy-progress.mjs");
  const wizard = await read("apps/ui/public/workbench/assets/Wizard-DMWAeO_F.js");
  assert.match(bridge, /requestUntilConnectionRecovers/);
  assert.match(bridge, /inspectDurablePipelineState/);
  assert.match(bridge, /summaryTerminalStatuses\.has\(runStatus\)/);
  assert.match(patchScript, /transport failure running state/);
  assert.match(pipeline, /projects\?\.find\(e=>e\.id===t\)\?\.status===i\.RUNNING/);
  assert.match(wizard, /chapterSuffix:"章回话卷节集部"/);
  assert.match(wizard, /章回话部节集卷/);
  assert.match(bridge, /const projectCancellationFences = new Set<string>\(\)/);
  assert.match(bridge, /projectCancellationFences\.add\(projectId\)/);
  assert.match(bridge, /stoppedStatus === "paused"/);
  assert.match(bridge, /activeTaskLogs: \[\],\r?\n\s+\}, true\)/);
  assert.match(bridge, /if \(!force && projectId && projectCancellationFences\.has\(projectId\)\) return/);
  assert.match(projectDialog, /pipeline=Re\(\)/);
  assert.match(projectDialog, /lastPipelineCancelled\?\.projectId!==t/);
  assert.match(projectDialog, /syncRunningLock/);
  assert.match(projectDialog, /lastPipelineCancelled,syncRunningLock/);
  assert.match(projectDialog, /runningProjectIds/);
  assert.match(pipeline, /updateProjectStatus\?\.\(t,i\.PENDING,n\)/);
  assert.match(pipeline, /updatePipelineCancelled\(\{projectId:t/);
  assert.match(pipeline, /a\.status!==i\.RUNNING&&a\.currentStage!==4&&\(this\.setProjectActiveChapterTitles\(a\.projectId,\[\]\),this\.setProjectActiveTaskLogs\(a\.projectId,\[\]\)\)/);
  assert.match(patchScript, /immediate pause state/);
});

test("pause publishes the pending project state before the durable stop settles", async () => {
  const source = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const listeners = new Map();
  const project = { id: "project-a", status: "running", currentStage: 3 };
  const projectStore = {
    projects: [project],
    updateProjectStatus(id, status, currentStage) {
      const target = this.projects.find((item) => item.id === id);
      if (target) {
        target.status = status;
        if (currentStage !== undefined) target.currentStage = currentStage;
      }
    },
    updateProjectInList() {},
  };
  const context = {
    u: (_name, definition) => definition,
    r: async (event, callback) => { listeners.set(event, callback); return () => undefined; },
    l: async () => ({ success: true }),
    n: { EXTRACT_BOOK: 1 },
    p: { RUNNING: "running", PENDING: "pending" },
    i: { RUNNING: "running", PENDING: "pending" },
    o: () => projectStore,
    Date,
    Set,
    Object,
    Promise,
    console,
  };
  const definition = runInNewContext(
    `${source.replace(/^import.*?;import.*?;/, "").replace(/export\{g as usePipelineStore\};/, "")}\ng;`,
    context,
  );
  const store = { ...definition.state(), ...definition.actions };
  await store.cancel("project-a");
  assert.equal(project.status, "pending");
  assert.equal(project.currentStage, 3);
  assert.equal(store.runningProjectIds.length, 0);
  assert.equal(store.lastPipelineCancelled.projectId, "project-a");
  assert.equal(store.activeChapterTitlesByProject["project-a"].length, 0);
  assert.equal(store.activeTaskLogsByProject["project-a"].length, 0);
  await store.start("project-a", "semi-auto", {});
  assert.equal(store.lastPipelineCancelled, null);
});

test("native restart recovery clears stale durable execution markers before resume", async () => {
  const application = await read("crates/application/src/lib.rs");
  const storage = await read("crates/storage/src/lib.rs");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(application, /recover_interrupted_summary_runs/);
  assert.match(application, /recover_interrupted_operations/);
  assert.match(storage, /pub fn recover_interrupted_operations/);
  assert.match(storage, /pub fn recover_project_execution_state/);
  assert.match(storage, /DELETE FROM project_operation_locks/);
  assert.match(storage, /summary_runs\.status IN \('running', 'stopping'\)/);
  assert.match(bridge, /recoverProjectExecutionState\(projectId, true, resetRetries\)/);
});

test("project start resets retry state and automatic work keeps priority order", async () => {
  const storage = await read("crates/storage/src/lib.rs");
  const summary = await read("crates/application/src/summary.rs");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(storage, /DELETE FROM summary_attempts/);
  assert.match(storage, /summary_status NOT IN \('succeeded', 'succeeded_with_review'\)/);
  assert.match(storage, /pipeline_jobs[\s\S]*attempt = 0/);
  assert.match(bridge, /clearProjectRetryState\(projectId, resetRetries\)/);
  assert.match(bridge, /\.sort\(compareChapterOrder\)/);
  assert.match(summary, /summary_ready && !identification_ready/);
});

test("automatic concurrency refreshes after pause and shares the project pool across lanes", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const summary = await read("crates/application/src/summary.rs");
  assert.match(bridge, /const initialBatch = batch\.slice\(0, slots\)/);
  assert.match(bridge, /execution\.queuedRewrite\.add\(key\)/);
  assert.match(bridge, /const rewriteHasPendingWork = Boolean\(/);
  assert.match(bridge, /while \(slots > 0[\s\S]*!rewriteHasPendingWork/);
  assert.match(bridge, /let rewriteExecution = rewriteExecutions\.get\(projectId\)/);
  assert.match(bridge, /onChapterStarted/);
  assert.match(bridge, /onChapterSettled/);
  assert.match(bridge, /execution\.retryReadyAt\.has\(key\)/);
  assert.match(bridge, /activeSummaryTaskCount/);
  assert.match(bridge, /activeRewriteReservationCount/);
  assert.match(bridge, /queuedRewrite/);
  assert.match(bridge, /chapterIds: \[chapterId\]/);
  assert.match(bridge, /readProjectSettings\(options\.requestJson, projectId\)/);
  assert.match(bridge, /strategy\.concurrency \?\? strategy\.maxConcurrency/);
  assert.match(bridge, /const automaticExecutions = new Map<string, AutomaticExecution>\(\)/);
  assert.match(summary, /project_concurrency\(&self\.storage, run\.project_id/);
  assert.match(summary, /get\("concurrency"\)/);
});

test("manual rewrite requests stay FIFO, deduplicated, and enqueue into an active worker", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const patch = await read("scripts/patch-legacy-progress.mjs");
  assert.match(bridge, /manualRewriteOrder: string\[\]/);
  assert.match(bridge, /manualRewriteOrder\.includes\(chapterId\)/);
  assert.match(bridge, /const manualRewriteRank = new Map/);
  assert.match(bridge, /const manualRank = new Map/);
  assert.match(bridge, /command === "regenerate_rewrite" && rewriteExecutions\.has\(projectId\)/);
  assert.match(bridge, /alreadyQueued: true/);
  assert.match(bridge, /automaticExecution\.terminal/);
  assert.match(bridge, /priority: "user", manual: true/);
  assert.match(patch, /Explicit chapter regeneration is a FIFO user queue/);
  assert.match(patch, /needsRewrite===!0\|\|r\.selectedChapter\?\.needsRewrite===1\|\|l\.value/);
  assert.match(patch, /disabled:!n\.value,onClick:N/);
});

test("automatic pause and resume fences stale command completions by execution epoch", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const projectExecutionEpochs = new Map<string, number>\(\)/);
  assert.match(bridge, /const nextProjectExecutionEpoch = \(projectId: string\): number/);
  assert.match(bridge, /const emit = \(event: string, payload: unknown, force = false, sourceEpoch\?: number\)/);
  assert.match(bridge, /if \(projectId && sourceEpoch !== undefined && !isCurrentProjectExecution\(projectId, sourceEpoch\)\) return/);
  assert.match(bridge, /await runAutomatic\(projectId, useCurrentSummaryModel, executionEpoch\)/);
  assert.match(bridge, /if \(!isCurrentProjectExecution\(projectId, executionEpoch\)\) return result\(\{ cancelled: true \}\)/);
  assert.match(bridge, /nextProjectExecutionEpoch\(projectId\);\s*projectCancellationFences\.add\(projectId\)/);
});

test("late rewrite callbacks cannot mutate a newer automatic execution", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const currentAutomaticExecution = \(\): AutomaticExecution \| undefined/);
  assert.match(bridge, /return current\?\.epoch === execution\.epoch \? current : undefined/);
  assert.match(bridge, /currentAutomaticExecution\(\)\?\.publishedRewriteSeen/);
  assert.match(bridge, /currentAutomaticExecution\(\)\?\.queuedRewrite\.delete/);
  assert.match(bridge, /const automaticExecution = currentAutomaticExecution\(\);\s*if \(automaticExecution\) \{[\s\S]*?terminalRewriteSceneFailures/);
  assert.match(bridge, /const published = await retryAutomatic\("publication"[\s\S]*?ensureActive\(\);\s*chapterAttempts\.delete/);
  assert.match(bridge, /if \(automaticExecution\) \{\s*removeAutomaticRewriteQueueChapter\(projectId, job\.chapterId\);/);
});


test("merge export uses one configured format and reconciles fallback statistics", async () => {
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const dialog = await read("apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js");
  const wizard = await read("apps/ui/public/workbench/assets/Wizard-DMWAeO_F.js");
  const patch = await read("scripts/patch-legacy-export.mjs");
  assert.match(progress, /mergeStats=K\(null\)/);
  assert.match(progress, /y\.exportFormat===\"epub\"\?\"epub\":\"txt\"/);
  assert.match(bridge, /mergedEpub/);
  assert.match(bridge, /const exportFormat = normalizeExportFormat/);
  assert.match(bridge, /mergedTxt,\s+mergedEpub/);
  assert.match(dialog, /exportFormat/);
  assert.match(dialog, /export-format-field/);
  assert.match(wizard, /exportFormat:\"txt\"/);
  assert.match(wizard, /value:b\.formData\.exportFormat\|\|\"txt\"/);
  assert.match(patch, /count original fallback chapters/);
});

test("legacy wizard and chapter projection preserve explicit scene budgets", async () => {
  const source = await read("apps/ui/public/workbench/assets/project-CxYZdS6r.js");
  const method = source.slice(source.indexOf("async createProject(r){"), source.indexOf(",async parseProjectBook(r){"));
  let sent;
  const store = runInNewContext(`({${method}})`, { a: value => value, o: async (command, args) => { sent = args.data; return { success: true, data: { id: "budget-project" } }; } });
  store.projects = []; store.parseProjectBook = async () => {};
  for (const minimum of [0, 150, 375]) {
    await store.createProject({ minSceneExpansionCharacters: minimum, maxSceneExpansionCharacters: minimum === 0 ? 0 : 700, expandWordCount: 1000 });
    assert.equal(sent.minSceneExpansionCharacters, minimum);
    assert.equal(sent.maxSceneExpansionCharacters, minimum === 0 ? 0 : 700);
  }
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  const start = progress.indexOf('$=S(()=>{if(!f.value)return null;') + '$=S('.length;
  const callback = progress.slice(start, progress.indexOf('),g=S(', start));
  const budget = { version: 1, effectiveTargetDelta: 1500, windows: [] };
  const project = { currentChapters: [{ id: "chapter", rewriteBudget: budget }] };
  const select = runInNewContext(`(${callback})`, { f: { value: "chapter" }, h: { value: false }, m: project });
  assert.equal(select().rewriteBudget, budget);
  project.currentChapters[0] = { id: "chapter", rewriteBudget: { ...budget, effectiveTargetDelta: 1650 } };
  assert.equal(select().rewriteBudget.effectiveTargetDelta, 1650);
});
