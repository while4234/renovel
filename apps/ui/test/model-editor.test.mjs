import assert from "node:assert/strict";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import test from "node:test";
import { build } from "esbuild";

const root = fileURLToPath(new URL("../../..", import.meta.url));
const compiled = await build({ absWorkingDir: root, entryPoints: ["apps/ui/src/illustrations/model-state.ts"], bundle: true, platform: "node", format: "esm", write: false });
const state = await import(`data:text/javascript;base64,${Buffer.from(compiled.outputFiles[0].text).toString("base64")}`);
const capabilityBundle = await build({ absWorkingDir: root, entryPoints: ["apps/ui/src/model-capabilities.ts"], bundle: true, platform: "node", format: "esm", write: false });
const capabilities = await import(`data:text/javascript;base64,${Buffer.from(capabilityBundle.outputFiles[0].text).toString("base64")}`);

test("Grok model families expose their documented reasoning ranges", () => {
  assert.deepEqual(capabilities.inferModelCapability("custom", "grok-4.7", "openai_responses").reasoningOptions, ["default", "low", "medium", "high", "xhigh"]);
  assert.deepEqual(capabilities.inferModelCapability("ai2api", "grok-4.5", "openai_chat_completions").reasoningOptions, ["default", "low", "medium", "high"]);
  assert.deepEqual(capabilities.inferModelCapability("ai2api", "grok-4.3", "openai_chat_completions").reasoningOptions, ["default", "none", "low", "medium", "high"]);
  assert.equal(capabilities.inferModelCapability("ai2api", "grok-build-0.1", "openai_chat_completions").reasoningSupported, false);
  assert.equal(capabilities.inferModelCapability("ai2api", "grok-4.2", "openai_chat_completions").reasoningSupported, false);
});

test("MiMo V2 aliases expose the documented reasoning values and exclude speech siblings", () => {
  const current = capabilities.inferModelCapability("custom", "proxy/mimo-v2,6-fast", "openai_responses");
  assert.deepEqual(current.reasoningOptions, ["default", "none", "minimal", "low", "medium", "high", "xhigh", "max", "ultra"]);
  assert.match(current.reasoningHint, /minimal/);
  assert.equal(capabilities.inferModelCapability("custom", "mimo-v2.5-pro-compat", "openai_chat_completions").reasoningSupported, true);
  assert.equal(capabilities.inferModelCapability("custom", "mimo-v2.5-asr", "openai_chat_completions").reasoningSupported, false);
  assert.equal(capabilities.inferModelCapability("custom", "mimo-v2.5-tts-voiceclone", "openai_chat_completions").reasoningSupported, false);
});

test("image bindings follow the exact selected ID until explicitly overridden", () => {
  let form = state.changeGenerationBinding(state.newModelForm(), "vendor:gpt-image-2");
  assert.equal(form.editModelId, "vendor:gpt-image-2");
  form = state.changeEditBinding(form, "independent-edit-id");
  form = state.changeGenerationBinding(form, "next-generation-id");
  assert.equal(form.editModelId, "independent-edit-id");
  const reopened = state.modelFormFromRecord(state.modelConfig(form, "saved", null));
  assert.equal(reopened.editModelFollowsGeneration, false);
  assert.equal(reopened.editModelId, "independent-edit-id");
  const following = state.followGenerationBinding(reopened);
  assert.equal(following.editModelId, "next-generation-id");
  assert.equal(following.editModelFollowsGeneration, true);
});

test("legacy distinct IDs and a manually entered equal ID never resume following on reopen", () => {
  const saved = { provider: "custom_image", model: "gen", generationModelId: "gen", editModelId: "edit" };
  assert.equal(state.modelFormFromRecord(saved).editModelFollowsGeneration, false);
  assert.equal(state.modelFormFromRecord({ ...saved, editModelId: "" }).editModelFollowsGeneration, false);
  const manualSame = state.changeEditBinding(state.changeGenerationBinding(state.newModelForm(), "gen"), "gen");
  const reopened = state.modelFormFromRecord(state.modelConfig(manualSame, "saved", null));
  assert.equal(reopened.editModelFollowsGeneration, false);
  assert.equal(state.changeGenerationBinding(reopened, "changed").editModelId, "gen");
});

test("generation-only output evidence survives same-ID defaults and independent edit selection", () => {
  const metadata = { modelId: "vendor:new-image", generationModelId: "vendor:new-image", editModelId: null, maxReferences: 0,
    sizes: [{ ratio: "1:1", size: "1024x1024", width: 1024, height: 1024 }], acceptedMediaTypes: ["image/png"], evidence: "explicit-provider-metadata" };
  const candidates = [{ id: metadata.modelId, imageCapability: metadata }];
  let form = state.changeGenerationBinding(state.newModelForm(), metadata.modelId);
  let selected = state.matchingImageCapability(form, candidates, null);
  let config = state.modelConfig(form, "", selected);
  assert.deepEqual(config.imageCapability, metadata, "same-ID default must keep image output evidence");
  assert.equal(config.editModelId, metadata.modelId);
  assert.equal(config.imageCapability.editModelId, null, "must not invent upstream edit support");
  form = state.changeEditBinding(form, "vendor:independent-edit");
  selected = state.matchingImageCapability(form, candidates, null);
  config = state.modelConfig(form, "saved", selected);
  assert.equal(config.editModelId, "vendor:independent-edit");
  assert.deepEqual(config.imageCapability, metadata, "independent edits must not remove generation evidence");
  const reopened = state.modelFormFromRecord(config);
  assert.deepEqual(state.matchingImageCapability(reopened, [], state.storedImageCapability(config)), metadata);
  const changedGeneration = state.changeGenerationBinding(reopened, "vendor:other-image");
  assert.equal(state.matchingImageCapability(changedGeneration, candidates, metadata), null, "stale evidence must not transfer to another generation model");
  assert.equal(changedGeneration.editModelId, "vendor:independent-edit");
});

test("reviewed generation-only profiles leave following edits empty and resume following on another model", () => {
  const cap = { modelId: 'z-image-turbo', generationModelId: 'z-image-turbo', editModelId: null, maxReferences: 0, profile: { model: 'z-image-turbo' } };
  let form = state.changeGenerationBinding(state.newModelForm(), cap.modelId, cap);
  assert.equal(form.editModelId, '');
  assert.equal(form.editModelFollowsGeneration, true);
  form = state.modelFormFromRecord(state.modelConfig(form, 'saved', cap));
  assert.equal(form.editModelFollowsGeneration, true, 'empty automatic edit remains automatic after reload');
  assert.equal(state.changeGenerationBinding(form, 'nano-banana-2', cap).editModelId, 'nano-banana-2', 'stale profile cannot suppress another model');
  const manual = state.changeEditBinding(form, 'independent-edit');
  assert.equal(state.changeGenerationBinding(manual, cap.modelId, cap).editModelId, 'independent-edit');
  assert.equal(state.followGenerationBinding(manual, cap).editModelId, '');
  assert.equal(state.remoteGenerationChoice(cap.modelId, [{ id: cap.modelId, imageCapability: cap }]).editModelId, '');
  const manualEmpty = state.changeEditBinding(form, '');
  assert.equal(state.modelFormFromRecord(state.modelConfig(manualEmpty, 'saved', cap)).editModelFollowsGeneration, false);
});

test("reviewed GPT 2.5 metadata remains evidence without choosing its companion edit ID", () => {
  const generation = "openai-codex-oauth:gpt-image-2.5-flare", edit = "openai-codex-oauth:gpt-image-2.5-flare-i2i";
  const metadata = { modelId: generation, generationModelId: generation, editModelId: edit, maxReferences: 16, evidence: "ai2api-reviewed-2026-10-24" };
  const candidates = [{ id: generation, imageCapability: metadata }];
  let form = state.changeGenerationBinding(state.newModelForm(), generation);
  let config = state.modelConfig(form, "", state.matchingImageCapability(form, candidates, null));
  assert.equal(config.editModelId, generation);
  assert.deepEqual(config.imageCapability, metadata);
  form = state.changeEditBinding(form, edit);
  config = state.modelConfig(form, "saved", state.matchingImageCapability(form, candidates, metadata));
  assert.equal(config.editModelId, edit);
  assert.deepEqual(config.imageCapability, metadata);
  assert.equal(state.matchingImageCapability(form, [{ id: generation, imageCapability: { ...metadata, modelId: "different-real-id" } }], null), null);
});

test("text round trip preserves parameters, protocol and credential reference while masking stays out of inputs", () => {
  const saved = { provider: "custom", protocol: "openai_responses", name: "文本", model: "gpt-6", baseUrl: "http://localhost/v1", apiKey: "••••••••", credentialRef: "credential-test", temperature: 0.35, maxTokens: 96000, timeout: 480, retryDelaySeconds: 17, reasoning: "high" };
  const config = state.modelConfig(state.modelFormFromRecord(saved), "saved", null);
  for (const field of ["provider", "protocol", "temperature", "maxTokens", "timeout", "retryDelaySeconds", "reasoning", "credentialRef"]) assert.equal(config[field], saved[field]);
  assert.equal(config.apiKey, "");
  for (const field of ["generationModelId", "editModelId", "imageCapability"]) assert.equal(field in config, false);
  const image = state.modelConfig(state.newModelForm(), "", null);
  for (const field of ["temperature", "maxTokens", "reasoning", "retryDelaySeconds"]) assert.equal(field in image, false);
});

