import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";
import { createElement } from "react";
import { renderToStaticMarkup } from "react-dom/server";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
async function load(file) {
  const result = await build({ absWorkingDir: root, entryPoints: [file], bundle: true, format: "esm", platform: "node", packages: "external", write: false });
  // File-backed module resolution is needed by React, but pure modules can use data URLs.
  let source = result.outputFiles[0].text;
  source = source.replace(/from "react"/g, `from ${JSON.stringify(new URL("../node_modules/react/index.js", import.meta.url).href)}`);
  source = source.replace(/from "react\/jsx-runtime"/g, `from ${JSON.stringify(new URL("../node_modules/react/jsx-runtime.js", import.meta.url).href)}`);
  source = source.replace(/from "react-dom"/g, `from ${JSON.stringify(new URL("../../../node_modules/react-dom/index.js", import.meta.url).href)}`);
  // npm workspaces normally hoist React to the repository node_modules directory.
  source = source.replaceAll(new URL("../node_modules/react/", import.meta.url).href, new URL("../../../node_modules/react/", import.meta.url).href);
  return import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`);
}
const state = await load("apps/ui/src/illustrations/state.ts");
const { createRequestId } = await load("apps/ui/src/request-id.ts");
const { sceneDisplayLabel } = await load("apps/ui/src/illustrations/workspace.tsx");
const { IllustrationClient, normalizeWorkspace, unwrapBridge } = await load("apps/ui/src/illustrations/client.ts");
const { paragraphPositions } = await load("apps/ui/src/illustrations/reader.tsx");
const { GenerationPanel } = await load("apps/ui/src/illustrations/generation-panel.tsx");
const { ModelEditor } = await load("apps/ui/src/illustrations/model-editor.tsx");
const { JobHistory } = await load("apps/ui/src/illustrations/job-history.tsx");
const { AssetLibrary, assetModelInfo } = await load("apps/ui/src/illustrations/components.tsx");
const { imageModelConfig, remoteGenerationChoice, storedImageCapability } = await load("apps/ui/src/illustrations/model-state.ts");
const background = await load("apps/ui/src/illustrations/background-job-state.ts");
const portrait = (id, targetId, style = "japanese_anime") => ({ id, projectId: "p", targetId, purpose: "character", originStyleGroup: style, width: 1024, height: 1536, mimeType: "image/png" });
const names = new Map([["a", "角色甲"], ["b", "角色乙"]]);

test("request ids remain valid when an HTTP LAN browser omits randomUUID", () => {
  let calls = 0;
  const requestId = createRequestId({
    getRandomValues(bytes) {
      calls += 1;
      bytes.forEach((_, index) => { bytes[index] = (index * 17 + 3) & 0xff; });
      return bytes;
    },
  });
  assert.equal(calls, 1);
  assert.match(requestId, /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/i);
});

test("request ids prefer the native randomUUID implementation when available", () => {
  let calls = 0;
  assert.equal(createRequestId({ randomUUID: () => { calls += 1; return "native-request-id"; } }), "native-request-id");
  assert.equal(calls, 1);
});

test("scene labels keep the source chapter heading and template name", () => {
  assert.equal(sceneDisplayLabel({ chapterOrder: 0, chapterTitle: "第20章 标题", categoryName: "亲吻场景" }, 1), "第20章 标题 场景1 亲吻场景");
  assert.equal(sceneDisplayLabel({ chapterOrder: 4, categoryName: "同睡场景" }, 2), "第5章 场景2 同睡场景");
});

test("project asset library reuses asset actions while exposing location and merged-role labels", async () => {
  const workspace = await readFile(new URL("../src/illustrations/workspace.tsx", import.meta.url), "utf8");
  assert.match(workspace, /项目资产库/);
  assert.match(workspace, /角色立绘/);
  assert.match(workspace, /场景插画/);
  assert.match(workspace, /封面/);
  assert.match(workspace, /projectAssetContext/);
  const client = { acquirePreview: () => ({ url: Promise.resolve(""), release() {} }) };
  const html = renderToStaticMarkup(createElement(AssetLibrary, {
    assets: [{ ...portrait("asset", "canonical"), purpose: "character" }],
    client,
    onRemove: async () => {},
    isPrimaryPortrait: () => true,
    assetContext: () => "角色立绘 · 主角色",
    onSetPrimaryPortrait: async () => {},
  }));
  assert.match(html, /角色立绘 · 主角色/);
  assert.match(html, /主立绘/);
  assert.match(html, /预览原图/);
  assert.match(html, /保存图片/);
  assert.match(html, /删除/);
  const insertedScene = renderToStaticMarkup(createElement(AssetLibrary, {
    assets: [{ ...portrait("scene-asset", "scene-1"), purpose: "scene" }],
    client,
    onRemove: async () => {},
    onInsert: () => {},
    isInserted: () => true,
  }));
  assert.match(insertedScene, /已插入/);
  assert.match(insertedScene, /disabled=""/);
  const reader = await readFile(new URL("../src/illustrations/reader.tsx", import.meta.url), "utf8");
  assert.match(reader, /此场景已插入场景插图，是否替换/);
  assert.match(reader, /确认替换/);
  assert.match(reader, /role="alertdialog"/);
  assert.match(reader, /ri-replace-modal/);
});

test("model defaults prefer native 2:3, then portrait, square and available sizes", () => {
  const presets = [
    {ratio:"1:1",size:"1024x1024"}, {ratio:"9:16",size:"720x1280"},
    {ratio:"3:4",size:"864x1152"}, {ratio:"2:3",size:"880x1328"},
  ];
  assert.equal(state.preferredImageSize(presets), "880x1328");
  assert.equal(state.preferredImageSize(presets.slice(0, 3)), "864x1152");
  assert.equal(state.preferredImageSize(presets.slice(0, 1)), "1024x1024");
  assert.equal(state.preferredImageSize([{ratio:"16:9",size:"1280x720"}]), "1280x720");
  assert.equal(state.preferredImageSize([]), undefined);
});

test("image notices compare aspect ratio, accepting resizing and native rounding", () => {
  assert.equal(state.imageAspectRatioMismatch("1024x1024", 1080, 1080), false);
  assert.equal(state.imageAspectRatioMismatch("1536x864", 1920, 1080), false);
  assert.equal(state.imageAspectRatioMismatch("1536x1024", 1328, 880), false);
  assert.equal(state.imageAspectRatioMismatch("1024x1536", 1365, 2048), false);
  assert.equal(state.imageAspectRatioMismatch("1024x1024", 1024, 1536), true);
  assert.equal(state.imageAspectRatioMismatch("1536x864", 1080, 1920), true);
  assert.equal(state.imageAspectRatioMismatch(null, 1080, 1080), false);
  const client = { acquirePreview: () => ({ url: Promise.resolve(""), release() {} }) };
  const render = (width, height) => renderToStaticMarkup(createElement(AssetLibrary, {
    assets: [{ ...portrait("test", "a"), width, height, requestedSize: "1024x1024" }],
    client, onRemove: async () => {},
  }));
  assert.doesNotMatch(render(1080, 1080), /ri-size-warning|所选比例不同/);
  assert.match(render(1024, 1536), /所选比例不同/);
});

test("character redirects resolve only UI copies and handle malformed cycles defensively", () => {
  const redirects = { old: "middle", middle: "canonical", cycleA: "cycleB", cycleB: "cycleA" };
  assert.equal(state.resolveCharacterId("old", redirects), "canonical");
  assert.equal(state.resolveCharacterId("cycleA", redirects), "cycleA");
  assert.equal(state.resolveCharacterId("unknown", redirects), "unknown");
  assert.equal(state.sameIllustrationTarget("character", "old", "canonical", redirects), true);
  assert.equal(state.sameIllustrationTarget("scene", "old", "canonical", redirects), false);
  const original = { purpose: "scene", targetId: "old", participantCharacterIds: ["old", "canonical", "other"] };
  const next = state.resolveInputCharacters(original, redirects);
  assert.deepEqual(next, { purpose: "scene", targetId: "old", participantCharacterIds: ["canonical", "other"] });
  assert.deepEqual(original.participantCharacterIds, ["old", "canonical", "other"]);
  assert.equal(state.inputCharactersChanged(original, next), true);
  assert.deepEqual(normalizeWorkspace({ characterRedirects: { old: "canonical", invalid: 3, empty: "" } }).characterRedirects, { old: "canonical" });
});

test("v4 and v5 prompts are current while older prompts remain identifiable as readable history", () => {
  for (const version of [1, 2, 3]) {
    assert.equal(state.isLegacyPromptTemplate(`illustration-draft-v${version}`), true);
    assert.equal(state.isLegacyPromptTemplate(`illustration-prompt-v${version}`), true);
  }
  assert.equal(state.isLegacyPromptTemplate("illustration-draft-v4"), false);
  assert.equal(state.isLegacyPromptTemplate("illustration-prompt-v4"), false);
  assert.equal(state.isLegacyPromptTemplate("illustration-draft-v5"), false);
  assert.equal(state.isLegacyPromptTemplate("illustration-prompt-v5"), false);
  assert.equal(state.isLegacyPromptTemplate(undefined), false);
});

test("image-to-image clears style and generated text without resetting explicit dimensions", () => {
  const draft = state.initialDraft({ effectivePrompt: "旧日漫提示词", requestedSize: "1152x1536", styleId: "japanese_anime" });
  const next = state.changeMode(draft, "image_to_image");
  assert.equal(next.styleId, null); assert.equal(next.effectivePrompt, ""); assert.equal(next.requestedSize, "1152x1536");
  assert.equal(state.initialDraft({ mode: "image_to_image", styleId: "photorealistic" }).styleId, null);
});
test("all platforms use portrait by default and explicit dimensions take precedence", () => {
  assert.equal(state.initialDraft().requestedSize, "1024x1536");
  assert.equal(state.initialDraft().requestedSize, "1024x1536");
  assert.equal(state.initialDraft({ requestedSize: "1536x864" }).requestedSize, "1536x864");
});
test("selecting scene portraits out of order still sends them in participant order", () => {
  const assets = [portrait("a1", "a"), portrait("a2", "a"), portrait("b1", "b")];
  let draft = state.initialDraft({ mode: "image_to_image", participantCharacterIds: ["a", "b"] });
  draft.referenceAssetIds = state.selectCharacterReference(draft, assets[2], "b", assets);
  draft.referenceAssetIds = state.selectCharacterReference(draft, assets[0], "a", assets);
  assert.deepEqual(draft.referenceAssetIds, ["a1", "b1"]);
  assert.deepEqual(state.selectCharacterReference(draft, assets[1], "a", assets), ["a2", "b1"]);
});
test("scene selection is confined to evidence candidates and old exclusions require explicit confirmation", () => {
  const scene = { candidateCharacterIds: ["b", "a"], participantSelectionRequired: false };
  assert.deepEqual(state.sceneParticipantSelection(scene).selectedIds, ["b", "a"]);
  const old = state.sceneParticipantSelection({ ...scene, draft: { charactersConfirmed: true, characterIds: ["a", "outside"] } });
  assert.deepEqual(old, { selectedIds: ["a"], excludedIds: ["outside"], requiresConfirmation: true });
  assert.deepEqual(state.sceneCandidateCharacters(scene, [{ id: "a", name: "角色甲", aliases: ["小甲"] }, { id: "outside", name: "全书其他角色" }, { id: "b", name: "角色乙" }]).map(item => item.id), ["b", "a"]);
  assert.deepEqual(state.sceneCandidateCharacters(scene, [{ id: "a", name: "角色甲", aliases: ["小甲"] }], "小甲").map(item => item.id), ["a"]);
  assert.deepEqual(state.sceneParticipantSelection({ candidateCharacterIds: [] }).selectedIds, []);
});
test("primary portraits fill missing actor references without replacing manually chosen versions", () => {
  const characters = [{ id: "a", primaryPortraitAssetId: "a1" }, { id: "b", primaryPortraitAssetId: "b1" }];
  const assets = [portrait("a1", "a"), portrait("a2", "a"), portrait("b1", "b")];
  const draft = state.initialDraft({ mode: "image_to_image", participantCharacterIds: ["b", "a"], referenceAssetIds: ["a2"] });
  assert.deepEqual(state.withPrimaryPortraits(draft, characters, assets).referenceAssetIds, ["b1", "a2"]);
  assert.deepEqual(state.withPrimaryPortraits({ ...draft, referenceAssetIds: [] }, [{ id: "a", primaryPortraitAssetId: null }], assets).referenceAssetIds, []);
  const removed = state.changeSceneParticipants({ ...draft, effectivePrompt: "旧版本", referenceAssetIds: ["b1", "a2"] }, ["a"], characters, assets);
  assert.deepEqual(removed.referenceAssetIds, ["a2"]); assert.equal(removed.effectivePrompt, "");
});
test("reference capacity counts required actors even before all their portraits are selected", () => {
  const draft = state.initialDraft({ mode: "image_to_image", participantCharacterIds: ["a", "b"], referenceAssetIds: ["a1"] });
  assert.deepEqual(state.referenceCapacity("scene", draft, 1), { required: 2, supported: 1, blocked: true });
  assert.equal(state.referenceCapacity("scene", draft, 2).blocked, false);
  assert.equal(state.referenceCapacity("scene", draft, null).blocked, true);
  assert.equal(state.referenceCapacity("cover", state.initialDraft(), null).blocked, false);
});
test("scene image-to-image identifies missing character portraits and mixed styles", () => {
  const assets = [portrait("a1", "a"), portrait("b1", "b", "photorealistic")];
  const draft = state.initialDraft({ mode: "image_to_image", participantCharacterIds: ["a", "b"], referenceAssetIds: ["a1"] });
  assert.ok(state.referenceIssues("scene", draft, assets, names).some(message => message.includes("角色乙")));
  draft.referenceAssetIds.push("b1");
  assert.ok(state.referenceIssues("scene", draft, assets, names).some(message => message.includes("风格不一致")));
});

test("an unpopulated scene accepts a scene reference without requiring invented actors", () => {
  const asset = { ...portrait("scene-reference", "scene1"), purpose: "scene" };
  const draft = state.initialDraft({ mode: "image_to_image", participantCharacterIds: [], referenceAssetIds: [asset.id] });
  assert.deepEqual(state.referenceIssues("scene", draft, [asset], names), []);
});

test("image submission reconciles persistent tasks after both confirmed and uncertain acknowledgements", async () => {
  const prior = Object.getOwnPropertyDescriptor(globalThis, "window");
  const host = new EventTarget(); let notifications = 0;
  host.addEventListener("renovel:illustration-jobs:changed", () => notifications++);
  Object.defineProperty(globalThis, "window", { configurable: true, value: host });
  try {
    const input = state.imageInput("p", "cover", null, state.initialDraft());
    const accepted = new IllustrationClient(async () => ({ success: true, data: { job: { id: "job", status: "queued" } } }));
    assert.equal((await accepted.generate(input, "m", "封面", null)).id, "job");
    assert.equal(notifications, 1);
    const failed = new IllustrationClient(async () => ({ success: false, error: { message: "请求失败" } }));
    await assert.rejects(failed.generate(input, "m", "封面", null), /请求失败/);
    assert.equal(notifications, 2);
  } finally { if (prior) Object.defineProperty(globalThis, "window", prior); else delete globalThis.window; }
});
test("unknown uploaded image style requires explicit compatibility confirmation", () => {
  const asset = portrait("a1", "a", null);
  const draft = state.initialDraft({ mode: "image_to_image", referenceAssetIds: ["a1"] });
  assert.equal(state.referenceIssues("character", draft, [asset], names).length, 1);
  draft.unknownStyleConfirmed = true;
  assert.deepEqual(state.referenceIssues("character", draft, [asset], names), []);
});
test("wire input strips retained style for edits and retained references for text generation", () => {
  const draft = state.initialDraft({ referenceAssetIds: ["a1"], participantCharacterIds: ["a"], unknownStyleConfirmed: true });
  assert.deepEqual(state.imageInput("p", "cover", null, draft).referenceAssetIds, []);
  const edit = state.imageInput("p", "character", "a", { ...draft, mode: "image_to_image" });
  assert.equal(edit.styleId, null); assert.deepEqual(edit.participantCharacterIds, []); assert.deepEqual(edit.referenceAssetIds, ["a1"]);
});
test("a late prompt cannot overwrite manual changes, but its busy state can settle", () => {
  const guard = new state.PromptEditGuard(); const ticket = guard.begin();
  assert.equal(guard.accepts(ticket), true); guard.edit();
  assert.equal(guard.accepts(ticket), false); assert.equal(guard.current(ticket), true);
});
test("cancelled or superseded prompt responses cannot replace a newer request", () => {
  const guard = new state.PromptEditGuard(); const old = guard.begin(); guard.cancel();
  assert.equal(guard.accepts(old), false); const next = guard.begin();
  assert.equal(guard.current(old), false); assert.equal(guard.accepts(next), true);
});
test("workspace normalizes real cover assets, separate crop metadata and model configJson", () => {
  const workspace = normalizeWorkspace({ characters: { items: [], page: 2, total: 6, totalPages: 2 }, cover: { id: "cover1" }, thumbnailCrop: { x: .3, y: .7, scale: 1.2 }, models: [{ id: "m", displayName: "图像", configJson: JSON.stringify({ generationModelId: "gen", editModelId: "edit" }) }] });
  assert.equal(workspace.cover.assetId, "cover1"); assert.equal(workspace.cover.thumbnailCrop.scale, 1.2);
  assert.equal(workspace.characters.pageSize, 5); assert.equal(workspace.models[0].editModelId, "edit");
});
test("real capability envelope preserves all supplied dimensions without inventing choices", async () => {
  const client = new IllustrationClient(async () => ({ success: true, data: { capability: { sizes: [{ size: "1152x1536", ratio: "3:4", width: 1152, height: 1536 }] } } }));
  assert.deepEqual((await client.capabilities("m")).sizes, [{ size: "1152x1536", ratio: "3:4" }]);
});
test("capabilities prefer maxReferenceImages while retaining a legacy maxReferences response", async () => {
  const client = new IllustrationClient(async () => ({ capability: { maxReferenceImages: 2, maxReferences: 9 } }));
  assert.equal((await client.capabilities("m")).maxReferenceImages, 2);
  const legacy = new IllustrationClient(async () => ({ capability: { maxReferences: 1 } }));
  assert.equal((await legacy.capabilities("m")).maxReferenceImages, 1);
  const conservative = new IllustrationClient(async () => ({ capability: { maxReferences: 16, maxReferenceImages: 16, referenceLimitSource: "conservative", modeLimits: { image_to_image: { supported: true, maxReferenceImages: 1 } } } }));
  const actual = await conservative.capabilities("m");
  assert.equal(actual.maxReferenceImages, 1); assert.equal(actual.referenceLimitSource, "conservative");
});
test("setting and clearing a primary portrait use only the character binding endpoint", async () => {
  const calls = [];
  const client = new IllustrationClient(async (_, args) => { calls.push(args); return { character: { id: "actor", primaryPortraitAssetId: args.body.assetId } }; });
  assert.equal((await client.setPrimaryPortrait("project", "actor", "portrait")).primaryPortraitAssetId, "portrait");
  await client.setPrimaryPortrait("project", "actor", null);
  assert.deepEqual(calls.map(call => [call.method, call.path, call.body]), [
    ["PUT", "/api/projects/project/illustrations/characters/actor/primary-portrait", { assetId: "portrait" }],
    ["PUT", "/api/projects/project/illustrations/characters/actor/primary-portrait", { assetId: null }],
  ]);
});
test("prompt action sends one text-draft request and never submits an image job", async () => {
  const calls = [];
  const client = new IllustrationClient(async (command, args) => { calls.push({ command, args }); return { success: true, data: { draft: { id: "draft", generatedPrompt: "画面", effectivePrompt: "画面" } } }; });
  const input = state.imageInput("p", "cover", null, state.initialDraft());
  await client.prompt(input, "request-1", "selected-image-model", "selected-prompt-template", "selected-prompt-model");
  assert.equal(calls.length, 1); assert.equal(calls[0].args.path, "/api/projects/p/illustration-prompt-drafts");
  assert.equal(calls[0].args.body.requestId, "request-1"); assert.equal(calls[0].args.body.modelId, undefined);
  assert.equal(calls[0].args.body.imageModelId, "selected-image-model");
  assert.equal(calls[0].args.body.promptModelId, "selected-prompt-model");
  assert.equal(calls[0].args.body.promptTemplateId, "selected-prompt-template");
});
test("single character, scene and cover generation keeps the prompt model default unselected", async () => {
  const panel = await readFile(new URL("../src/illustrations/generation-panel.tsx", import.meta.url), "utf8");
  const settings = await readFile(new URL("../src/illustrations/generation-settings.tsx", import.meta.url), "utf8");
  assert.match(panel, /<PromptTemplateSelector value=\{draft.promptTemplateId/);
  assert.match(panel, /<PromptModelSelector value=\{draft.promptModelId/);
  assert.match(settings, /生图提示词模板/);
  assert.match(settings, /使用默认生图提示词模板/);
  assert.match(settings, /提示词模型/);
  assert.match(settings, /使用默认提示词模型/);
  assert.match(panel, /list_prompt_templates/);
  assert.match(panel, /list_ai_models/);
  assert.doesNotMatch(panel, /illustrationPromptModelId/);
  assert.match(panel, /promptTemplateId/);
});
test("manual prompt saving uses its own draft endpoint and history deletion announces the tombstone", async () => {
  const calls = [];
  const host = new EventTarget();
  const prior = Object.getOwnPropertyDescriptor(globalThis, "window");
  Object.defineProperty(globalThis, "window", { configurable: true, value: host });
  try {
    let change;
    host.addEventListener("renovel:illustration-jobs:changed", event => { change = event.detail; });
    const client = new IllustrationClient(async (_, args) => {
      calls.push(args);
      return { success: true, data: args.method === "DELETE" ? { deleted: true } : { draft: { id: "manual-draft" } } };
    });
    const input = state.imageInput("p", "cover", null, state.initialDraft());
    await client.saveManualPrompt(input, "手动保存", "manual-request");
    await client.deletePromptDraft("p", "manual-draft");
    assert.equal(calls[0].path, "/api/projects/p/illustration-prompt-drafts/manual");
    assert.equal(calls[0].body.requestId, "manual-request");
    assert.equal(calls[0].body.effectivePrompt, "手动保存");
    assert.equal(calls[1].method, "DELETE");
    assert.deepEqual(change.deletedPromptDraftIds, ["manual-draft"]);
  } finally {
    if (prior) Object.defineProperty(globalThis, "window", prior); else delete globalThis.window;
  }
});
test("scene saving forwards revision and returns new persisted revision", async () => {
  let request;
  const client = new IllustrationClient(async (_, args) => { request = args; return { success: true, data: { draft: { revision: 9 } } }; });
  assert.equal(await client.sceneDraft("p", { id: "scene1", evidence: "办公室会面" }, "使用柔和窗光", ["b", "a"], 8), 9);
  assert.deepEqual(request.body.characterIds, ["b", "a"]); assert.equal(request.body.expectedRevision, 8); assert.equal(request.body.charactersConfirmed, true);
  assert.equal(request.body.description, "使用柔和窗光"); assert.equal("evidence" in request.body, false);
});
test("image preview rejects upstream URLs and a failed read can be retried", async () => {
  let attempts = 0;
  const client = new IllustrationClient(async () => ({ success: true, data: { url: ++attempts === 1 ? "https://upstream.example/image.png" : "blob:local-image" } }));
  const failed = client.acquirePreview("p", "a");
  await assert.rejects(failed.url, /预览不可用/); failed.release();
  const next = client.acquirePreview("p", "a");
  assert.equal(await next.url, "blob:local-image"); assert.equal(attempts, 2); next.release();
});
test("shared thumbnails are acquired once and released only after their last viewer", async () => {
  const calls = [];
  const client = new IllustrationClient(async (command, args) => { calls.push({ command, args }); return { success: true, data: { url: `blob:${args.thumbnail ? "thumbnail" : "original"}` } }; });
  const first = client.acquirePreview("p", "a", true), second = client.acquirePreview("p", "a", true), original = client.acquirePreview("p", "a");
  assert.deepEqual(await Promise.all([first.url, second.url, original.url]), ["blob:thumbnail", "blob:thumbnail", "blob:original"]);
  assert.equal(calls.length, 2); first.release(); first.release();
  assert.equal(calls.length, 2); second.release();
  assert.equal(calls[2].command, "illustration_release_asset_url"); assert.equal(calls[2].args.thumbnail, true);
  original.release(); assert.equal(calls[3].args.thumbnail, false);
});
test("closing an image while it loads releases its returned URL without retaining it", async () => {
  const calls = []; let complete;
  const pending = new Promise(resolve => { complete = resolve; });
  const client = new IllustrationClient(async (command, args) => { calls.push({ command, args }); return command === "illustration_asset_url" ? pending : { success: true }; });
  const image = client.acquirePreview("p", "a"); image.release();
  assert.equal(calls.length, 1); complete({ success: true, data: { url: "blob:late" } });
  await image.url;
  assert.equal(calls.length, 2); assert.equal(calls[1].args.url, "blob:late");
});
test("returning to a still-loading image reuses the pending URL and keeps its lease", async () => {
  const calls = []; let complete;
  const pending = new Promise(resolve => { complete = resolve; });
  const client = new IllustrationClient(async (command, args) => { calls.push(command); return command === "illustration_asset_url" ? pending : { success: true }; });
  const first = client.acquirePreview("p", "a"); first.release();
  const returned = client.acquirePreview("p", "a"); complete({ success: true, data: { url: "blob:still-needed" } });
  await returned.url; assert.equal(calls.length, 1); returned.release(); assert.equal(calls.length, 2);
});
test("model save preserves explicit capability metadata but selection never copies provider edit suffixes", () => {
  const capability = { generationModelId: "remote-gen", editModelId: "remote-edit", maxReferences: 5, sizes: [{ ratio: "3:4", size: "1152x1536" }], evidence: "explicit-provider-metadata" };
  const choice = remoteGenerationChoice("remote-gen", [{ id: "remote-gen", imageCapability: capability }]);
  assert.equal(choice.editModelId, "remote-gen"); assert.deepEqual(choice.imageCapability, capability);
  const config = imageModelConfig({ name: "图像", baseUrl: "http://localhost/v1", apiKey: "", generationModelId: "remote-gen", editModelId: "remote-edit", timeout: 300 }, "saved-model", capability);
  assert.equal(config.id, "saved-model"); assert.deepEqual(config.imageCapability, capability);
  assert.deepEqual(storedImageCapability({ configJson: JSON.stringify({ imageCapability: capability }) }), capability);
  assert.equal(remoteGenerationChoice("manual-model", []).imageCapability, null);
  assert.equal(imageModelConfig({}, "saved-model", null).imageCapability, null);
});
test("upload sends bytes for server validation without decoding another full image in the UI", async () => {
  let request;
  const client = new IllustrationClient(async (command, args) => {
    if (command === "illustration_pick_image") return { success: true, data: { name: "reference.png", mimeType: "image/png", contentBase64: "cGl4ZWxz" } };
    request = args; return { success: true, data: { asset: { id: "imported" } } };
  });
  assert.equal((await client.importImage("p", "cover", null)).id, "imported");
  assert.equal(request.body.contentBase64, "cGl4ZWxz"); assert.equal(request.body.width, undefined); assert.equal(request.body.height, undefined);
});
test("native save cancellation is not reported as a successful save", async () => {
  const client = new IllustrationClient(async () => ({ success: true, data: { saved: false } }));
  assert.equal(await client.save("p", "a"), false);
});
test("abandoning an unknown job uses the explicit abandon route without resubmitting it", async () => {
  const calls = [];
  const client = new IllustrationClient(async (command, args) => { calls.push({ command, args }); return { success: true, data: { job: { id: "unknown-job" }, deletedJobIds: ["unknown-job"], deletedPromptDraftIds: [] } }; });
  await client.abandon("project", "unknown-job");
  assert.equal(calls.length, 1); assert.equal(calls[0].args.method, "POST");
  assert.equal(calls[0].args.path, "/api/projects/project/illustrations/jobs/unknown-job/abandon");
});
test("bridge errors retain their user-facing explanation", () => {
  assert.throws(() => unwrapBridge({ success: false, error: { message: "图片仍被引用" } }), /图片仍被引用/);
});
test("manual insertion offsets respect UTF-8 boundaries including emoji and blank lines", () => {
  const text = "第一段🙂。\n\n第二段。\n末段";
  const items = paragraphPositions(text);
  assert.equal(items.map(item => item.text).join(""), text);
  for (const item of items) assert.doesNotThrow(() => new TextDecoder("utf-8", { fatal: true }).decode(new TextEncoder().encode(text).slice(0, item.afterByte)));
  assert.equal(items.at(-1).afterByte, new TextEncoder().encode(text).length);
});
const workspace = { characters: { items: [], page: 1, pageSize: 5, total: 0, totalPages: 1 }, characterIndex: [], assets: [], models: [], scenes: [], jobs: [] };
const inertClient = new IllustrationClient(async () => { throw new Error("rendering must not invoke a provider"); });
const generationProps = { projectId: "p", purpose: "cover", targetId: null, title: "封面", workspace, client: inertClient, onRefresh: async () => {}, onJob: () => {}, onCharacterQuery: () => {}, onOpenCharacter: () => {} };
test("actual text-to-image component renders all four style options", () => {
  const html = renderToStaticMarkup(createElement(GenerationPanel, generationProps));
  for (const text of ["真人", "3D", "中国国漫 3D、人物与场景统一渲染", "日漫", "韩漫", "提示词默认模型", "一键生成提示词"]) assert.ok(html.includes(text));
  assert.match(html, /<legend>画面风格<\/legend>/);
});
test("a manually entered prompt enables saving before one-click drafting", () => {
  const html = renderToStaticMarkup(createElement(GenerationPanel, {
    ...generationProps,
    workspace: { ...workspace, models: [{ id: "image", name: "图像模型", generationModelId: "image", editModelId: "image" }] },
    savedDraft: { modelId: "image", effectivePrompt: "手动输入的提示词" },
  }));
  assert.match(html, /保存提示词修订/);
  assert.doesNotMatch(html, /<button type="button" disabled="">保存提示词修订/);
});
test("portrait assets expose one primary marker and explicit set or clear actions", () => {
  const html = renderToStaticMarkup(createElement(AssetLibrary, { assets: [portrait("a1", "a"), portrait("a2", "a")], client: inertClient, primaryPortraitId: "a1", onSetPrimaryPortrait: async () => {}, onRemove: async () => {} }));
  assert.equal((html.match(/ri-primary-portrait-badge/g) ?? []).length, 1);
  assert.ok(html.includes("取消主立绘")); assert.ok(html.includes("设为主立绘"));
});
test("asset cards retain recorded generation models for old images and enrich current names", () => {
  const legacy = { ...portrait("legacy", "a"), provenance: { origin: "generation", modelId: "legacy-local-model" } };
  const generated = { ...portrait("generated", "a"), provenance: { origin: "generation", modelId: "current-local-model", provider: { remoteModelId: "provider/image-v2" } } };
  const uploaded = { ...portrait("uploaded", "a"), provenance: { origin: "import", imported: true } };
  const models = [{ id: "current-local-model", name: "当前生图模型", generationModelId: "provider/image-v2", editModelId: "provider/image-v2-edit" }];
  const html = renderToStaticMarkup(createElement(AssetLibrary, { assets: [legacy, generated, uploaded], client: inertClient, models, onRemove: async () => {} }));
  assert.match(html, /生图模型：legacy-local-model/);
  assert.match(html, /生图模型：当前生图模型 · provider\/image-v2/);
  assert.match(html, /来源：上传图片/);
  assert.equal(assetModelInfo(legacy).label, "生图模型：legacy-local-model");
});
test("the current character exposes its active jobs beside a disabled generation button", () => {
  const jobs = [
    { id: "pending-a", status: "sent", createdAt: 100, request: { purpose: "character", targetId: "a" } },
    { id: "pending-b", status: "sent", createdAt: 101, request: { purpose: "character", targetId: "b" } },
  ];
  const html = renderToStaticMarkup(createElement(GenerationPanel, {
    ...generationProps, purpose: "character", targetId: "a", title: "角色甲", workspace: { ...workspace, jobs },
  }));
  assert.match(html, /aria-label="当前对象生成任务"/);
  assert.match(html, /角色甲 · 1 项正在后台生成/);
  assert.match(html, /正在生成，等待图像模型返回/);
  assert.match(html, /disabled="">正在生成（1）<\/button>/);
  assert.ok(!html.includes("pending-b"));
});
test("returning to a completed character shows its saved result status instead of a stale busy message", () => {
  const html = renderToStaticMarkup(createElement(GenerationPanel, {
    ...generationProps, purpose: "character", targetId: "a", title: "角色甲",
    workspace: { ...workspace, jobs: [{ id: "done-a", status: "succeeded", createdAt: 100, request: { purpose: "character", targetId: "a" } }] },
  }));
  assert.match(html, /生成完成，图片已保存到下方资产库/);
  assert.ok(!html.includes("项正在后台生成"));
});
test("actual image-to-image component has no style selector and exposes references", () => {
  const initialJob = { id: "j", request: { mode: "image_to_image", styleId: null, effectivePrompt: "原图编辑", referenceAssetIds: [], participantCharacterIds: [] } };
  const html = renderToStaticMarkup(createElement(GenerationPanel, { ...generationProps, initialJob }));
  assert.doesNotMatch(html, /<legend>画面风格<\/legend>/); assert.ok(html.includes("上传参考图")); assert.ok(html.includes("沿用参考图片的风格"));
});
test("image model form exposes both bindings and no chat-generation tuning fields", () => {
  const html = renderToStaticMarkup(createElement(ModelEditor, { client: inertClient, onChanged: () => {} }));
  for (const text of ["文生图模型 ID", "图生图模型 ID", "获取图像模型列表", "连接测试不会生成图片", "默认图像模型"]) assert.ok(html.includes(text));
  assert.doesNotMatch(html, /思考深度|Temperature|Max Tokens|重试间隔/); assert.match(html, /type="password"/);
});
test("unknown tasks offer an explicit review action and long histories are paginated", () => {
  const jobs = Array.from({ length: 11 }, (_, index) => ({ id: `job-${index}`, status: "unknown", request: { purpose: "cover", mode: "text_to_image", effectivePrompt: "测试提示词" } }));
  const html = renderToStaticMarkup(createElement(JobHistory, { jobs, projectId: "p", client: inertClient, onRefresh: async () => {}, onReuse: () => {} }));
  assert.equal((html.match(/<article/g) ?? []).length, 10); assert.ok(html.includes("核查后放弃")); assert.ok(html.includes("共 11 项"));
  assert.ok(html.includes("请先核对中转端记录与资产库"));
});

const overviewJob = (id, status, createdAt = 1) => ({ id, status, createdAt, projectId: `project-${id}`, projectName: `项目 ${id}`, purpose: "cover", targetId: null, assetId: status === "succeeded" ? `asset-${id}` : null, error: null, updatedAt: createdAt });
test("background progress establishes a quiet history baseline and reports each new result once", () => {
  let snapshot = background.updateBackgroundJobs(background.initialBackgroundJobs(), [overviewJob("old", "succeeded"), overviewJob("current", "running", 2)]);
  assert.deepEqual(snapshot.unreadIds, []);
  assert.equal(snapshot.jobs[0].id, "current");
  snapshot = background.updateBackgroundJobs(snapshot, [overviewJob("old", "succeeded"), overviewJob("current", "succeeded", 2)]);
  assert.deepEqual(snapshot.unreadIds, ["current"]);
  snapshot = background.updateBackgroundJobs({ ...snapshot, unreadIds: [] }, snapshot.jobs);
  assert.deepEqual(snapshot.unreadIds, []);
  snapshot = background.updateBackgroundJobs(snapshot, [...snapshot.jobs, overviewJob("failed", "failed", 3)]);
  assert.deepEqual(snapshot.unreadIds, ["failed"]);
});

test("only active image jobs use frequent polling; unknown results do not repeatedly query fast", () => {
  assert.equal(background.backgroundJobPollDelay([]), 15_000);
  assert.equal(background.backgroundJobPollDelay([overviewJob("unknown", "unknown")]), 15_000);
  for (const status of ["queued", "sent", "running"]) assert.equal(background.backgroundJobPollDelay([overviewJob("active", status)]), 2_500);
});

test("background polling coalesces submissions during a read and stops observing late responses", async () => {
  const pending = [], scheduled = [], received = [];
  let reads = 0;
  const poller = new background.BackgroundJobPoller(
    () => { reads++; return new Promise(resolve => pending.push(resolve)); },
    jobs => received.push(jobs),
    error => { throw error; },
    { schedule: (callback, delay) => { scheduled.push({ callback, delay }); return scheduled.length; }, clear: () => {} },
  );
  poller.start();
  await poller.refresh(); await poller.refresh();
  assert.equal(reads, 1);
  pending.shift()([overviewJob("active", "running")]);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(reads, 2); assert.equal(received.length, 1);
  pending.shift()([overviewJob("active", "succeeded")]);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(scheduled.at(-1).delay, 15_000);
  scheduled.at(-1).callback();
  poller.stop();
  pending.shift()([overviewJob("later", "succeeded")]);
  await new Promise(resolve => setImmediate(resolve));
  assert.equal(received.length, 2); assert.equal(scheduled.length, 1);
});
