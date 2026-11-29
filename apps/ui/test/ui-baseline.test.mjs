import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const read = (file) => readFile(path.join(root, file), "utf8");

function componentSource(bundle, startMarker, endMarker, label) {
  const start = bundle.indexOf(startMarker);
  const end = bundle.indexOf(endMarker, start);
  assert.ok(start >= 0, `the legacy bundle still contains ${label}`);
  assert.ok(end > start, `the ${label} component has a bounded bundle section`);
  return bundle.slice(start, end);
}

test("design tokens cover light, dark, focus and status states", async () => {
  const css = await read("apps/ui/src/styles.css");
  for (const token of ["--color-background", "--color-surface", "--color-text", "--color-accent", "--focus-ring", "--color-success", "--color-warning", "--color-danger"]) {
    assert.match(css, new RegExp(token.replaceAll("-", "\\-")));
  }
  const sharedRuntime = await read("packages/skin/src/runtime.ts");
  const sharedApply = await read("packages/skin/src/apply.ts");
  assert.match(sharedApply, /classList\.toggle\("dark"/);
  assert.match(sharedRuntime, /prefers-color-scheme: dark/);
  assert.doesNotMatch(css, /--color-accent:\s*#/);
  assert.match(css, /prefers-reduced-motion: reduce/);
});

test("responsive baseline includes mobile and tablet layouts", async () => {
  const css = await read("apps/ui/src/styles.css");
  assert.match(css, /max-width: 720px/);
  assert.match(css, /min-width: 721px\) and \(max-width: 1000px/);
  assert.match(css, /mobile-nav/);
  assert.match(css, /@media \(forced-colors: active\)/);
});

test("the novel workbench keeps Android navigation reachable", async () => {
  const index = await read("apps/ui/public/workbench/index.html");
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");
  assert.match(index, /mobile\.css\?v=/);
  assert.match(mobileCss, /title-bar\[data-v-579c4847\][^{]*\{[^}]*display:\s*none/);
  assert.match(mobileCss, /menu-items\[data-v-e1cbdbf2\][^{]*\{[^}]*flex-direction:\s*row/);
  assert.match(mobileCss, /href="#\/model-management"/);
  assert.match(mobileCss, /href="#\/prompt-management"/);
  assert.match(mobileCss, /arco-trigger-popup\.arco-tooltip/);
});

test("desktop workbench layout is explicitly scoped away from Android", async () => {
  const index = await read("apps/ui/public/workbench/index.html");
  const platform = await read("apps/ui/public/workbench/desktop-platform.js");
  const desktopCss = await read("apps/ui/public/workbench/desktop-layout.css");

  assert.match(index, /desktop-platform\.js\?v=/);
  assert.match(index, /desktop-layout\.css\?v=/);
  assert.match(platform, /dataset\.renovelPlatform/);
  assert.match(platform, /Android/);
  assert.match(platform, /__TAURI_INTERNALS__/);
  assert.match(desktopCss, /@media \(min-width: 901px\)/);
  assert.match(desktopCss, /html\[data-renovel-platform="web"\]/);
  assert.match(desktopCss, /html\[data-renovel-platform="windows"\]/);
  assert.match(desktopCss, /\.pipeline-header[\s\S]*max-width: var\(--desktop-content-max\)/);
  assert.match(desktopCss, /\.renovel-web-task-status[\s\S]*max-width: var\(--desktop-content-max\)/);
  assert.match(desktopCss, /\.renovel-transfer-panel, \.renovel-default-settings[\s\S]*max-width: var\(--management-content-width\)/);
  assert.match(desktopCss, /> :is\(\.renovel-transfer-panel, \.renovel-default-settings\)[\s\S]*width: 100% !important[\s\S]*max-width: none !important[\s\S]*margin-inline: 0 !important/);
  assert.match(desktopCss, /content-container:has\(:is\(\.prompt-management, \.model-management\)\)[\s\S]*align-self: stretch !important/);
  assert.doesNotMatch(desktopCss, /\.content-container \.model-management\s*\{\s*--management-gutter: 32px/);
  assert.doesNotMatch(desktopCss, /html\[data-renovel-platform="android"\][^{]*\{[^}]*grid-template-columns/);
});

test("processing event rows stay visible while static failure lists stay hidden", async () => {
  const [progress, pipeline, patchScript, projectAsset, bridgeSource] = await Promise.all([
    read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js"),
    read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js"),
    read("scripts/patch-legacy-progress.mjs"),
    read("apps/ui/public/workbench/assets/project-CxYZdS6r.js"),
    read("apps/ui/src/workbench-bridge.ts"),
  ]);
  const identify = componentSource(
    progress,
    'Bo=ie({__name:"StagePanelIdentify"',
    "zo=le(Bo",
    "scene identification summary",
  );
  const summary = componentSource(
    progress,
    'So=ie({__name:"StagePanelSummary"',
    "bo=le(So",
    "summary panel",
  );
  const rewrite = componentSource(
    progress,
    'qo=ie({__name:"StagePanelRewrite"',
    "ei=le(qo",
    "rewrite summary",
  );

  // Live task rows remain visible so running/queued/failed work is actionable;
  // the long static failure-list branches are the content removed from the
  // rendered phase panels.
  assert.match(progress, /data-renovel-active-task-logs|class:"active-task-logs"/);
  assert.doesNotMatch(progress, /class:"failure-list"/);
  assert.doesNotMatch(identify, /class:"failure-list"|未完成章节/);
  assert.doesNotMatch(summary, /class:"failure-list"/);
  assert.doesNotMatch(rewrite, /class:"failure-list"/);
  assert.match(pipeline, /activeTaskLogsByProject/);
  assert.match(pipeline, /setProjectActiveTaskLogs/);

  for (const label of ["总结统计", "识别统计", "改写统计", "总结进度", "识别进度", "改写进度"]) {
    assert.match(`${summary}\n${identify}\n${rewrite}`, new RegExp(label));
  }

  // The legacy patcher must remain safe to run repeatedly while no longer
  // injecting the event footer into the generated component.
  assert.match(patchScript, /patched\.includes\(patch\.replacement\)/);
  assert.doesNotMatch(patchScript, /name:\s*["']active task logs in processing footer["']/);
  assert.doesNotMatch(patchScript, /compiledActiveTaskLogRender|activeTaskCssMarker/);
  assert.match(progress, /getChapterPage\(m\.projectId/);
  assert.match(progress, /pageSize/);
  assert.match(projectAsset, /getChapterPage\(r,t=\{\}\)/);
  assert.match(bridgeSource, /case "get_chapter_page"/);
  assert.match(bridgeSource, /query\.set\("page"/);
});

test("the novel workbench uses protocol-specific custom provider labels", async () => {
  const index = await read("apps/ui/public/workbench/index.html");
  const labels = await read("apps/ui/public/workbench/provider-labels.js");
  const modelManagement = await read("apps/ui/public/workbench/assets/ModelManagement-CGJkAAxC.js");
  const modelState = await read("apps/ui/src/illustrations/model-state.ts");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(index, /provider-labels\.js\?v=/);
  assert.match(labels, /Anthropic Messages/);
  assert.match(labels, /Custom \(Anthropic Compatible\)/);
  assert.match(labels, /Custom \(OpenAI Compatible\)/);
  assert.match(labels, /Custom\b(?!\s*\()/);
  assert.match(modelManagement, /__RENOVEL_OPEN_MODEL_EDITOR__\(\{modelId:a\.id,provider:a\.provider\}\)/);
  assert.match(modelState, /protocol: \(value\.protocol \?\? initial\.protocol\)/);
  assert.match(modelState, /credentialRef: String\(value\.credentialRef \?\? ""\)/);
  assert.match(bridge, /\/api\/models\/preview\/info/);
  assert.match(bridge, /\/api\/models\/preview\/test/);
  assert.doesNotMatch(bridge, /请先保存当前配置/);
});

test("template catalog keeps healthy rows visible when one document blob is unavailable", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const server = await read("apps/server/src/lib.rs");
  assert.match(server, /unavailable_template_metadata\(&template\)/);
  assert.match(server, /"documentAvailable": false/);
  assert.match(bridge, /legacyTemplateFallback/);
  assert.match(bridge, /fetchDocument\(templateId\)\.catch\(\(\) => null\)/);
  assert.match(bridge, /const template = document \? legacyTemplate\(document, meta\) : legacyTemplateFallback\(meta\)/);
  const fallback = bridge.slice(bridge.indexOf("function legacyTemplateFallback"), bridge.indexOf("function templateDocument"));
  assert.doesNotMatch(fallback, /baseTemplate|SAFE_SYSTEM_PROMPT|SAFE_COMMON_PROMPT/);
  assert.match(fallback, /documentAvailable: false/);
  assert.match(bridge, /if \(template\.documentAvailable === false\) throw new Error/);
});

test("sync center is exposed as a rebuildable sibling navigation extension", async () => {
  const index = await read("apps/ui/public/workbench/index.html");
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  const extension = await read("apps/ui/public/workbench/sync-center.js");
  const typedSource = await read("apps/ui/src/sync-center.ts");
  const rustBridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(index, /sync-center\.js\?v=/);
  assert.match(bridge, /href = "#\/projects\?view=sync"/);
  assert.match(extension, /sync_start_discovery/);
  assert.match(extension, /sync_preview/);
  assert.match(extension, /sync_execute/);
  assert.match(extension, /project_templates/);
  assert.match(extension, /models/);
  assert.match(extension, /projects/);
  assert.match(extension, /value="projects" checked/);
  assert.match(extension, /value="project_templates">/);
  assert.match(extension, /value="models">/);
  assert.match(extension, /defaultDirection/);
  assert.match(extension, /selectedPeerDeviceId/);
  assert.match(extension, /renovel\.sync\.selectedPeerDeviceId/);
  assert.match(extension, /peerDeviceId/);
  assert.match(extension, /已选择/);
  assert.match(extension, /selectedPlanKeys/);
  assert.match(extension, /renovel-sync-plan-select/);
  assert.match(extension, /请至少选择一项同步内容/);
  assert.match(typedSource, /SYNC_CENTER_ROUTE/);
  for (const command of ["sync_state", "sync_pair", "sync_preview", "sync_execute", "sync_revoke_device"]) {
    assert.match(rustBridge, new RegExp(command));
  }
  assert.match(rustBridge, /peerDeviceId/);
});

test("sync transfer UI keeps trusted grants authoritative and polls resumable events", async () => {
  const extension = await read("apps/ui/public/workbench/sync-center.js");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");

  assert.match(extension, /activeGrantId/);
  assert.match(extension, /function values\(includePairing\)/);
  assert.match(extension, /if \(includePairing \|\| !activeGrantId\)/);
  assert.match(extension, /renovel-sync-progress/);
  assert.match(extension, /role="progressbar"/);
  assert.match(extension, /renovel-sync-project-progress/);
  assert.match(extension, /renovel-sync-transfer-log/);
  assert.match(extension, /renovel-sync-transfer-errors/);
  assert.match(extension, /dataTypeLabels|typeLabels/);
  assert.match(extension, /illustration/);
  assert.match(extension, /renovel-sync-project-data-types/);
  assert.match(extension, /sync_transfer_state/);
  assert.match(extension, /sync_transfer_events/);
  assert.match(extension, /afterSeq/);
  assert.match(extension, /sync_transfer_cancel/);
  assert.match(extension, /retryFailedProjects/);
  assert.match(extension, /payload\.transferId/);
  assert.match(extension, /payload\.report/);
  assert.match(extension, /previewIssues/);
  assert.match(extension, /无法加入本次同步的项目/);
  assert.match(extension, /issue\.code/);
  assert.match(extension, /eventSeq|event\.seq/);
  assert.match(extension, /aria-busy/);

  assert.match(bridge, /function syncTransportPayload/);
  assert.match(bridge, /if \(!grantId\)/);
  assert.match(bridge, /sync_transfer_state/);
  assert.match(bridge, /sync_transfer_events/);
  assert.match(bridge, /sync_transfer_cancel/);
  assert.match(bridge, /transfers\/\$\{transferId\}/);
  assert.match(bridge, /readCache\.invalidate\(\)/);
  assert.match(mobileCss, /\.renovel-sync-progress-track/);
  assert.match(mobileCss, /\.renovel-sync-preview-issues/);
  assert.match(mobileCss, /\.renovel-sync-progress-grid\s*\{[^}]*grid-template-columns/);
  assert.match(mobileCss, /@media \(max-width: 720px\)[\s\S]*\.renovel-sync-progress-grid\s*\{[^}]*grid-template-columns: minmax\(0, 1fr\)/);
});

test("sync navigation keeps the four text routes available", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");
  const navigation = `${bridge}\n${mobileCss}`;

  assert.match(bridge, /anchor\.className\s*=\s*["']menu-item renovel-sync-nav["']/);
  assert.match(bridge, /anchor\.href\s*=\s*["']#\/projects\?view=sync["']/);
  assert.match(bridge, /renovel-sync-nav-label[^>]*>同步<\/span>/);
  const syncMarkup = bridge.match(/anchor\.innerHTML\s*=\s*([\s\S]*?);/);
  assert.ok(syncMarkup, "sync navigation markup is present");
  assert.doesNotMatch(syncMarkup[1], /(?:⇄|↔|⇆|⟷|→|←)/);
  assert.doesNotMatch(mobileCss, /\.renovel-sync-nav-label\s*\{[^}]*display:\s*none/);
  assert.doesNotMatch(mobileCss, /\.renovel-sync-center\s*\{[^}]*position:\s*fixed[^}]*inset:\s*0/);

  for (const route of ["#/projects", "#/model-management", "#/prompt-management", "#/projects?view=sync"]) {
    assert.ok(navigation.includes(route), `missing navigation route ${route}`);
  }
});

test("desktop sync content stays inside the legacy sidebar shell", async () => {
  const extension = await read("apps/ui/public/workbench/sync-center.js");
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");

  // The workbench's existing sidebar is the single navigation source. The
  // sync page must not add a second horizontal route bar on desktop.
  assert.doesNotMatch(extension, /renovel-sync-route-nav/);
  assert.match(extension, /syncRoute\s*=\s*"#\/projects\?view=sync"/);
  assert.match(extension, /normalizeLegacyRoute/);
  assert.match(extension, /installHistoryRouteEvents/);
  assert.match(extension, /renovel-route-change/);
  const overlay = await read("apps/ui/public/workbench/shell-overlay.js");
  assert.match(extension, /__RENOVEL_SHELL_OVERLAY__\.position\(mount\)/);
  assert.match(overlay, /document\.querySelector\("\.main-container"\)/);
  assert.match(extension, /new MutationObserver/);
  assert.match(overlay, /mount\.style\.visibility = "hidden"/);

  // Keep the mobile navigation contract that turns the same sidebar into a
  // top horizontal rail on narrow screens.
  assert.match(mobileCss, /\.menu-items[^}]*\{[^}]*flex-direction:\s*row/);
  assert.match(mobileCss, /\.sidebar-container\[data-v-735b0bc2\][\s\S]*width:\s*100%\s*!important/);
});

test("sync and Android layouts fit narrow portrait screens without horizontal scrolling", async () => {
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");

  assert.match(mobileCss, /\.renovel-sync-center\s*\{[^}]*overflow-x:\s*(?:hidden|clip)/);
  assert.match(mobileCss, /\.renovel-sync-shell\s*\{[^}]*max-width:\s*100%/);
  assert.match(mobileCss, /overflow-wrap:\s*(?:anywhere|break-word)|word-break:\s*break-word/);
  assert.match(mobileCss, /\.menu-items[^}]*\{[^}]*flex-wrap:\s*wrap/);
  assert.doesNotMatch(mobileCss, /\.menu-container[^}]*overflow-x:\s*auto/);

  const narrowMedia = /@media\s*\(max-width:\s*\d+px\)[\s\S]*?\.renovel-sync-details\s*\{[^}]*grid-template-columns:\s*(?:1fr|minmax\(0,\s*1fr\))/;
  assert.match(mobileCss, narrowMedia);
  assert.match(mobileCss, /@media\s*\(max-width:\s*\d+px\)[\s\S]*?\.renovel-sync-form\s*\{[^}]*grid-template-columns:\s*1fr/);
  assert.match(mobileCss, /\.renovel-sync-actions\s*\{[^}]*flex-wrap:\s*wrap/);
});

test("Android model dialog keeps the custom name field usable", async () => {
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");
  assert.match(mobileCss, /\.model-dialog \.form-row[\s\S]*grid-template-columns:\s*minmax\(0, 1fr\)/);
  assert.match(mobileCss, /\.model-dialog \.arco-modal-body[\s\S]*overflow-y:\s*auto/);
});

test("legacy model editor exposes keyword-matched reasoning depth", async () => {
  const index = await read("apps/ui/public/workbench/index.html");
  const reasoning = await read("apps/ui/public/workbench/reasoning-config.js");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(index, /reasoning-config\.js/);
  assert.match(reasoning, /openai-codex-oauth|gpt-5/);
  assert.match(reasoning, /deepseek-v4/);
  assert.match(reasoning, /kimi-k3/);
  assert.match(reasoning, /glm-4\.5/);
  assert.match(reasoning, /__RENOVEL_MODEL_REASONING__/);
  assert.match(bridge, /reasoningFromLegacyEditor/);
  assert.match(bridge, /data\.reasoning = reasoning/);
});

test("Android portrait keeps scene annotations in flow and expands rewritten comparison", async () => {
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");
  const bridge = await read("apps/ui/public/workbench/bridge.js");

  assert.match(bridge, /renovel-scene-flow/);
  assert.match(bridge, /data-renovel-scene-panel/);
  assert.match(mobileCss, /\.renovel-scene-annotations[\s\S]*position:\s*static\s*!important/);
  assert.match(mobileCss, /\.renovel-scene-annotations[\s\S]*background:\s*var\(--accent-muted\)\s*!important/);
  assert.match(mobileCss, /\.chapter-compare \.compare-container\s*> \.compare-panel:first-child[\s\S]*display:\s*none\s*!important/);
  assert.match(mobileCss, /\.chapter-compare \.compare-container\s*> \.compare-panel:nth-child\(2\)[\s\S]*flex:\s*1 1 100%\s*!important/);
  assert.match(mobileCss, /\.chapter-compare \.rewritten-panel \.text-layer[\s\S]*font-size:\s*1rem\s*!important/);
});

test("Android portrait keeps all chapter actions visible on one row", async () => {
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");

  assert.match(mobileCss, /\.chapter-header \.chapter-actions[\s\S]*grid-template-columns:\s*repeat\(3,\s*minmax\(0,\s*1fr\)\)/);
  assert.match(mobileCss, /\.chapter-header \.chapter-actions \.m-btn[\s\S]*white-space:\s*nowrap/);
  assert.match(mobileCss, /\.chapter-header \.chapter-actions \.m-btn[\s\S]*min-height:\s*44px/);
  assert.match(mobileCss, /@media \(max-width:\s*390px\)[\s\S]*\.chapter-header \.chapter-actions[\s\S]*gap:\s*4px/);
});

test("Android portrait comparison uses the full reading width without inset borders", async () => {
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");

  assert.match(mobileCss, /\.compare-dialog \.arco-modal[\s\S]*width:\s*calc\(100vw\s*-\s*24px\)\s*!important/);
  assert.match(mobileCss, /\.chapter-compare \.compare-panel[\s\S]*border:\s*0\s*!important/);
  assert.match(mobileCss, /\.chapter-compare \.compare-container[\s\S]*padding:\s*0\s+14px\s+18px\s*!important/);
  assert.match(mobileCss, /\.chapter-compare \.rewritten-panel \.text-layer[\s\S]*padding:\s*10px\s+0\s+22px\s*!important/);
  assert.match(mobileCss, /\.chapter-compare \.rewritten-panel \.compare-paragraph:last-child[\s\S]*margin-bottom:\s*0/);
});

test("Android portrait comparison owns touch scrolling and locks the background reader", async () => {
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");

  assert.match(mobileCss, /body:has\(\.compare-dialog\)[\s\S]*overflow:\s*hidden\s*!important/);
  assert.match(mobileCss, /\.compare-dialog \.arco-modal-wrapper[\s\S]*overflow:\s*hidden\s*!important/);
  assert.match(mobileCss, /\.compare-dialog \.arco-modal[\s\S]*height:\s*100dvh\s*!important/);
  assert.match(mobileCss, /\.compare-dialog \.arco-modal-body[\s\S]*overflow-y:\s*auto\s*!important/);
  assert.match(mobileCss, /\.compare-dialog \.arco-modal-body[\s\S]*overscroll-behavior:\s*contain\s*!important/);
  assert.match(mobileCss, /\.compare-dialog \.arco-modal-body[\s\S]*touch-action:\s*pan-y\s*!important/);
  assert.match(mobileCss, /\.compare-dialog \.chapter-compare \.rewritten-panel \.text-layer[\s\S]*overflow:\s*visible\s*!important/);
});

test("mobile adaptation contract records the three required reference devices", async () => {
  const contract = await read("docs/platform/mobile-adaptation.md");

  for (const device of ["vivo X90 Pro", "iPhone 18 Pro", "iPhone 18 Pro Max"]) {
    assert.match(contract, new RegExp(device.replace(/[.*+?^${}()|[\\]\\]/g, "\\$&")));
  }
  assert.match(contract, /390[–-]440 CSS px/);
  assert.match(contract, /查看原文/);
  assert.match(contract, /查看对比/);
});

test("Android portrait progress timeline reserves label space and is rebuilt idempotently", async () => {
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");
  const progressCss = await read("apps/ui/public/workbench/assets/Progress-BU3DqSiX.css");
  const patcher = await read("scripts/patch-legacy-progress.mjs");

  assert.match(mobileCss, /\.stage-indicator-compact \.progress-stage-indicator\[data-v-926598be\][\s\S]*height:\s*84px\s*!important/);
  assert.match(mobileCss, /\.stage-indicator-compact \.progress-stage-indicator\[data-v-926598be\] \.stages-wrapper[\s\S]*display:\s*grid\s*!important/);
  assert.match(progressCss, /RENovel Android portrait progress timeline/);
  assert.match(progressCss, /\.progress-stage-indicator\[data-v-926598be\][\s\S]*height:\s*64px\s*!important/);
  assert.match(progressCss, /\.stages-wrapper\[data-v-926598be\][\s\S]*height:\s*64px\s*!important/);
  assert.match(patcher, /cssAssetPath/);
  assert.match(patcher, /mobileTimelineMarker/);
  assert.match(patcher, /if \(!css\.includes\(mobileTimelineMarker\)\)/);
});

test("configuration transfer stays a compact pair of shared actions", async () => {
  const bridge = await read("apps/ui/public/workbench/bridge.js");
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");
  assert.doesNotMatch(bridge, /电脑配置迁移/);
  assert.doesNotMatch(bridge, /加密传输模型凭据与模板/);
  assert.match(bridge, /transferAction\("导入配置"/);
  assert.match(bridge, /transferAction\("导出配置"/);
  assert.match(mobileCss, /\.renovel-transfer-panel[\s\S]*border:\s*0\s*!important/);
  assert.match(mobileCss, /\.renovel-transfer-button[\s\S]*justify-content:\s*center/);
});

test("prompt editor keeps tabs centered and textarea inside the editor height", async () => {
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");
  assert.match(mobileCss, /\.prompt-management \.pm-tabs \.arco-tabs-tab[\s\S]*align-items:\s*center/);
  assert.match(mobileCss, /\.prompt-management \.pane[\s\S]*box-sizing:\s*border-box/);
  assert.match(mobileCss, /\.prompt-management \.code-textarea[\s\S]*height:\s*auto/);
  assert.match(mobileCss, /\.prompt-management \.code-textarea[\s\S]*min-height:\s*220px/);
});

test("single-column project settings prompt dialog owns vertical scrolling", async () => {
  const mobileCss = await read("apps/ui/public/workbench/mobile.css");
  const dialog = await read("apps/ui/public/workbench/assets/ProjectEditDialog-D1P7b8u7.css");

  assert.match(dialog, /\.custom-modal-container[^}]*overflow:hidden/);
  assert.match(dialog, /\.ped-body[^}]*height:0/);
  assert.match(mobileCss, /html:has\(\.custom-modal-overlay\)[\s\S]*overflow-y:\s*hidden\s*!important/);
  assert.match(mobileCss, /body:has\(\.custom-modal-overlay\)[\s\S]*overflow-y:\s*hidden\s*!important/);
  assert.match(mobileCss, /\.custom-modal-container[\s\S]*height:\s*100%\s*!important/);
  assert.match(mobileCss, /\.custom-modal-container \.ped-body[\s\S]*display:\s*block\s*!important/);
  assert.match(mobileCss, /\.custom-modal-container \.ped-body[\s\S]*height:\s*auto\s*!important/);
  assert.match(mobileCss, /\.custom-modal-container \.ped-body[\s\S]*overflow-y:\s*auto\s*!important/);
  assert.match(mobileCss, /\.custom-modal-container \.ped-body[\s\S]*touch-action:\s*pan-y\s*!important/);
  assert.match(mobileCss, /\.custom-modal-container \.prompt-pane[\s\S]*height:\s*auto\s*!important/);
  assert.match(mobileCss, /\.arco-tabs-content-item:not\(\.arco-tabs-content-item-active\)[\s\S]*display:\s*none\s*!important/);
  assert.match(mobileCss, /\.custom-modal-container \.ped-tabs \.arco-tabs-content-list[\s\S]*margin-left:\s*0\s*!important/);
});
test("legacy pipeline events keep running state and active chapter titles per project", async () => {
  const pipeline = await read("apps/ui/public/workbench/assets/pipeline-CB9O-Iho.js");
  const progress = await read("apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
  assert.match(pipeline, /runningProjectIds:\[\]/);
  assert.match(pipeline, /activeChapterTitlesByProject:\{\}/);
  assert.match(pipeline, /setProjectRunning\(t,e\)/);
  assert.match(pipeline, /a\.success===!1\)throw new Error/);
  assert.match(pipeline, /setProjectActiveChapterTitles\(t,e\)/);
  assert.match(pipeline, /this\.isRunning=Boolean\(this\.currentProjectId&&this\.runningProjectIds\.includes\(this\.currentProjectId\)\)/);
  assert.match(pipeline, /this\.currentProjectId===t&&\(this\.activeChapterTitles=e\)/);
  assert.match(pipeline, /setProjectRunning\(a\.projectId,a\.status===i\.RUNNING\)/);
  assert.match(pipeline, /processingMode==="automatic"\|\|o\(\)\.projects\.find\(t=>t\.id===e\.payload\.projectId\)\?\.status===i\.RUNNING\|\|this\.setProjectRunning\(e\.payload\.projectId,!1\)/);
  assert.match(pipeline, /clearProjectError\?\.\(t\)/);
  assert.match(pipeline, /a\.status===i\.RUNNING&&o\(\)\.clearProjectError\?\.\(a\.projectId\)/);
  assert.match(pipeline, /updateProjectError\?\.\(a\.projectId,a\.message,a\.code,a\.stage\)/);
  const project = await read("apps/ui/public/workbench/assets/project-CxYZdS6r.js");
  assert.match(project, /updateProjectError\(r,t,e,a\)/);
  assert.match(project, /clearProjectError\(r\)/);
  assert.match(project, /mergeProjectError=\(r,t\)=>t\?\.errorInfo&&!r\?\.errorInfo/);
  assert.match(project, /this\.currentProject=mergeProjectError\(t\.data\.project,this\.currentProject\?\.id===r\?this\.currentProject:this\.projects\.find\(e=>e\.id===r\)\)/);
  assert.match(progress, /activeChapterTitlesByProject\?\.\[l\.value\]/);
  assert.match(progress, /get_chapter_original_content",\{id:r\.selectedChapter\.id,projectId:r\.projectId\}/);
  assert.match(progress, /function ut\(c,r=!0,projectId=""\)/);
  assert.match(progress, /projectId:projectId\|\|void 0/);
  // `list_chapters` already carries the stage payload. The merge reader must
  // not issue one serial status request per chapter, which made large books
  // appear blank while Android waited for hundreds of round trips.
  assert.doesNotMatch(progress, /get_chapter_stage_status",\{id:I\.id,projectId:r\.projectId,stage:k\.MERGE_BOOK\}/);
  assert.match(progress, /E\.clearProjectError\?\.\(h\.projectId\)/);
  assert.match(progress, /I\[11\].*暂停/);
});

test("legacy chapter lookups prefer the open project when chapter ids repeat", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(bridge, /const chapterProjectIds = new Map<string, Set<string>>\(\)/);
  assert.match(bridge, /let currentProjectId = ""/);
  assert.match(bridge, /if \(currentProjectId && candidates\?\.has\(currentProjectId\)\) return currentProjectId/);
  assert.match(bridge, /currentProjectId = projectId/);
  assert.match(bridge, /rememberChapterProject\(chapterId, projectId\)/);
  assert.match(bridge, /ambiguousChapter/);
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
  const native = await read("apps/ui/src/native.ts");
  assert.match(app, /isNativeRuntime\(\)\s*\?\s*<AuthenticatedApp \/>\s*:\s*<AuthGate>/);
  assert.match(native, /native api base timed out/);
  assert.match(native, /apiBasePromise = request\.catch/);
});

test("template editor exposes the concrete rule tabs and save fields", async () => {
  const editor = await read("apps/ui/src/template-editor.tsx");
  assert.match(editor, /role="tablist"/);
  assert.match(editor, /系统提示/);
  assert.match(editor, /systemPromptAfter/);
  assert.match(editor, /前置系统提示词/);
  assert.match(editor, /后置系统提示词/);
  assert.match(editor, /systemPromptPart/);
  assert.match(editor, /选择系统提示词位置/);
  assert.match(editor, /value="after"/);
  assert.match(editor, /场景识别/);
  assert.match(editor, /改写规则/);
  assert.match(editor, /触发条件/);
  assert.match(editor, /categoryPrompts/);
  assert.match(editor, /保存全部/);
  assert.match(editor, /aria-selected=/);
});

test("project prompt edits stay in the project settings copy", async () => {
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  const createStart = bridge.indexOf('case "create_project"');
  const createEnd = bridge.indexOf('case "update_project"', createStart);
  assert.ok(createStart >= 0 && createEnd > createStart);
  const createBlock = bridge.slice(createStart, createEnd);
  assert.match(createBlock, /options: \{ exportFormat, summaryTemplateDocument, rewriteTemplateDocument \}/);
  assert.match(createBlock, /rewriteTemplateDocument/);
  assert.match(createBlock, /summaryTemplateDocument/);
  assert.doesNotMatch(createBlock, /createTemplateFromData/);
  assert.match(bridge, /strategy\.templateDocument/);
  assert.match(bridge, /const projectTemplateDocument = record\(/);
  assert.match(bridge, /customPromptsFromDocument\(projectTemplateDocument\)/);
  assert.match(bridge, /customPrompts: projectCustomPrompts/);
  assert.match(bridge, /customPromptsId: projectId/);
  assert.match(bridge, /readProjectSettings\(options\.requestJson, projectId\)/);
  assert.match(bridge, /case "update_project"/);
});

test("legacy prompt management preserves and edits the trailing system prompt", async () => {
  const asset = await read("apps/ui/public/workbench/assets/PromptManagement-D12WuRb_.js");
  const patcher = await read("scripts/patch-legacy-prompts.mjs");
  assert.match(asset, /breakthroughTemplateAfter/);
  assert.match(asset, /breakthroughAfter/);
  assert.match(asset, /systemPromptPart/);
  assert.match(asset, /prompt-part-select/);
  assert.match(asset, /value:"after"/);
  assert.match(asset, /上下文尾部/);
  assert.match(patcher, /breakthroughTemplateAfter/);
});

test("project prompt strategy selects and persists either system prompt position", async () => {
  const dialog = await read("apps/ui/public/workbench/assets/ProjectEditDialog-HBPVTwhR.js");
  const styles = await read("apps/ui/public/workbench/assets/ProjectEditDialog-D1P7b8u7.css");
  const patcher = await read("scripts/patch-legacy-modes.mjs");
  assert.match(dialog, /systemPromptPart/);
  assert.match(dialog, /project-system-prompt-part/);
  assert.match(dialog, /breakthroughPromptAfter/);
  assert.match(dialog, /d\.breakthroughAfter/);
  assert.match(dialog, /value:"after"/);
  assert.match(styles, /prompt-part-select/);
  assert.match(patcher, /project-system-prompt-part/);
});

test("project workflow exposes reviewable split metadata without rendering source text", async () => {
  const catalog = await read("apps/ui/src/project-catalog.tsx");
  const split = await read("apps/ui/src/wizard-split.tsx");
  assert.match(catalog, /新建项目/);
  assert.match(catalog, /导入原文/);
  assert.match(split, /拆分预览/);
  assert.match(split, /确认拆分/);
  assert.match(split, /chapterCount/);
  assert.doesNotMatch(split, />\s*\{node\.text\}\s*</);
});

test("TXT uploads transport Unicode filenames safely on both wizard paths", async () => {
  const headers = await read("apps/ui/src/source-upload.ts");
  const app = await read("apps/ui/src/App.tsx");
  const bridge = await read("apps/ui/src/workbench-bridge.ts");
  assert.match(headers, /encodeURIComponent\(fileName\)/);
  assert.match(headers, /x-file-name-encoding/);
  assert.match(app, /sourceUploadHeaders\(file\.name\)/);
  assert.match(app, /draftForUpload/);
  assert.match(app, /project-wizard\/drafts\/\$\{draft\.id\}/);
  assert.match(bridge, /headers: sourceUploadHeaders\(file\.name\)/);
  assert.match(bridge, /localChapterFallback/);
});