test("prompt cache settings stay internal and are not exposed by the editor payload", () => {
  const saved = {
    provider: "ai2api",
    protocol: "openai_responses",
    model: "gpt-5.6-sol",
    configJson: JSON.stringify({
      promptCacheCapability: "ai2api_codex",
      promptCacheLayout: "stable_system_v2",
      promptCacheScopeId: "codex-pool-a",
    }),
  };
  const form = state.modelFormFromRecord(saved);
  assert.equal(form.promptCacheCapability, "ai2api_codex");
  assert.equal(form.promptCacheLayout, "stable_system_v2");
  assert.equal(form.promptCacheScopeId, "codex-pool-a");
  const config = state.modelConfig(form, "saved", null);
  assert.equal("promptCacheCapability" in config, false);
  assert.equal("promptCacheLayout" in config, false);
  assert.equal("promptCacheScopeId" in config, false);
});

test("prompt cache controls are absent from the shared and illustration model editors", async () => {
  const [app, editor] = await Promise.all([
    readFile(new URL("../src/App.tsx", import.meta.url), "utf8"),
    readFile(new URL("../src/illustrations/model-editor.tsx", import.meta.url), "utf8"),
  ]);
  assert.doesNotMatch(app, /Prompt Cache 能力|Prompt Cache Prompt 布局|Prompt Cache Scope/);
  assert.doesNotMatch(editor, /Prompt Cache 能力|Prompt Cache Prompt 布局|Prompt Cache Scope/);
});

test("both retained catalog actions route all model kinds into the shared editor", async () => {
  const source = await readFile(new URL("../public/workbench/assets/ModelManagement-CGJkAAxC.js", import.meta.url), "utf8");
  const actions = source.match(/Z=\(\)=>\{window\.__RENOVEL_REFRESH_MODELS__=q;window\.__RENOVEL_OPEN_MODEL_EDITOR__\(\{provider:"custom"\}\)\},Q=a=>\{window\.__RENOVEL_REFRESH_MODELS__=q;window\.__RENOVEL_OPEN_MODEL_EDITOR__\(\{modelId:a.id,provider:a.provider\}\)\}/)?.[0];
  assert.ok(actions, "new and edit must both replace the old popup");
  const calls = [], context = { window: { __RENOVEL_OPEN_MODEL_EDITOR__: input => calls.push(input) }, q() {} };
  vm.runInNewContext(`const ${actions}; Z(); Q({id:'text-id',provider:'custom'}); Q({id:'image-id',provider:'custom_image'});`, context);
  assert.deepEqual(JSON.parse(JSON.stringify(calls)), [{ provider: "custom" }, { modelId: "text-id", provider: "custom" }, { modelId: "image-id", provider: "custom_image" }]);
});

test("shared editor reasoning overrides a stale legacy selection while legacy callers retain their fallback", async () => {
  const source = await readFile(new URL("../src/workbench-bridge.ts", import.meta.url), "utf8");
  const start = source.indexOf('case "create_ai_model":'), end = source.indexOf('case "export_desktop_bundle":', start);
  assert.ok(start > 0 && end > start);
  const calls = [], context = {
    record: value => value ?? {}, stringValue: value => String(value ?? ""), result: value => value,
    reasoningFromLegacyEditor: () => "max", modelCreate: async (data, id) => { calls.push({ data, id }); return data; },
  };
  vm.runInNewContext(`globalThis.invoke=async(command,value)=>{switch(command){${source.slice(start,end)}}};`, context);
  await context.invoke('create_ai_model', { data: { reasoning: 'high' } });
  await context.invoke('update_ai_model', { id: 'saved', data: { reasoning: 'default' } });
  await context.invoke('create_ai_model', { data: {} });
  assert.deepEqual(calls.map(call => call.data.reasoning), ['high', 'default', 'max']);
  assert.equal(calls[1].id, 'saved');
});

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || "playwright")); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }

const longId = "provider-a:" + "very-long-model-identifier-".repeat(14);
function compareOcclusionPixels(before, after, roundedBorders) {
  if (before.width !== after.width || before.height !== after.height) return { equal: false, reason: 'dimensions' };
  let changed = 0, unexpected = 0;
  const onRoundedBorder = (x, y) => roundedBorders.some(border => {
    const { left, top, right, bottom, radius, borderWidth } = border;
    const cx = x < left + radius ? left + radius : x > right - radius ? right - radius : null;
    const cy = y < top + radius ? top + radius : y > bottom - radius ? bottom - radius : null;
    return cx !== null && cy !== null && Math.abs(Math.hypot(x - cx, y - cy) - (radius - borderWidth / 2)) <= 1.5;
  });
  for (let offset = 0; offset < before.data.length; offset += 4) {
    if ([0, 1, 2, 3].every(channel => before.data[offset + channel] === after.data[offset + channel])) continue;
    changed++;
    const oneLevelRgb = before.data[offset + 3] === after.data[offset + 3] && [0, 1, 2].every(channel => Math.abs(before.data[offset + channel] - after.data[offset + channel]) <= 1);
    const pixel = offset / 4;
    if (!oneLevelRgb || !onRoundedBorder(pixel % before.width + 0.5, Math.floor(pixel / before.width) + 0.5)) unexpected++;
  }
  // Repeated screenshots of an unchanged GPU frame can differ by 1 RGB level
  // at two rounded option-border pixels. Interior/text pixels remain exact.
  return { equal: unexpected === 0 && changed <= 8, changedPixels: changed, unexpectedPixels: unexpected, maximumAllowedCornerPixels: 8 };
}

test('occlusion comparison tolerates only bounded one-level rounded-border rasterization', () => {
  const before = { width: 20, height: 20, data: new Uint8ClampedArray(20 * 20 * 4).fill(100) };
  const after = { ...before, data: before.data.slice() }, borders = [{ left: 0, top: 0, right: 20, bottom: 20, radius: 8, borderWidth: 1 }];
  after.data[(2 * 20 + 2) * 4]++;
  assert.equal(compareOcclusionPixels(before, after, borders).equal, true);
  after.data[(2 * 20 + 2) * 4]++;
  assert.equal(compareOcclusionPixels(before, after, borders).equal, false, 'two RGB levels at a border are not accepted');
  after.data.set(before.data); after.data[(10 * 20 + 10) * 4]++;
  assert.equal(compareOcclusionPixels(before, after, borders).equal, false, 'even one RGB level in the interior is not accepted');
  after.data.set(before.data);
  for (const [x, y] of [[2,2],[3,1],[4,1],[5,0],[6,0],[7,0],[12,0],[13,0],[14,0]]) after.data[(y * 20 + x) * 4]++;
  const tooManyCorners = compareOcclusionPixels(before, after, borders);
  assert.equal(tooManyCorners.unexpectedPixels, 0);
  assert.equal(tooManyCorners.equal, false, 'more than eight changed pixels cannot be hidden by the border exception');
});

