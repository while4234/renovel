import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import test from "node:test";
import { build } from "esbuild";

const root = fileURLToPath(new URL("../../..", import.meta.url));
const compiled = await build({ absWorkingDir: root, entryPoints: ["apps/ui/src/illustrations/model-state.ts"], bundle: true, platform: "node", format: "esm", write: false });
const state = await import(`data:text/javascript;base64,${Buffer.from(compiled.outputFiles[0].text).toString("base64")}`);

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
async function renderEditor(t) {
  const fixture = `
import React from 'react';
import {createRoot} from 'react-dom/client';
import {ModelEditor} from './apps/ui/src/illustrations/model-editor';
import {IllustrationClient} from './apps/ui/src/illustrations/client';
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
window.mountModel({modelId:'image'});
`;
  const bundle = await build({ absWorkingDir: root, stdin: { contents: fixture, loader: "tsx", resolveDir: root }, bundle: true, platform: "browser", format: "iife", write: false, define: { "process.env.NODE_ENV": '"production"' } });
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage();
  page.setDefaultTimeout(10000);
  // Match entry.tsx's native-shell overlay dimensions so its scrolling
  // content remains inside the viewport instead of growing off-screen.
  await page.setContent('<!doctype html><html><body style="margin:0"><section class="renovel-illustrations" style="inset:0;width:100%;height:100dvh;visibility:visible"><div class="ri-overlay-content"><div id="root"></div></div></section></body></html>');
  for (const file of ["styles.css", "model-editor.css"]) await page.addStyleTag({ content: await readFile(new URL(`../src/illustrations/${file}`, import.meta.url), "utf8") });
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  await page.waitForFunction(() => !document.querySelector('.ri-model-fields').disabled);
  return page;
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
    const viewport = new EventTarget(); Object.assign(viewport, { width: 390, height: 240, offsetLeft: 0, offsetTop: 80 });
    Object.defineProperty(window, 'visualViewport', { configurable: true, value: viewport });
  });
  await arrow.click();
  const keyboardBounds = await page.locator('.ri-model-dropdown').boundingBox();
  assert.ok(keyboardBounds.y >= 80 && keyboardBounds.y + keyboardBounds.height <= 320, 'keyboard viewport clips neither top nor bottom');
  await page.getByRole('searchbox').fill('other');
  await page.getByRole('searchbox').press('ArrowDown'); await page.keyboard.press('Enter');
  assert.equal(await page.locator('.ri-model-picker').first().locator('textarea').inputValue(), 'other-model');
  assert.equal(await page.locator('.ri-model-dropdown').count(), 0);
});