const pickerWallpaper = 'data:image/svg+xml,' + encodeURIComponent('<svg xmlns="http://www.w3.org/2000/svg" width="1200" height="900"><defs><linearGradient id="sky"><stop stop-color="#4c6798"/><stop offset=".5" stop-color="#d49066"/><stop offset="1" stop-color="#365f65"/></linearGradient></defs><rect width="1200" height="900" fill="url(#sky)"/><path d="M0 610L260 170L590 640L780 280L1200 570V900H0Z" fill="#314b68"/><circle cx="870" cy="195" r="90" fill="#f5daa0"/><path d="M0 760L1200 470M0 800L1200 510" stroke="#d6d7bd" stroke-width="12"/><path d="M280 0V900M620 0V900M1020 0V900" stroke="#ad7c70" stroke-width="20"/></svg>');
async function renderEditor(t, { framed = false, nested = false } = {}) {
  const fixture = `
import React from 'react';
import {createRoot} from 'react-dom/client';
import {ModelEditor} from './apps/ui/src/illustrations/model-editor';
import {IllustrationClient} from './apps/ui/src/illustrations/client';
import {applySelection} from './packages/skin/src/apply';
import {DAY_TOKENS,NIGHT_TOKENS} from './packages/skin/src/model';
import {installSkinStyles} from './packages/skin/src/runtime';
installSkinStyles(document,Boolean(window.frameElement));
window.compareOcclusionPixels=${compareOcclusionPixels.toString()};
window.setPickerTheme=(mode,tone='dark')=>applySelection(document,{schemaVersion:1,mode,customSkinId:mode==='custom'?'picker-fixture':null,updatedAt:0},mode==='custom'?{
 id:'picker-fixture',tone,tokens:{...(tone==='light'?DAY_TOKENS:NIGHT_TOKENS),background:tone==='light'?'#eef5f8':'#192632',surface:tone==='light'?'#fbf5f0':'#304354',surfaceMuted:tone==='light'?'#e8ded4':'#41566a'}
}:null,mode==='custom'&&!window.frameElement?${JSON.stringify(pickerWallpaper)}:undefined);
window.setPickerTheme('dark');
window.calls=[];
window.models=[
 {id:'text',name:'文本',provider:'custom',protocol:'openai_responses',model:'gpt-6',baseUrl:'http://localhost/v1',apiKey:'••••••••',credentialRef:'text-secret-ref',temperature:0.35,maxTokens:96000,timeout:480,retryDelaySeconds:17,reasoning:'high',reasoningSupported:true,reasoningOptions:['default','low','high','max']},
 {id:'image',name:'图像',provider:'custom_image',protocol:'openai_images',model:'gpt-image-2',generationModelId:'gpt-image-2',editModelId:'manual-edit',baseUrl:'http://localhost/v1',timeout:300}
];
window.remote=[{id:'gpt-image-2',imageCapability:{generationModelId:'gpt-image-2',editModelId:'gpt-image-2-i2i'}},{id:'other-model'}, {id:${JSON.stringify(longId)},group:'full list'}];
const client=new IllustrationClient(async(command,args)=>{
 window.calls.push({command,args});
 if(command==='list_ai_models')return {models:window.models};
 if(command==='get_global_defaults')return {defaults:{}};
 if(command==='get_ai_models')return window.remote;
 if(command==='test_ai_connection')return {success:true,message:'连接成功',latencyMs:1};
 if(command==='create_ai_model'||command==='update_ai_model'){
  const model={...args.data,id:args.id||'created'};window.models=window.models.filter(item=>item.id!==model.id).concat(model);return {model};
 }
 throw Error('Unexpected command '+command);
},null);
let mounted;
window.mountModel=(props={})=>{mounted?.unmount();mounted=createRoot(document.getElementById('root'));mounted.render(<ModelEditor {...props} client={client} onChanged={()=>{}}/>);};
if(document.getElementById('root'))window.mountModel({modelId:'image'});
`;
  const bundle = await build({ absWorkingDir: root, stdin: { contents: fixture, loader: "tsx", resolveDir: root }, bundle: true, platform: "browser", format: "iife", write: false, define: { "process.env.NODE_ENV": '"production"' } });
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage();
  page.setDefaultTimeout(10000);
  // Match entry.tsx's native-shell overlay dimensions so its scrolling
  // content remains inside the viewport instead of growing off-screen.
  const shell = '<!doctype html><html><body style="margin:0"><section class="renovel-illustrations" style="inset:0;width:100%;height:100dvh;visibility:visible"><div class="ri-overlay-content"><div id="root"></div></div></section></body></html>';
  let target = page, parentFrame;
  if (framed) {
    await page.setContent('<!doctype html><html><body style="margin:0"><iframe class="novel-workbench-frame" style="position:absolute;left:64px;top:38px;width:calc(100% - 96px);height:calc(100% - 74px);border:4px solid #657080" srcdoc="<!doctype html><html><body></body></html>"></iframe></body></html>');
    target = await (await page.locator('iframe').elementHandle()).contentFrame();
    if (nested) {
      parentFrame = target;
      await parentFrame.setContent('<!doctype html><html><body style="margin:0"><iframe style="position:absolute;left:16px;top:22px;width:calc(100% - 36px);height:calc(100% - 42px);border:3px solid #657080" srcdoc="<!doctype html><html><body></body></html>"></iframe></body></html>');
      target = await (await parentFrame.locator('iframe').elementHandle()).contentFrame();
    }
    await target.setContent(shell);
    await page.addScriptTag({ content: bundle.outputFiles[0].text });
  } else await page.setContent(shell);
  for (const file of ["styles.css", "model-editor.css"]) await target.addStyleTag({ content: await readFile(new URL(`../src/illustrations/${file}`, import.meta.url), "utf8") });
  await target.addScriptTag({ content: bundle.outputFiles[0].text });
  await target.waitForFunction(() => !document.querySelector('.ri-model-fields').disabled);
  return framed ? { page, frame: target, parentFrame } : page;
}

test("rendered picker refresh is selection-neutral and manual overrides survive save and reopen", { skip: !chromium }, async t => {
  const page = await renderEditor(t);
  const genInput = page.locator('.ri-model-picker').nth(0).locator('textarea'), editInput = page.locator('.ri-model-picker').nth(1).locator('textarea');
  await page.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  assert.equal(await genInput.inputValue(), 'gpt-image-2'); assert.equal(await editInput.inputValue(), 'manual-edit');
  const picker = page.locator('.ri-model-picker').first();
  await picker.getByRole('button', { name: '查看完整模型列表（3）' }).click();
  const dropdown = page.locator('.ri-model-dropdown');
  assert.equal(await dropdown.getByRole('option').count(), 3);
  await dropdown.getByRole('searchbox').fill('other');
  assert.equal(await dropdown.getByRole('option').count(), 1);
  assert.equal(await genInput.inputValue(), 'gpt-image-2');
  await dropdown.getByRole('button', { name: '查看全部（3）' }).click();
  assert.equal(await dropdown.getByRole('option').count(), 3);
  await dropdown.getByRole('option').filter({ hasText: 'other-model' }).click();
  assert.equal(await dropdown.count(), 0, 'selecting a model closes the dropdown');
  assert.equal(await editInput.inputValue(), 'manual-edit');
  await page.getByRole('button', { name: '恢复跟随文生图 ID' }).click();
  assert.equal(await editInput.inputValue(), 'other-model');
  await genInput.fill('gpt-image-2');
  assert.equal(await editInput.inputValue(), 'gpt-image-2', 'never append metadata i2i suffix');
  await editInput.fill('temporary-manual-id');
  await editInput.fill('gpt-image-2'); // Explicit equal-ID edit still leaves follow mode.
  await page.getByRole('button', { name: '保存模型', exact: true }).click();
  await page.getByText('图像模型配置已保存。', { exact: true }).waitFor();
  await page.evaluate(() => window.mountModel({ modelId: 'image' }));
  await page.getByText('图生图 ID 已独立设置：', { exact: false }).waitFor();
  await page.locator('.ri-model-picker').first().locator('textarea').fill('after-reopen');
  assert.equal(await page.locator('.ri-model-picker').nth(1).locator('textarea').inputValue(), 'gpt-image-2');
  assert.equal(await page.locator('datalist').count(), 0);
  assert.equal(await page.evaluate(() => window.calls.some(call => call.command === 'illustration_request')), false);
});

test("rendered text editor keeps all text parameters and a blank saved key through test and save", { skip: !chromium }, async t => {
  const page = await renderEditor(t);
  await page.evaluate(() => window.mountModel({ modelId: 'text' }));
  await page.getByRole('heading', { name: '编辑文本模型' }).waitFor();
  assert.equal(await page.getByLabel('文本协议').inputValue(), 'openai_responses');
  assert.equal(await page.getByLabel('思考深度').inputValue(), 'high');
  assert.equal(await page.getByLabel('Temperature', { exact: true }).inputValue(), '0.35');
  assert.equal(await page.getByLabel('Max Tokens', { exact: true }).inputValue(), '96000');
  assert.equal(await page.getByLabel('超时（秒）', { exact: true }).inputValue(), '480');
  assert.equal(await page.getByLabel('重试间隔（秒）', { exact: true }).inputValue(), '17');
  assert.equal(await page.locator('input[type=password]').inputValue(), '');
  assert.equal(await page.getByLabel('服务提供商', { exact: false }).locator('option[value=custom_image]').count(), 0);
  await page.getByRole('button', { name: '获取模型列表', exact: true }).click();
  await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  assert.equal(await page.locator('.ri-model-picker textarea').inputValue(), 'gpt-6');
  await page.getByRole('button', { name: '测试连接', exact: true }).click();
  await page.getByText('连接成功 · 1ms', { exact: true }).waitFor();
  await page.getByRole('button', { name: '保存模型', exact: true }).click();
  await page.getByText('文本模型配置已保存。', { exact: true }).waitFor();
  const saved = await page.evaluate(() => window.calls.findLast(call => call.command === 'update_ai_model').args.data);
  for (const [field, expected] of Object.entries({ reasoning: 'high', temperature: .35, maxTokens: 96000, timeout: 480, retryDelaySeconds: 17, apiKey: '', protocol: 'openai_responses', credentialRef: 'text-secret-ref' })) assert.equal(saved[field], expected);
});

test("rendered unknown image model keeps generation evidence through follow, save, reopen and independent edit", { skip: !chromium }, async t => {
  const page = await renderEditor(t);
  const metadata = { modelId: "vendor:new-image", generationModelId: "vendor:new-image", editModelId: null, maxReferences: 0,
    sizes: [{ ratio: "1:1", size: "1024x1024", width: 1024, height: 1024 }], acceptedMediaTypes: ["image/png"], evidence: "explicit-provider-metadata" };
  await page.evaluate(capability => { window.remote = [{ id: capability.modelId, imageCapability: capability }]; }, metadata);
  await page.getByRole('button', { name: '恢复跟随文生图 ID' }).click();
  await page.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  const picker = page.locator('.ri-model-picker').first();
  await picker.getByRole('button', { name: '查看完整模型列表（1）' }).click();
  await page.getByRole('option').filter({ hasText: metadata.modelId }).click();
  assert.equal(await page.locator('.ri-model-picker').nth(1).locator('textarea').inputValue(), metadata.modelId);
  await page.getByRole('button', { name: '保存模型', exact: true }).click();
  await page.getByText('图像模型配置已保存。', { exact: true }).waitFor();
  let saved = await page.evaluate(() => window.calls.findLast(call => call.command === 'update_ai_model').args.data);
  assert.deepEqual(saved.imageCapability, metadata);
  assert.equal(saved.editModelId, metadata.modelId);
  await page.evaluate(() => window.mountModel({ modelId: 'image' }));
  await page.getByText('图生图 ID 正在跟随文生图：', { exact: false }).waitFor();
  await page.locator('.ri-model-picker').nth(1).locator('textarea').fill('vendor:independent-edit');
  await page.getByRole('button', { name: '保存模型', exact: true }).click();
  await page.getByText('图像模型配置已保存。', { exact: true }).waitFor();
  saved = await page.evaluate(() => window.calls.findLast(call => call.command === 'update_ai_model').args.data);
  assert.equal(saved.editModelId, 'vendor:independent-edit');
  assert.deepEqual(saved.imageCapability, metadata);
  assert.equal(await page.evaluate(() => window.calls.some(call => call.command === 'illustration_request')), false);
});

test("rendered Z-Image selection saves without an unsupported automatic edit binding", { skip: !chromium }, async t => {
  const page = await renderEditor(t);
  const cap = { modelId: 'z-image-turbo', generationModelId: 'z-image-turbo', editModelId: null, maxReferences: 0, profile: { model: 'z-image-turbo' } };
  await page.evaluate(capability => { window.remote = [{ id: capability.modelId, imageCapability: capability }]; }, cap);
  await page.getByRole('button', { name: '恢复跟随文生图 ID' }).click();
  await page.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  await page.getByRole('button', { name: '选择文生图模型 ID', exact: true }).click();
  await page.getByRole('option').filter({ hasText: cap.modelId }).click();
  const edit = page.locator('.ri-model-picker').nth(1).locator('textarea');
  assert.equal(await edit.inputValue(), '');
  await page.getByText('当前模型仅支持文生图，', { exact: false }).waitFor();
  await page.getByRole('button', { name: '保存模型', exact: true }).click();
  await page.getByText('图像模型配置已保存。', { exact: true }).waitFor();
  const saved = await page.evaluate(() => window.calls.findLast(call => call.command === 'update_ai_model').args.data);
  assert.equal(saved.editModelId, '');
  assert.equal(saved.editModelFollowsGeneration, true);
  await page.evaluate(() => window.mountModel({ modelId: 'image' }));
  await page.getByText('当前模型仅支持文生图，', { exact: false }).waitFor();
  await page.locator('.ri-model-picker').first().locator('textarea').fill('nano-banana-2');
  assert.equal(await edit.inputValue(), 'nano-banana-2');
});

test("rendered model IDs wrap fully with 16px inputs and 44px controls across desktop and Android sizes", { skip: !chromium }, async t => {
  const page = await renderEditor(t);
  await page.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  const picker = page.locator('.ri-model-picker').first();
  await picker.getByRole('button', { name: '查看完整模型列表（3）' }).click();
  await page.getByRole('option').filter({ hasText: longId }).click();
  for (const [width, height] of [[320,740],[390,844],[402,874],[440,956],[844,390],[960,640],[1024,768],[1280,800],[1440,900]]) {
    await page.setViewportSize({ width, height });
    const metrics = await picker.evaluate(element => {
      const full = element.querySelector('.ri-selected-model-id code'), input = element.querySelector('textarea');
      return { fullText: full.textContent, fullOverflow: full.scrollWidth > full.clientWidth + 1, inputFont: getComputedStyle(input).fontSize,
        inputHeight: input.getBoundingClientRect().height, buttons: [...element.querySelectorAll('button')].map(button => button.getBoundingClientRect().height),
        pageOverflow: document.documentElement.scrollWidth > innerWidth + 1 };
    });
    assert.equal(metrics.fullText, longId); assert.equal(metrics.fullOverflow, false, `${width}: selected ID wraps completely`);
    assert.equal(metrics.pageOverflow, false, `${width}: no page overflow`); assert.equal(metrics.inputFont, '16px');
    assert.ok(metrics.inputHeight >= 44); assert.ok(metrics.buttons.every(height => height >= 44), `${width}: touch controls`);
  }
});

test("inline model arrows support search, keyboard selection, Escape and outside dismissal", { skip: !chromium }, async t => {
  const page = await renderEditor(t);
  await page.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  const arrow = page.getByRole('button', { name: '选择文生图模型 ID', exact: true });
  await arrow.focus(); await arrow.press('ArrowDown');
  await page.waitForFunction(() => document.activeElement?.getAttribute('role') === 'option');
  assert.ok((await page.locator(':focus').textContent()).includes('gpt-image-2'));
  await page.keyboard.press('End'); assert.ok((await page.locator(':focus').textContent()).includes(longId));
  await page.keyboard.press('Home'); await page.keyboard.press('ArrowDown');
  assert.equal((await page.locator(':focus .ri-model-id-value').textContent()), 'other-model');
  await page.keyboard.press('Enter');
  assert.equal(await page.locator('.ri-model-picker').first().locator('textarea').inputValue(), 'other-model');
  assert.equal(await page.locator('.ri-model-picker').nth(1).locator('textarea').inputValue(), 'manual-edit');
  assert.equal(await page.locator('.ri-model-dropdown').count(), 0);
  assert.equal(await arrow.evaluate(element => document.activeElement === element), true);
  await arrow.click();
  assert.equal(await arrow.evaluate(element => document.activeElement === element), true, 'opening by pointer keeps focus off editable fields');
  assert.equal(await page.getByRole('searchbox').evaluate(element => document.activeElement === element), false);
  await page.getByRole('searchbox').fill('no-matching-model');
  assert.equal(await page.locator('.ri-model-dropdown').getByRole('option').count(), 0);
  await page.getByText('没有匹配项；清空搜索即可查看完整清单。').waitFor();
  await page.keyboard.press('Escape'); assert.equal(await page.locator('.ri-model-dropdown').count(), 0);
  await arrow.click(); await page.getByLabel('自定义名称', { exact: false }).click();
  assert.equal(await page.locator('.ri-model-dropdown').count(), 0);
  await arrow.click(); await page.locator('.ri-model-picker').first().locator('textarea').click();
  assert.equal(await page.locator('.ri-model-dropdown').count(), 0);
  assert.equal(await page.locator('.ri-model-picker').first().locator('textarea').inputValue(), 'other-model');
  await page.getByRole('button', { name: '选择图生图模型 ID', exact: true }).click();
  await page.getByRole('searchbox').fill('other');
  await page.getByRole('searchbox').press('ArrowDown'); await page.keyboard.press('Enter');
  assert.equal(await page.locator('.ri-model-picker').nth(1).locator('textarea').inputValue(), 'other-model');
  assert.equal(await page.locator('.ri-model-dropdown').count(), 0);
  assert.equal(await page.evaluate(() => window.calls.some(call => call.command === 'illustration_request')), false);
});

test("the same inline dropdown is available for text and both image IDs in new and existing models", { skip: !chromium }, async t => {
  const page = await renderEditor(t);
  for (const props of [{ modelId: 'text' }, { provider: 'custom' }, { modelId: 'image' }, { provider: 'custom_image' }]) {
    await page.evaluate(value => window.mountModel(value), props);
    await page.waitForFunction(() => { const fields = document.querySelector('.ri-model-fields'); return fields && !fields.disabled; });
    const image = props.modelId === 'image' || props.provider === 'custom_image';
    if (!props.modelId) await page.getByLabel('Base URL', { exact: false }).fill('http://localhost/v1');
    await page.getByRole('button', { name: image ? '获取图像模型列表' : '获取模型列表', exact: true }).click();
    await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
    const labels = image ? ['文生图模型 ID', '图生图模型 ID'] : ['模型 ID'];
    for (const label of labels) {
      await page.getByRole('button', { name: `选择${label}`, exact: true }).click();
      assert.equal(await page.getByRole('listbox', { name: `${label}候选列表`, exact: true }).count(), 1);
      assert.equal(await page.evaluate(() => ['INPUT', 'TEXTAREA'].includes(document.activeElement?.tagName)), false);
      await page.getByRole('searchbox').fill('other');
      await page.locator('.ri-model-dropdown').getByRole('option').click();
      assert.equal(await page.getByRole('region', { name: `${label}选择器`, exact: true }).locator('textarea').inputValue(), 'other-model');
      assert.equal(await page.locator('.ri-model-dropdown').count(), 0);
    }
  }
});

test("dropdowns remain inside the overlay and visible viewport across narrow, landscape and keyboard layouts", { skip: !chromium }, async t => {
  const page = await renderEditor(t);
  await page.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  const arrow = page.getByRole('button', { name: '选择文生图模型 ID', exact: true });
  for (const [width, height] of [[320,740],[390,844],[402,874],[440,956],[844,390],[1280,800]]) {
    await page.setViewportSize({ width, height });
    await arrow.click();
    const metrics = await page.locator('.ri-model-dropdown').evaluate(element => {
      const box = element.getBoundingClientRect(), input = document.querySelector('.ri-model-id-input'), trigger = document.querySelector('.ri-model-dropdown-trigger');
      return { box: box.toJSON(), portal: element.parentElement.classList.contains('renovel-illustrations'), horizontalOverflow: element.scrollWidth > element.clientWidth + 1,
        hit: element.contains(document.elementFromPoint(box.left + 12, box.top + 12)), input: input.getBoundingClientRect().toJSON(), trigger: trigger.getBoundingClientRect().toJSON(), padding: parseFloat(getComputedStyle(input).paddingRight) };
    });
    assert.equal(metrics.portal, true); assert.equal(metrics.hit, true);
    assert.ok(metrics.box.left >= 0 && metrics.box.right <= width && metrics.box.top >= 0 && metrics.box.bottom <= height, `${width}: dropdown fits`);
    assert.equal(metrics.horizontalOverflow, false, `${width}: long candidates wrap`);
    assert.ok(metrics.trigger.width >= 44 && metrics.trigger.height >= 44);
    assert.ok(metrics.trigger.right <= metrics.input.right && metrics.trigger.left >= metrics.input.left);
    assert.ok(metrics.padding > metrics.trigger.width, `${width}: typed ID avoids the arrow`);
    await page.keyboard.press('Escape');
  }
  await page.setViewportSize({ width: 390, height: 844 });
  await page.evaluate(() => {
    window.setPickerTheme('custom', 'dark');
    const viewport = new EventTarget(); Object.assign(viewport, { width: 390, height: 240, offsetLeft: 0, offsetTop: 80 });
    Object.defineProperty(window, 'visualViewport', { configurable: true, value: viewport });
  });
  await arrow.click();
  const keyboardBounds = await page.locator('.ri-model-dropdown').boundingBox();
  assert.ok(keyboardBounds.y >= 80 && keyboardBounds.y + keyboardBounds.height <= 320, 'keyboard viewport clips neither top nor bottom');
  if (process.env.RENOVEL_PICKER_SCREENSHOTS) {
    await mkdir(process.env.RENOVEL_PICKER_SCREENSHOTS, { recursive: true });
    await page.screenshot({ path: join(process.env.RENOVEL_PICKER_SCREENSHOTS, 'custom-dark-keyboard-390x844.png'), caret: 'hide', animations: 'disabled' });
  }
  await page.getByRole('searchbox').fill('other');
  await page.getByRole('searchbox').press('ArrowDown'); await page.keyboard.press('Enter');
  assert.equal(await page.locator('.ri-model-picker').first().locator('textarea').inputValue(), 'other-model');
  assert.equal(await page.locator('.ri-model-dropdown').count(), 0);
});

test("an open model dropdown stays within the visible host after its anchor scrolls offscreen", { skip: !chromium }, async t => {
  const page = await renderEditor(t);
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.evaluate(() => {
    window.setPickerTheme('custom', 'dark');
    window.mountModel({ modelId: 'text' });
    // Real scroll space before/after the form reproduces a long configuration
    // page without replacing any DOM geometry or the picker positioning code.
    for (const position of ['beforebegin', 'afterend']) {
      const spacer = document.createElement('div'); spacer.style.height = '800px';
      document.getElementById('root').insertAdjacentElement(position, spacer);
    }
  });
  await page.waitForFunction(() => !document.querySelector('.ri-model-fields').disabled);
  await page.getByRole('button', { name: '获取模型列表', exact: true }).click();
  await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  await page.getByRole('button', { name: '选择模型 ID', exact: true }).click();
  await page.getByRole('searchbox').waitFor();
  await page.setViewportSize({ width: 960, height: 640 });
  await page.evaluate(() => { document.querySelector('.ri-overlay-content').scrollTop = 0; });
  await page.waitForFunction(() => innerWidth === 960 && innerHeight === 640 && document.querySelector('.ri-model-input-row').getBoundingClientRect().top > innerHeight);
  const inspect = async () => {
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
    return page.locator('.ri-model-dropdown').evaluate(element => {
      const host = element.parentElement.getBoundingClientRect(), viewport = window.visualViewport;
      return { popup: element.getBoundingClientRect().toJSON(), anchor: document.querySelector('.ri-model-input-row').getBoundingClientRect().toJSON(),
        top: Math.max(host.top, viewport.offsetTop) + 8, bottom: Math.min(host.bottom, viewport.offsetTop + viewport.height) - 8,
        left: Math.max(host.left, viewport.offsetLeft) + 8, right: Math.min(host.right, viewport.offsetLeft + viewport.width) - 8 };
    });
  };
  const assertContained = (metrics, label) => {
    assert.ok(metrics.popup.top >= metrics.top - 0.5 && metrics.popup.bottom <= metrics.bottom + 0.5, `${label}: popup ${metrics.popup.top}..${metrics.popup.bottom} must fit ${metrics.top}..${metrics.bottom}`);
    assert.ok(metrics.popup.left >= metrics.left - 0.5 && metrics.popup.right <= metrics.right + 0.5, `${label}: horizontal bounds`);
  };
  const below = await inspect();
  assert.ok(below.anchor.top > 640, 'resize and scrolling leave the real form anchor below the viewport');
  assertContained(below, 'anchor below viewport');
  if (process.env.RENOVEL_PICKER_SCREENSHOTS) {
    await mkdir(process.env.RENOVEL_PICKER_SCREENSHOTS, { recursive: true });
    await page.screenshot({ path: join(process.env.RENOVEL_PICKER_SCREENSHOTS, 'offscreen-anchor-below-960x640.png'), caret: 'hide', animations: 'disabled' });
  }
  await page.evaluate(() => { const pane = document.querySelector('.ri-overlay-content'); pane.scrollTop = pane.scrollHeight; });
  await page.waitForFunction(() => document.querySelector('.ri-model-input-row').getBoundingClientRect().bottom < 0);
  const above = await inspect();
  assert.ok(above.anchor.bottom < 0, 'the same open popup survives scrolling the anchor above the viewport');
  assertContained(above, 'anchor above viewport');
  await page.evaluate(() => {
    const host = document.querySelector('.renovel-illustrations');
    host.style.top = '100px'; host.style.height = '500px';
    const viewport = new EventTarget(); Object.assign(viewport, { width: 960, height: 220, offsetLeft: 0, offsetTop: 80 });
    Object.defineProperty(window, 'visualViewport', { configurable: true, value: viewport });
    window.dispatchEvent(new Event('resize')); viewport.dispatchEvent(new Event('resize'));
  });
  const keyboard = await inspect();
  assertContained(keyboard, 'keyboard viewport intersects an inset overlay');
  if (process.env.RENOVEL_PICKER_SCREENSHOTS) await writeFile(join(process.env.RENOVEL_PICKER_SCREENSHOTS, 'offscreen-anchor-metrics.json'), JSON.stringify({ below, above, keyboard }, null, 2));
  await page.getByRole('searchbox').fill('other');
  await page.getByRole('searchbox').press('ArrowDown'); await page.keyboard.press('Enter');
  assert.equal(await page.locator('.ri-model-picker').first().locator('textarea').inputValue(), 'other-model');
  assert.equal(await page.locator('.ri-model-dropdown').count(), 0);
  assert.equal(await page.locator('.ri-model-popup-backdrop').count(), 0);
});

test("iframe model dropdown follows the host keyboard viewport without resizing the iframe", { skip: !chromium }, async t => {
  const { page, frame } = await renderEditor(t, { framed: true });
  await page.setViewportSize({ width: 320, height: 740 });
  await page.locator('iframe').evaluate(element => {
    Object.assign(element.style, { left: '0', top: '0', width: '320px', height: '740px', border: '0', paddingTop: '24px', boxSizing: 'border-box' });
    const viewport = new EventTarget();
    Object.assign(viewport, { width: 320, height: 740, offsetLeft: 0, offsetTop: 0 });
    Object.defineProperty(window, 'visualViewport', { configurable: true, value: viewport });
  });
  await frame.evaluate(() => { window.remote = Array.from({ length: 96 }, (_, index) => ({ id: `keyboard-model-${index}` })); });
  await frame.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await frame.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  await frame.getByRole('button', { name: '选择文生图模型 ID', exact: true }).click();
  const popup = frame.locator('.ri-model-dropdown'), search = popup.getByRole('searchbox');
  const original = await popup.boundingBox();
  assert.ok(original.y + original.height > 505, 'fixture starts with the open popup in the keyboard-covered region');
  const childViewport = await frame.evaluate(() => ({ width: visualViewport.width, height: visualViewport.height }));
  const evidence = [];
  for (const viewport of [
    { width: 320, height: 505, offsetLeft: 0, offsetTop: 0, event: 'resize' },
    { width: 304, height: 430, offsetLeft: 8, offsetTop: 65, event: 'scroll' },
  ]) {
    await page.evaluate(async viewport => {
      Object.assign(window.visualViewport, viewport);
      window.visualViewport.dispatchEvent(new Event(viewport.event));
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    }, viewport);
    const box = await popup.boundingBox(), searchBox = await search.boundingBox();
    const candidates = await popup.locator('.ri-model-options').boundingBox();
    evidence.push({ viewport, popup: box, search: searchBox, candidates });
    assert.ok(box.x >= viewport.offsetLeft && box.x + box.width <= viewport.offsetLeft + viewport.width, `popup is horizontally inside the host visual viewport: ${JSON.stringify(box)}`);
    assert.ok(box.y >= viewport.offsetTop && box.y + box.height <= viewport.offsetTop + viewport.height, `popup is above the host keyboard: ${JSON.stringify(box)}`);
    assert.ok(searchBox.y >= box.y && searchBox.y + searchBox.height <= box.y + box.height, 'search stays visible after the host-only event');
    assert.ok(candidates.height >= 44 && candidates.y + candidates.height <= box.y + box.height, 'at least one candidate row remains available above the keyboard');
    assert.deepEqual(await frame.evaluate(() => ({ width: visualViewport.width, height: visualViewport.height })), childViewport, 'the iframe viewport does not shrink with the parent keyboard');
  }
  if (process.env.RENOVEL_PICKER_SCREENSHOTS) {
    await mkdir(process.env.RENOVEL_PICKER_SCREENSHOTS, { recursive: true });
    await writeFile(join(process.env.RENOVEL_PICKER_SCREENSHOTS, 'iframe-keyboard-metrics.json'), JSON.stringify({ original, childViewport, evidence }, null, 2));
    await page.screenshot({ path: join(process.env.RENOVEL_PICKER_SCREENSHOTS, 'iframe-keyboard-320x740.png'), caret: 'hide', animations: 'disabled' });
  }
  await search.fill('keyboard-model-95');
  assert.equal(await popup.getByRole('option').count(), 1);
  await search.press('ArrowDown'); await page.keyboard.press('Enter');
  assert.equal(await frame.locator('.ri-model-picker').first().locator('textarea').inputValue(), 'keyboard-model-95');
  assert.equal(await popup.count(), 0);
});

test("landscape host keyboard leaves search, close and a scrollable candidate row visible", { skip: !chromium }, async t => {
  const { page, frame } = await renderEditor(t, { framed: true });
  await page.setViewportSize({ width: 844, height: 390 });
  await page.locator('iframe').evaluate(element => {
    Object.assign(element.style, { left: '0', top: '0', width: '844px', height: '390px', border: '0', paddingTop: '24px', boxSizing: 'border-box' });
    const viewport = new EventTarget(); Object.assign(viewport, { width: 844, height: 390, offsetLeft: 0, offsetTop: 0 });
    Object.defineProperty(window, 'visualViewport', { configurable: true, value: viewport });
  });
  await frame.evaluate(() => { window.remote = Array.from({ length: 96 }, (_, index) => ({ id: `landscape-model-${index}` })); });
  await frame.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await frame.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  const trigger = frame.getByRole('button', { name: '选择文生图模型 ID', exact: true });
  await trigger.click();
  await page.evaluate(async () => {
    visualViewport.height = 190; visualViewport.dispatchEvent(new Event('resize'));
    const keyboard = document.createElement('div'); keyboard.id = 'keyboard-fixture';
    keyboard.style.cssText = 'position:fixed;left:0;right:0;top:190px;bottom:0;z-index:999;background:#38434e;color:white;display:grid;place-items:center;pointer-events:none';
    keyboard.textContent = 'IME fixture — parent visual viewport ends at 190px'; document.body.append(keyboard);
    await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
  });
  const popup = frame.locator('.ri-model-dropdown'), search = popup.getByRole('searchbox');
  const close = popup.getByRole('button', { name: '关闭文生图模型 ID候选列表', exact: true });
  const box = await popup.boundingBox(), searchBox = await search.boundingBox(), closeBox = await close.boundingBox();
  const options = popup.locator('.ri-model-options'), optionBox = await options.boundingBox();
  assert.equal(await frame.evaluate(() => visualViewport.height), 366, 'only the host viewport changes when the keyboard opens');
  assert.ok(box.y >= 24 && box.y + box.height <= 190, 'the popup itself stays above the keyboard');
  for (const [name, rect] of [['search', searchBox], ['close', closeBox]]) assert.ok(rect.height >= 44 && rect.y >= box.y && rect.y + rect.height <= box.y + box.height, `${name} remains visible and touchable in the short viewport`);
  assert.ok(optionBox.height >= 44 && optionBox.y >= box.y && optionBox.y + optionBox.height <= box.y + box.height, `at least one candidate row must actually fit above the keyboard: ${JSON.stringify({ box, optionBox })}`);
  const first = await popup.getByRole('option').first().boundingBox();
  assert.ok(first.y >= optionBox.y && first.y + first.height <= optionBox.y + optionBox.height, 'the first candidate is fully visible rather than below the popup overflow');
  await options.evaluate(element => { element.scrollTop = element.scrollHeight; });
  assert.ok(await options.evaluate(element => element.scrollTop > 0), 'all remaining candidates are reachable by scrolling the list');
  if (process.env.RENOVEL_PICKER_SCREENSHOTS) {
    await mkdir(process.env.RENOVEL_PICKER_SCREENSHOTS, { recursive: true });
    await writeFile(join(process.env.RENOVEL_PICKER_SCREENSHOTS, 'landscape-keyboard-metrics.json'), JSON.stringify({ hostVisualHeight: 190, frameVisualHeight: 366, popup: box, search: searchBox, close: closeBox, options: optionBox, first }, null, 2));
    await page.screenshot({ path: join(process.env.RENOVEL_PICKER_SCREENSHOTS, 'landscape-keyboard-844x390.png'), caret: 'hide', animations: 'disabled' });
  }
  await close.click(); assert.equal(await popup.count(), 0);
  await trigger.click();
  await search.fill('landscape-model-95'); await search.press('ArrowDown'); await page.keyboard.press('Enter');
  assert.equal(await frame.locator('.ri-model-picker').first().locator('textarea').inputValue(), 'landscape-model-95');
});

test("nested iframe picker intersects every ancestor viewport through borders, scaling and panning", { skip: !chromium }, async t => {
  const { page, frame, parentFrame } = await renderEditor(t, { framed: true, nested: true });
  await page.setViewportSize({ width: 600, height: 900 });
  for (const [target, scale] of [[page, 'scale(.85,.9)'], [parentFrame, 'scale(.9,.8)']]) {
    await target.locator('iframe').evaluate((element, scale) => {
      element.style.transformOrigin = '0 0'; element.style.transform = scale;
      element.style.padding = '11px 17px 13px 19px'; element.style.boxSizing = 'border-box';
      const viewport = new EventTarget();
      Object.assign(viewport, { width: innerWidth, height: innerHeight, offsetLeft: 0, offsetTop: 0 });
      Object.defineProperty(window, 'visualViewport', { configurable: true, value: viewport });
      const probe = document.createElement('div'); probe.id = 'visible-viewport-probe';
      probe.style.cssText = 'position:fixed;left:0;top:0;width:100vw;height:100vh;visibility:hidden;pointer-events:none';
      document.body.append(probe);
    }, scale);
  }
  await frame.evaluate(() => { window.remote = Array.from({ length: 60 }, (_, index) => ({ id: `nested-model-${index}` })); });
  await frame.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await frame.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  await frame.getByRole('button', { name: '选择文生图模型 ID', exact: true }).click();
  const popup = frame.locator('.ri-model-dropdown'), evidence = [];
  for (const [target, next, event] of [
    [parentFrame, { width: 460, height: 400, offsetLeft: 20, offsetTop: 80 }, 'resize'],
    [page, { width: 330, height: 260, offsetLeft: 110, offsetTop: 150 }, 'scroll'],
  ]) {
    await target.evaluate(async ({ next, event }) => {
      Object.assign(window.visualViewport, next);
      Object.assign(document.getElementById('visible-viewport-probe').style, { left: `${next.offsetLeft}px`, top: `${next.offsetTop}px`, width: `${next.width}px`, height: `${next.height}px` });
      window.visualViewport.dispatchEvent(new Event(event));
      await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve)));
    }, { next, event });
    const box = await popup.boundingBox();
    const visibleAreas = await Promise.all([page, parentFrame].map(ancestor => ancestor.locator('#visible-viewport-probe').boundingBox()));
    for (const area of visibleAreas) {
      assert.ok(box.x >= area.x - .1 && box.y >= area.y - .1 && box.x + box.width <= area.x + area.width + .1 && box.y + box.height <= area.y + area.height + .1,
        `popup must fit each independent visible-area probe in top-level coordinates: ${JSON.stringify({ box, area, event })}`);
    }
    const search = await popup.getByRole('searchbox').boundingBox(), options = await popup.locator('.ri-model-options').boundingBox();
    assert.ok(search.y >= box.y && search.y + search.height <= box.y + box.height, 'search stays in the ancestor intersection');
    assert.ok(options.height >= 44 * .9 * .8 - .1 && options.y + options.height <= box.y + box.height + .1, 'scaled candidates remain usable inside the ancestor intersection');
    evidence.push({ event, viewport: next, popup: box, visibleAreas, search, options });
  }
  if (process.env.RENOVEL_PICKER_SCREENSHOTS) {
    await mkdir(process.env.RENOVEL_PICKER_SCREENSHOTS, { recursive: true });
    await writeFile(join(process.env.RENOVEL_PICKER_SCREENSHOTS, 'nested-iframe-viewport-metrics.json'), JSON.stringify(evidence, null, 2));
    await page.screenshot({ path: join(process.env.RENOVEL_PICKER_SCREENSHOTS, 'nested-iframe-viewport.png'), caret: 'hide', animations: 'disabled' });
  }
  await popup.getByRole('searchbox').fill('nested-model-59');
  await popup.getByRole('searchbox').press('ArrowDown'); await page.keyboard.press('Enter');
  assert.equal(await frame.locator('.ri-model-picker').first().locator('textarea').inputValue(), 'nested-model-59');
  assert.equal(await popup.count(), 0);
});

test("the model popup reveals the wallpaper but blocks underlying form pixels while the surrounding skin stays glass", { skip: !chromium }, async t => {
  const page = await renderEditor(t), evidence = [];
  const comparePaint = async (before, after, borders) => page.evaluate(async ({ sources, borders }) => {
    const images = await Promise.all(sources.map(async source => {
      const image = new Image(); image.src = source; await image.decode();
      const canvas = document.createElement('canvas'); canvas.width = image.width; canvas.height = image.height;
      const context = canvas.getContext('2d'); context.drawImage(image, 0, 0);
      return { width: canvas.width, height: canvas.height, data: context.getImageData(0, 0, canvas.width, canvas.height).data };
    }));
    return window.compareOcclusionPixels(images[0], images[1], borders);
  }, { sources: [before, after].map(bytes => `data:image/png;base64,${bytes.toString('base64')}`), borders });
  const screenshotDirectory = process.env.RENOVEL_PICKER_SCREENSHOTS;
  if (screenshotDirectory) await mkdir(screenshotDirectory, { recursive: true });
  const palettes = [{ mode: 'light', tone: 'light' }, { mode: 'dark', tone: 'dark' }, { mode: 'custom', tone: 'dark' }, { mode: 'custom', tone: 'light' }];
  const candidateId = 'fixture-long:' + 'large-model-name-with-group-'.repeat(10);
  for (const modelId of ['text', 'image']) {
    await page.evaluate(({ modelId, candidateId }) => {
      window.remote = [{ id: candidateId, group: '长 ID 完整换行' }, ...Array.from({ length: 60 }, (_, index) => ({ id: `fixture-${index}`, group: '完整候选列表' }))];
      window.mountModel({ modelId });
    }, { modelId, candidateId });
    await page.waitForFunction(() => { const fields = document.querySelector('.ri-model-fields'); return fields && !fields.disabled; });
    await page.getByRole('button', { name: modelId === 'image' ? '获取图像模型列表' : '获取模型列表', exact: true }).click();
    await page.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
    const label = modelId === 'image' ? '文生图模型 ID' : '模型 ID';
    const arrow = page.getByRole('button', { name: `选择${label}`, exact: true });
    for (const palette of palettes) for (const [width, height] of [[320,740], [1280,800]]) {
      await page.setViewportSize({ width, height });
      await page.evaluate(value => window.setPickerTheme(value.mode, value.tone), palette);
      await arrow.click();
      const dropdown = page.locator('.ri-model-dropdown');
      await dropdown.getByRole('searchbox').fill('');
      const metrics = await dropdown.evaluate(element => {
        const bounds = element.getBoundingClientRect(), style = getComputedStyle(element);
        return { bounds: bounds.toJSON(), background: style.backgroundColor, backgroundImage: style.backgroundImage, isolation: style.isolation,
          surroundingSurface: getComputedStyle(document.querySelector('.renovel-illustrations')).backgroundColor,
          wallpaperPresent: Boolean(document.querySelector('.ri-model-popup-wallpaper')),
          horizontalOverflow: element.scrollWidth > element.clientWidth + 1,
          optionsScrollHeight: element.querySelector('.ri-model-options').scrollHeight,
          optionsClientHeight: element.querySelector('.ri-model-options').clientHeight };
      });
      const id = `${palette.mode}-${palette.tone}-${modelId}-${width}x${height}`;
      evidence.push({ id, ...metrics, visualReview: 'pending', environment: 'isolated_chrome_fixture_not_installed_app' });
      assert.ok(metrics.bounds.left >= 0 && metrics.bounds.right <= width && metrics.bounds.top >= 0 && metrics.bounds.bottom <= height, `${id}: popup stays inside viewport`);
      assert.equal(metrics.horizontalOverflow, false, `${id}: long ID wraps without widening popup`);
      assert.ok(metrics.optionsScrollHeight > metrics.optionsClientHeight, `${id}: long catalog has a scrollable list`);
      if (palette.mode === 'custom') {
        assert.match(metrics.surroundingSurface, /^rgba\(.+, 0\.58\)$/, `${id}: other glass surfaces remain translucent`);
        assert.match(metrics.background, /^rgba\(.+, 0\.5\)$/, `${id}: popup retains the original glass tint`);
        assert.equal(metrics.wallpaperPresent, true, `${id}: popup uses an isolated copy of the actual wallpaper`);
      } else assert.equal(metrics.wallpaperPresent, false, `${id}: ordinary themes keep their existing surface`);

      // Change only pixels painted by the actual form behind the portal. A reliable
      // popup surface must look identical; alpha/computed-style assertions alone
      // would miss bleed-through from another painted layer or a later CSS override.
      const bounds = metrics.bounds, clip = { x: bounds.x + 14, y: bounds.y + 14, width: bounds.width - 28, height: bounds.height - 28 };
      const roundedBorders = await dropdown.locator('.ri-model-options > button').evaluateAll((buttons, clip) => buttons.map(button => {
        const rect = button.getBoundingClientRect(), style = getComputedStyle(button);
        return { left: rect.left - clip.x, top: rect.top - clip.y, right: rect.right - clip.x, bottom: rect.bottom - clip.y,
          radius: parseFloat(style.borderTopLeftRadius), borderWidth: parseFloat(style.borderTopWidth) };
      }), clip);
      await page.evaluate(async () => { await document.fonts.ready; await new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))); });
      await page.locator('.ri-model-fields').evaluate(node => { node.style.background = 'repeating-linear-gradient(0deg,#ff007f 0 10px,#ffffff 10px 20px)'; });
      const before = await page.screenshot({ clip, caret: 'hide', animations: 'disabled' });
      await page.locator('.ri-model-fields').evaluate(node => { node.style.background = 'repeating-linear-gradient(0deg,#00ff88 0 10px,#000000 10px 20px)'; });
      const after = await page.screenshot({ clip, caret: 'hide', animations: 'disabled' });
      const comparison = await comparePaint(before, after, roundedBorders);
      evidence[evidence.length - 1].pixelComparison = comparison;
      if (screenshotDirectory) {
        await writeFile(join(screenshotDirectory, `${id}-popup-before.png`), before);
        await writeFile(join(screenshotDirectory, `${id}-popup-after.png`), after);
        await writeFile(join(screenshotDirectory, 'metrics.json'), JSON.stringify(evidence, null, 2));
      }
      assert.ok(comparison.equal, `${id}: underlying form must not show through the model popup (${JSON.stringify(comparison)})`);
      if (modelId === 'text' && palette.mode === 'custom' && palette.tone === 'dark' && width === 320) {
        const backdrop = page.locator('.ri-model-popup-backdrop');
        await backdrop.evaluate(node => { node.style.visibility = 'hidden'; });
        try {
          await page.locator('.ri-model-fields').evaluate(node => { node.style.background = 'repeating-linear-gradient(0deg,#ff007f 0 10px,#ffffff 10px 20px)'; });
          const oldBefore = await page.screenshot({ clip, caret: 'hide', animations: 'disabled' });
          await page.locator('.ri-model-fields').evaluate(node => { node.style.background = 'repeating-linear-gradient(0deg,#00ff88 0 10px,#000000 10px 20px)'; });
          const oldAfter = await page.screenshot({ clip, caret: 'hide', animations: 'disabled' });
          const oldBug = await comparePaint(oldBefore, oldAfter, roundedBorders);
          assert.equal(oldBug.equal, false, 'removing the isolated wallpaper must reproduce the original bleed-through failure');
          assert.ok(oldBug.unexpectedPixels > 1000, 'the negative control must change interior pixels, not just GPU border antialiasing');
          evidence[evidence.length - 1].withoutBackdropNegativeControl = oldBug;
          if (screenshotDirectory) {
            await writeFile(join(screenshotDirectory, `${id}-negative-before.png`), oldBefore);
            await writeFile(join(screenshotDirectory, `${id}-negative-after.png`), oldAfter);
          }
        } finally { await backdrop.evaluate(node => { node.style.removeProperty('visibility'); }); }
      }
      await page.locator('.ri-model-fields').evaluate(node => { node.style.removeProperty('background'); });
      if (screenshotDirectory) await page.screenshot({ path: join(screenshotDirectory, `${id}.png`), caret: 'hide', animations: 'disabled' });

      await dropdown.locator('.ri-model-options').evaluate(node => { node.scrollTop = node.scrollHeight; });
      assert.ok(await dropdown.locator('.ri-model-options').evaluate(node => node.scrollTop > 0), `${id}: candidates remain scrollable`);
      await dropdown.getByRole('searchbox').fill('fixture-long:');
      assert.equal(await dropdown.getByRole('option').count(), 1, `${id}: search still filters the full catalog`);
      await dropdown.getByRole('searchbox').press('ArrowDown');
      await page.keyboard.press('Enter');
      assert.equal(await page.getByRole('region', { name: `${label}选择器`, exact: true }).locator('textarea').inputValue(), candidateId, `${id}: keyboard selection retains the entire ID`);
      assert.equal(await dropdown.count(), 0);
    }
  }
  assert.equal(await page.evaluate(() => window.calls.some(call => call.command === 'illustration_request')), false);
});

test("custom popup wallpaper stays aligned to the full parent viewport through iframe offsets and resizing", { skip: !chromium }, async t => {
  const { page, frame } = await renderEditor(t, { framed: true });
  const screenshotDirectory = process.env.RENOVEL_PICKER_SCREENSHOTS;
  if (screenshotDirectory) await mkdir(screenshotDirectory, { recursive: true });
  await page.evaluate(() => window.setPickerTheme('custom', 'dark'));
  await frame.evaluate(() => window.setPickerTheme('custom', 'dark'));
  assert.equal(await frame.evaluate(() => getComputedStyle(document.documentElement).getPropertyValue('--renovel-skin-image').trim()), 'none', 'host wallpaper must not be read from the iframe variable');
  await frame.getByRole('button', { name: '获取图像模型列表', exact: true }).click();
  await frame.getByText('当前模型 ID 保持不变。', { exact: false }).waitFor();
  await frame.getByRole('button', { name: '选择文生图模型 ID', exact: true }).click();
  for (const [width, height, scale, safeTop] of [[1280,800,1,0], [390,844,1,0], [1280,800,0.8,0], [320,740,1,24], [844,390,1,24], [1280,800,0.8,24]]) {
    await page.setViewportSize({ width, height });
    await page.locator('iframe').evaluate((element, { factor, safeTop }) => {
      Object.assign(element.style, safeTop ? { left: '0', top: '0', width: '100%', height: '100vh', border: '0', boxSizing: 'border-box' }
        : { left: '64px', top: '38px', width: 'calc(100% - 96px)', height: 'calc(100% - 74px)', border: '4px solid #657080', boxSizing: 'content-box' });
      element.style.paddingTop = `${safeTop}px`; element.style.transformOrigin = '0 0'; element.style.transform = `scale(${factor})`;
      window.dispatchEvent(new Event('resize'));
    }, { factor: scale, safeTop });
    await frame.waitForFunction(() => Boolean(document.querySelector('.ri-model-popup-wallpaper')));
    await page.waitForTimeout(50);
    const popup = frame.locator('.ri-model-dropdown');
    const box = await popup.boundingBox(), inset = 18 * scale;
    const clip = { x: Math.round(box.x + inset), y: Math.round(box.y + inset), width: Math.floor(box.width - 2 * inset), height: Math.floor(box.height - 2 * inset) };
    const metrics = await frame.locator('.ri-model-popup-wallpaper').evaluate(element => ({ width: element.style.width, height: element.style.height, transform: element.style.transform, image: getComputedStyle(element).backgroundImage.includes('data:image/svg+xml') }));
    assert.equal(metrics.width, `${width}px`, 'wallpaper uses host width, not popup/iframe width');
    assert.equal(metrics.height, `${height}px`, 'wallpaper uses host height, not popup/iframe height');
    assert.equal(metrics.image, true, 'actual host wallpaper is available');
    await popup.evaluate(element => { element.style.visibility = 'hidden'; });
    await frame.locator('.ri-model-popup-wallpaper').evaluate(element => { element.style.filter = 'none'; });
    const actual = await page.screenshot({ clip, caret: 'hide', animations: 'disabled' });
    await page.locator('iframe').evaluate(element => { element.style.visibility = 'hidden'; });
    const expected = await page.screenshot({ clip, caret: 'hide', animations: 'disabled' });
    await page.locator('iframe').evaluate(element => { element.style.removeProperty('visibility'); });
    await popup.evaluate(element => { element.style.removeProperty('visibility'); });
    await frame.locator('.ri-model-popup-wallpaper').evaluate(element => { element.style.removeProperty('filter'); });
    const pixelDifference = await page.evaluate(async sources => {
      const pixels = await Promise.all(sources.map(async source => {
        const image = new Image(); image.src = source; await image.decode();
        const canvas = document.createElement('canvas'); canvas.width = image.width; canvas.height = image.height;
        const context = canvas.getContext('2d'); context.drawImage(image, 0, 0);
        return context.getImageData(0, 0, canvas.width, canvas.height).data;
      }));
      let maximum = 0, total = 0, changedPixels = 0;
      for (let index = 0; index < pixels[0].length; index += 4) if ([0, 1, 2].some(channel => Math.abs(pixels[0][index + channel] - pixels[1][index + channel]) > 2)) changedPixels++;
      for (let index = 0; index < pixels[0].length; index++) if (index % 4 !== 3) {
        const difference = Math.abs(pixels[0][index] - pixels[1][index]); maximum = Math.max(maximum, difference); total += difference;
      }
      return { maximum, mean: total / (pixels[0].length / 4 * 3), changedPixelFraction: changedPixels / (pixels[0].length / 4) };
    }, [actual, expected].map(bytes => `data:image/png;base64,${bytes.toString('base64')}`));
    if (screenshotDirectory) {
      await writeFile(join(screenshotDirectory, `host-${width}x${height}-${scale}-safe${safeTop}-actual.png`), actual);
      await writeFile(join(screenshotDirectory, `host-${width}x${height}-${scale}-safe${safeTop}-expected.png`), expected);
      await page.screenshot({ path: join(screenshotDirectory, `host-${width}x${height}-${scale}-safe${safeTop}.png`), caret: 'hide', animations: 'disabled' });
      await writeFile(join(screenshotDirectory, `host-${width}x${height}-${scale}-safe${safeTop}.json`), JSON.stringify({ metrics, pixelDifference, safeTop, source: 'isolated_same_origin_iframe_fixture', visualReview: 'pending' }, null, 2));
    }
    // Native 1:1 layers differ by at most two RGB levels from gradient rounding.
    // A CSS-scaled iframe adds rasterization at diagonal edges (<1% of pixels).
    // A shifted or independently covered wallpaper fails the mean/area bounds.
    const aligned = scale === 1 ? pixelDifference.maximum <= 2
      : pixelDifference.maximum <= 24 && pixelDifference.changedPixelFraction < 0.01;
    assert.ok(aligned && pixelDifference.mean < 0.4, `${width}x${height} scale ${scale} safe top ${safeTop}: wallpaper pixels align with the unobstructed host viewport (${JSON.stringify(pixelDifference)})`);
  }
  await frame.evaluate(() => window.setPickerTheme('light'));
  await frame.locator('.ri-model-popup-backdrop').waitFor({ state: 'detached' });
  await frame.evaluate(() => window.setPickerTheme('custom', 'dark'));
  await frame.locator('.ri-model-popup-backdrop').waitFor();
  await frame.getByRole('searchbox').fill('other');
  await frame.getByRole('searchbox').press('ArrowDown'); await page.keyboard.press('Enter');
  assert.equal(await frame.locator('.ri-model-picker').first().locator('textarea').inputValue(), 'other-model');
  assert.equal(await frame.locator('.ri-model-popup-backdrop').count(), 0, 'backdrop is removed with the popup');
});
