import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

// Isolated rendered regression with a recorded fake service. This is not native/API acceptance.
const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || "playwright")); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }

const root = fileURLToPath(new URL("../../..", import.meta.url));
const fixture = `
import React,{useState} from 'react';
import {createRoot} from 'react-dom/client';
import {GenerationPanel} from './apps/ui/src/illustrations/generation-panel';
import {AssetLibrary} from './apps/ui/src/illustrations/components';
const settings=window.fixtureSettings;
if(settings.preferences) localStorage.setItem('renovel.illustrations.preferences.v2.qa',JSON.stringify(settings.preferences));
const characters=Array.from({length:7},(_,i)=>({id:'actor-'+i,name:'角色'+i,aliases:[],primaryPortraitAssetId:'portrait-'+i}));
characters.push({id:'outsider',name:'非本场景角色',primaryPortraitAssetId:'portrait-outsider'});
const asset=(id,targetId)=>({id,targetId,projectId:'qa',purpose:'character',width:1024,height:1536,originStyleGroup:'japanese_anime'});
const assets=characters.map((item,i)=>asset(item.primaryPortraitAssetId,item.id));
assets.unshift(asset('alternate-0','actor-0'));
const calls=[];window.calls=calls;
const client={
 command:async command=>command==='list_ai_models'?{models:settings.promptModels??[]}:({defaults:settings.defaults??{}}),
 capabilities:async modelId=>({sizes:settings.sizes?.[modelId]??[{size:'1024x1536',ratio:'2:3'},{size:'1536x1024',ratio:'3:2'}],resolution:settings.resolutions?.[modelId],modes:['text_to_image','image_to_image'],maxReferenceImages:modelId==='one'?1:8,referenceLimitSource:settings.conservative&&modelId==='one'?'conservative':'reviewed'}),
 acquirePreview:()=>({url:Promise.resolve('data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7'),release(){}}),
 sceneDraft:async(projectId,scene,description,characterIds,expectedRevision)=>{calls.push({kind:'scene',characterIds,expectedRevision});window.updateScene({participantSelectionRequired:false,draft:{description,characterIds,charactersConfirmed:true,revision:expectedRevision+1}});return expectedRevision+1;},
 prompt:async(input,requestId,imageModelId,promptTemplateId,promptModelId)=>{calls.push({kind:'prompt',input,imageModelId,promptTemplateId,promptModelId});return{id:'new-prompt',revision:1,effectivePrompt:'新提示词 '+input.requestedSize,generatedPrompt:'新提示词',context:{templateVersion:'illustration-draft-v5',modelScope:'illustration_prompt_default',includedChapters:1,...settings.promptContext}};},
 generate:async input=>{calls.push({kind:'generate',input});return{id:'job',status:'queued',request:input};},
 cancelPrompt:async()=>{},
 request:async()=>({drafts:[]}),
};
function App(){
 const[scene,setScene]=useState({id:'scene',reviewRequired:false,candidateCharacterIds:settings.candidates??['actor-0','actor-1'],participantSelectionRequired:settings.confirmation??false,draft:settings.sceneDraft??null});
 const[rows,setRows]=useState(characters);
 const[primary,setPrimary]=useState('portrait-0');
 window.updateScene=patch=>setScene(value=>({...value,...patch}));
 window.updatePrimary=(id,assetId)=>setRows(value=>value.map(row=>row.id===id?{...row,primaryPortraitAssetId:assetId}:row));
 const workspace={characterIndex:rows,characterRedirects:settings.characterRedirects??{},characters:{items:rows.slice(0,5)},assets,models:[{id:'one',name:'单参考模型',generationModelId:'one',editModelId:'one'},{id:'many',name:'多参考模型',generationModelId:'many',editModelId:'many'}],jobs:[]};
 return <main className="renovel-illustrations" style={{inset:0}}><div className="ri-overlay-content"><div className="ri-main"><GenerationPanel projectId="qa" purpose="scene" targetId="scene" title="办公室" scene={scene} workspace={workspace} client={client} onRefresh={async()=>{}} onJob={()=>{}} onOpenCharacter={()=>{}} savedDraft={{modelId:'many',mode:'image_to_image',...settings.savedDraft}} initialJob={settings.initialJob} onDraftChange={value=>{window.latestDraft=value;}} />
 {settings.library?<AssetLibrary assets={assets.filter(item=>item.targetId==='actor-0')} client={client} primaryPortraitId={primary} onSetPrimaryPortrait={async id=>{calls.push({kind:'primary',assetId:id});setPrimary(id);}} onRemove={async()=>{}}/>:null}</div></div></main>;
}
createRoot(document.getElementById('app')).render(<App/>);
`;
let bundlePromise;
function compiledFixture() {
  return bundlePromise ??= build({ absWorkingDir: root, stdin: { contents: fixture, loader: "tsx", resolveDir: root }, bundle: true, platform: "browser", format: "iife", write: false, define: { "process.env.NODE_ENV": '"production"' } });
}
async function render(t, settings = {}) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], "no React/browser errors"));
  await page.route("http://127.0.0.1:32123/**", route => route.fulfill({ contentType: "text/html", body: '<!doctype html><html><body style="margin:0"><div id="app"></div></body></html>' }));
  await page.goto("http://127.0.0.1:32123/");
  if (settings.omitRandomUUID) await page.evaluate(() => { Object.defineProperty(globalThis.crypto, "randomUUID", { configurable: true, value: undefined }); });
  await page.evaluate(value => { window.fixtureSettings = value; }, settings);
  await page.addStyleTag({ content: await readFile(new URL("../src/illustrations/styles.css", import.meta.url), "utf8") });
  await page.addScriptTag({ content: (await compiledFixture()).outputFiles[0].text });
  await page.getByRole("heading", { name: "办公室", exact: true }).waitFor();
  await page.getByLabel(/画面比例/).locator('option[value="1536x1024"]').waitFor({ state: "attached" });
  return page;
}

test("switching image models selects their native portrait size and clears size-bound prompts", { skip: !chromium }, async t => {
  const page = await render(t, { sizes: { one: [
    {size:"1024x1024",ratio:"1:1"}, {size:"880x1328",ratio:"2:3"}, {size:"1328x880",ratio:"3:2"},
  ] } });
  const model = page.getByLabel(/^图像模型/);
  const size = page.getByLabel(/^画面比例/);
  await size.selectOption("1536x1024");
  await page.getByLabel("可编辑的生成提示词").fill("Landscape 3:2 draft");
  await model.selectOption("one");
  await page.waitForFunction(() => window.latestDraft.requestedSize === "880x1328");
  assert.equal(await size.inputValue(), "880x1328");
  assert.equal(await page.getByLabel("可编辑的生成提示词").inputValue(), "");
  assert.doesNotMatch(await size.innerText(), /不支持/);
  await size.selectOption("1328x880");
  await model.selectOption("many");
  await page.waitForFunction(() => window.latestDraft.requestedSize === "1024x1536");
  // A supported landscape choice also resets to portrait after switching models.
  await page.evaluate(() => { window.fixtureSettings.sizes.one = [
    {size:"1536x1024",ratio:"3:2"}, {size:"1024x1536",ratio:"2:3"},
  ]; });
  await size.selectOption("1536x1024");
  await model.selectOption("one");
  await page.waitForFunction(() => window.latestDraft.requestedSize === "1024x1536");
  assert.equal(await size.inputValue(), "1024x1536");
  assert.deepEqual(await page.evaluate(() => window.calls), []);
});

test("resolution defaults to the lowest tier, resets on model switches and reaches prompt and generation requests", { skip: !chromium }, async t => {
  const page = await render(t, { resolutions: {
    many: { parameter: 'image_size', options: [{value:'4K'}, {value:'1K'}, {value:'2K'}] },
    one: { parameter: 'resolution', options: [{value:'4K'}, {value:'2K'}] },
  }, savedDraft: {mode:'text_to_image'} });
  const resolution = page.getByLabel('分辨率', {exact:true});
  await page.waitForFunction(() => window.latestDraft.resolution === '1K');
  assert.deepEqual(await resolution.locator('option').allTextContents(), ['1K','2K','4K']);
  await page.getByLabel('可编辑的生成提示词').fill('Old draft');
  await resolution.selectOption('4K');
  assert.equal(await page.getByLabel('可编辑的生成提示词').inputValue(), '');
  await page.getByRole('button', {name:'一键生成提示词',exact:true}).click();
  await page.waitForFunction(() => window.latestDraft.promptDraft?.id === 'new-prompt');
  assert.equal(await page.evaluate(() => window.calls.find(c => c.kind === 'prompt').input.resolution), '4K');
  await page.getByRole('button', {name:'生成场景插图',exact:true}).click();
  await page.waitForFunction(() => window.calls.some(c => c.kind === 'generate'));
  assert.equal(await page.evaluate(() => window.calls.find(c => c.kind === 'generate').input.resolution), '4K');
  await page.getByLabel(/^图像模型/).selectOption('one');
  await page.waitForFunction(() => window.latestDraft.resolution === '2K');
  await page.getByLabel(/^图像模型/).selectOption('many');
  await page.waitForFunction(() => window.latestDraft.resolution === '1K');
  await page.evaluate(() => { window.fixtureSettings.resolutions.one = undefined; });
  await page.getByLabel(/^图像模型/).selectOption('one');
  await page.waitForFunction(() => !window.latestDraft.resolution);
  assert.equal(await resolution.isDisabled(), true);
  assert.equal(await resolution.locator('option:checked').textContent(), '默认');
});

test("prompt and image actions remain clickable when randomUUID is unavailable on LAN HTTP", { skip: !chromium }, async t => {
  const page = await render(t, { omitRandomUUID: true, savedDraft: { mode: "text_to_image" } });
  assert.equal(await page.evaluate(() => typeof crypto.randomUUID), "undefined");
  await page.getByRole("button", { name: "一键生成提示词", exact: true }).click();
  await page.waitForFunction(() => window.calls.some(call => call.kind === "prompt"));
  await page.getByRole("button", { name: "生成场景插图", exact: true }).click();
  await page.waitForFunction(() => window.calls.some(call => call.kind === "generate"));
  assert.equal(await page.locator(".ri-notice-error").count(), 0);
});

test("new illustration drafts leave prompt model unselected and let the server use the configured default", { skip: !chromium }, async t => {
  const page = await render(t, {
    defaults: { imageModelId: "many", illustrationPromptModelId: "configured-prompt" },
    promptModels: [
      { id: "configured-prompt", displayName: "配置的提示词模型" },
      { id: "other-prompt", displayName: "其他提示词模型" },
    ],
    preferences: { modelId: "many", promptModelId: "other-prompt" },
    savedDraft: { mode: "text_to_image" },
  });
  const selector = page.getByLabel("提示词模型", { exact: true });
  await selector.locator('option[value="configured-prompt"]').waitFor({ state: "attached" });
  assert.equal(await selector.inputValue(), "", "a fresh panel must keep the default option selected");

  await page.getByRole("button", { name: "一键生成提示词", exact: true }).click();
  await page.waitForFunction(() => window.calls.some(call => call.kind === "prompt"));
  let promptCall = await page.evaluate(() => window.calls.find(call => call.kind === "prompt"));
  assert.equal(promptCall.promptModelId, undefined, "the default path must omit an explicit model override");

  await selector.selectOption("other-prompt");
  await page.getByRole("button", { name: "一键生成提示词", exact: true }).click();
  await page.waitForFunction(() => window.calls.filter(call => call.kind === "prompt").length === 2);
  promptCall = await page.evaluate(() => window.calls.filter(call => call.kind === "prompt").at(-1));
  assert.equal(promptCall.promptModelId, "other-prompt", "an explicit choice must remain an override");
});

test("Qwen resolution tiers select native pixels, preserve ratio and exclude unsupported 2K ultrawide", { skip: !chromium }, async t => {
  const page = await render(t, { sizes: { one: [
    {size:'1024x1024',ratio:'1:1'}, {size:'880x1328',ratio:'2:3'}, {size:'1512x648',ratio:'21:9'},
    {size:'2048x2048',ratio:'1:1'}, {size:'1365x2048',ratio:'2:3'},
  ] }, resolutions: {one: {parameter:'size', options:[
    {value:'1K',sizes:['1024x1024','880x1328','1512x648']},
    {value:'2K',sizes:['2048x2048','1365x2048']},
  ]}} });
  await page.getByLabel(/^图像模型/).selectOption('one');
  await page.waitForFunction(() => window.latestDraft.requestedSize === '880x1328');
  const size = page.getByLabel(/^画面比例/), resolution = page.getByLabel('分辨率', {exact:true});
  assert.equal(await size.locator('option').count(), 3);
  await resolution.selectOption('2K');
  assert.equal(await size.inputValue(), '1365x2048');
  assert.equal(await size.locator('option').count(), 2);
  assert.doesNotMatch(await size.innerText(), /21:9|不支持/);
  await resolution.selectOption('1K'); await size.selectOption('1512x648');
  await resolution.selectOption('2K');
  assert.equal(await size.inputValue(), '1365x2048');
});

test("prompt coverage explains bounded material for long novels without changing participant or reference selection", { skip: !chromium }, async t => {
  const page = await render(t, { promptContext: { availableChapters: 3000, includedChapters: 12, materialBudget: 6000, materialCoverage: { availableChapters: 3000, includedChapters: 12, characters: [], compacted: true } } });
  await page.getByRole("button", { name: "一键生成提示词", exact: true }).click();
  await page.getByText("已从 3000 章资料中选取 12 章起草 · 草稿修订 1。已按本次用途精简资料，原始资料仍保留。", { exact: true }).waitFor();
  const request = await page.evaluate(() => window.calls.find(call => call.kind === "prompt"));
  assert.deepEqual(request.input.participantCharacterIds, ["actor-0", "actor-1"]);
  assert.deepEqual(request.input.referenceAssetIds, ["portrait-0", "portrait-1"]);
  assert.equal(await page.getByRole("textbox", { name: "可编辑的生成提示词" }).inputValue(), "新提示词 1024x1536");
  assert.equal(await page.evaluate(() => window.calls.filter(call => call.kind === "generate").length), 0);
});

test("scene defaults only its candidates, paginates five and preserves a manually chosen portrait", { skip: !chromium }, async t => {
  const page = await render(t, { candidates: Array.from({ length: 6 }, (_, i) => `actor-${i}`) });
  assert.equal(await page.locator(".ri-actor-options input").count(), 5);
  assert.equal(await page.locator(".ri-actor-options input:checked").count(), 5);
  assert.equal(await page.getByText("非本场景角色", { exact: true }).count(), 0);
  assert.equal(await page.getByLabel("角色0的参考立绘").inputValue(), "portrait-0");
  await page.getByLabel("角色0的参考立绘").selectOption("alternate-0");
  await page.evaluate(() => window.updatePrimary("actor-0", "portrait-0"));
  await page.getByRole("button", { name: "下一页", exact: true }).click();
  assert.equal(await page.locator(".ri-actor-options input").count(), 1);
  await page.locator(".ri-actor-options input").uncheck();
  await page.locator(".ri-actor-options input").check();
  assert.equal(await page.getByLabel("角色0的参考立绘").inputValue(), "alternate-0");
  assert.deepEqual(await page.evaluate(() => window.latestDraft.referenceAssetIds), ["alternate-0", "portrait-1", "portrait-2", "portrait-3", "portrait-4", "portrait-5"]);
  assert.deepEqual(await page.evaluate(() => window.calls), []);
});

test("reference capacity blocks both prompt and generation until a capable model is selected", { skip: !chromium }, async t => {
  const page = await render(t, { savedDraft: { effectivePrompt: "已编辑提示词" } });
  const prompt = page.getByRole("button", { name: "一键生成提示词", exact: true });
  const generate = page.getByRole("button", { name: "生成场景插图", exact: true });
  await page.getByLabel(/图像模型/).selectOption("one");
  await page.getByText("当前模型最多支持 1 张参考图，当前需要 2 张。", { exact: false }).waitFor();
  assert.equal(await prompt.isDisabled(), true);
  assert.equal(await generate.isDisabled(), true);
  assert.deepEqual(await page.evaluate(() => window.calls), []);
  await page.getByLabel(/图像模型/).selectOption("many");
  await page.waitForFunction(() => !document.querySelector(".ri-prompt-heading button").disabled);
  assert.equal(await prompt.isDisabled(), false);
  assert.equal(await generate.isDisabled(), false);
});

test("an unverified reference limit is labelled conservative and blocks excess roles", { skip: !chromium }, async t => {
  const page = await render(t, { conservative: true });
  await page.getByLabel(/图像模型/).selectOption("one");
  await page.getByText("应用暂按 1 张参考图限制", { exact: false }).waitFor();
  const prompt = page.getByRole("button", { name: "一键生成提示词", exact: true });
  assert.equal(await prompt.isDisabled(), true);
  assert.equal(await page.getByText("当前模型最多支持 1 张", { exact: false }).count(), 0);
  await page.locator(".ri-actor-options label").filter({ hasText: "角色1" }).locator("input").uncheck();
  assert.equal(await prompt.isDisabled(), false);
  assert.deepEqual(await page.evaluate(() => window.calls), []);
});

test("obsolete scene participants require explicit confirmation and never silently save a filtered draft", { skip: !chromium }, async t => {
  const page = await render(t, { confirmation: true, sceneDraft: { charactersConfirmed: true, characterIds: ["actor-0", "outsider"], description: "旧场景", revision: 3 }, savedDraft: { participantCharacterIds: ["actor-0", "outsider"], referenceAssetIds: ["alternate-0", "portrait-outsider"], effectivePrompt: "旧提示词" } });
  await page.getByText("原有角色选择需要重新确认", { exact: false }).waitFor();
  assert.deepEqual(await page.evaluate(() => window.calls), []);
  assert.equal(await page.getByLabel("可编辑的生成提示词").inputValue(), "");
  assert.equal(await page.getByLabel("角色0的参考立绘").inputValue(), "alternate-0");
  assert.equal(await page.getByRole("button", { name: "一键生成提示词", exact: true }).isDisabled(), true);
  await page.getByRole("button", { name: "确认使用当前场景角色", exact: true }).click();
  await page.waitForFunction(() => !document.querySelector(".ri-prompt-heading button").disabled);
  assert.deepEqual(await page.evaluate(() => window.calls), [{ kind: "scene", characterIds: ["actor-0"], expectedRevision: 3 }]);
});

test("candidate changes while a panel is open invalidate the prompt without mutating stored selection", { skip: !chromium }, async t => {
  const page = await render(t, { savedDraft: { effectivePrompt: "旧提示词" } });
  await page.evaluate(() => window.updateScene({ candidateCharacterIds: ["actor-0"] }));
  await page.getByText("角色1不在当前场景中", { exact: false }).waitFor();
  assert.equal(await page.getByLabel("可编辑的生成提示词").inputValue(), "");
  assert.deepEqual(await page.evaluate(() => window.latestDraft.participantCharacterIds), ["actor-0"]);
  assert.deepEqual(await page.evaluate(() => window.calls), []);
});

test("changing size invalidates an old prompt and redrafting sends the selected dimensions", { skip: !chromium }, async t => {
  const page = await render(t, { savedDraft: { effectivePrompt: "旧提示词", promptDraft: { id: "old", revision: 1, context: { templateVersion: "illustration-draft-v4" } } } });
  await page.getByLabel(/画面比例/).selectOption("1536x1024");
  assert.equal(await page.getByLabel("可编辑的生成提示词").inputValue(), "");
  assert.equal(await page.getByRole("button", { name: "生成场景插图", exact: true }).isDisabled(), true);
  await page.getByRole("button", { name: "一键生成提示词", exact: true }).click();
  await page.waitForFunction(() => window.latestDraft.promptDraft?.id === "new-prompt");
  assert.equal(await page.getByLabel("可编辑的生成提示词").inputValue(), "新提示词 1536x1024");
  assert.equal(await page.evaluate(() => window.calls.find(call => call.kind === "prompt").input.requestedSize), "1536x1024");
  assert.equal(await page.evaluate(() => window.calls.find(call => call.kind === "prompt").imageModelId), "many");
  assert.equal(await page.evaluate(() => window.calls.filter(call => call.kind === "generate").length), 0);
});

test("legacy prompts remain readable but cannot be submitted as current templates", { skip: !chromium }, async t => {
  const page = await render(t, { savedDraft: { effectivePrompt: "历史提示词", promptDraft: { id: "legacy", revision: 1, context: { templateVersion: "illustration-draft-v3" } } } });
  await page.getByText("这份历史提示词使用旧版模板。", { exact: false }).waitFor();
  assert.equal(await page.getByLabel("可编辑的生成提示词").inputValue(), "历史提示词");
  assert.equal(await page.getByRole("button", { name: "生成场景插图", exact: true }).isDisabled(), true);
});

test("v4 and v5 prompts remain readable and can generate under the same current-context policy", { skip: !chromium }, async t => {
  for (const version of [4, 5]) {
    const page = await render(t, { savedDraft: { effectivePrompt: "办公室会面提示词", promptDraft: { id: `version-${version}`, revision: 1, context: { templateVersion: `illustration-draft-v${version}` } } } });
    assert.equal(await page.getByLabel("可编辑的生成提示词").inputValue(), "办公室会面提示词");
    assert.equal(await page.getByRole("button", { name: "生成场景插图", exact: true }).isDisabled(), false);
    assert.equal(await page.getByText("这份历史提示词使用旧版模板。", { exact: false }).count(), 0);
    assert.deepEqual(await page.evaluate(() => window.calls), []);
    await page.close();
  }
});

test("reusing a scene job whose two historical identities merged requires explicit participant confirmation", { skip: !chromium }, async t => {
  const request = { projectId: "qa", purpose: "scene", targetId: "scene", modelId: "many", mode: "image_to_image", styleId: null, requestedSize: "1024x1536", userInstructions: "办公室内整理案卷", effectivePrompt: "两位角色的历史提示词", referenceAssetIds: ["alternate-0", "portrait-0"], participantCharacterIds: ["old-0", "actor-0"], unknownStyleConfirmed: false, contextRevision: "old-context" };
  const page = await render(t, { candidates: ["actor-0"], characterRedirects: { "old-0": "actor-0" }, sceneDraft: { charactersConfirmed: true, characterIds: ["actor-0"], description: "办公室内整理案卷", revision: 2 }, initialJob: { id: "historical", status: "succeeded", request } });
  await page.getByRole("button", { name: "确认使用当前场景角色", exact: true }).waitFor();
  assert.deepEqual(await page.evaluate(() => window.latestDraft.participantCharacterIds), ["actor-0"]);
  assert.deepEqual(await page.evaluate(() => window.latestDraft.referenceAssetIds), ["alternate-0"]);
  assert.equal(await page.getByLabel("可编辑的生成提示词").inputValue(), "");
  assert.equal(await page.getByRole("button", { name: "一键生成提示词", exact: true }).isDisabled(), true);
  assert.deepEqual(await page.evaluate(() => window.calls), []);
  await page.getByRole("button", { name: "确认使用当前场景角色", exact: true }).click();
  await page.waitForFunction(() => !document.querySelector(".ri-prompt-heading button").disabled);
  assert.deepEqual(await page.evaluate(() => window.calls), [{ kind: "scene", characterIds: ["actor-0"], expectedRevision: 2 }]);
  assert.deepEqual(await page.evaluate(() => window.fixtureSettings.initialJob.request), request);
});

test("primary portrait actions update the badge and clearing primary does not delete an asset", { skip: !chromium }, async t => {
  const page = await render(t, { library: true });
  const library = page.getByRole("region", { name: "图片资产库" });
  await library.getByRole("button", { name: "设为主立绘", exact: true }).click();
  assert.equal(await library.locator(".ri-asset").first().locator(".ri-primary-portrait-badge").count(), 1);
  await library.getByRole("button", { name: "取消主立绘", exact: true }).click();
  assert.equal(await library.locator(".ri-primary-portrait-badge").count(), 0);
  assert.equal(await library.locator(".ri-asset").count(), 2);
  assert.deepEqual(await page.evaluate(() => window.calls), [{ kind: "primary", assetId: "alternate-0" }, { kind: "primary", assetId: null }]);
});

const sceneWorkspaceFixture = `
import React from 'react';
import {createRoot} from 'react-dom/client';
import {IllustrationWorkspace} from './apps/ui/src/illustrations/workspace';
import {IllustrationClient} from './apps/ui/src/illustrations/client';
const calls=[],projects=new Map();
const character={id:'person',name:'成年职员',aliases:[],description:'办公室职员，普通便衣。',appearanceChapters:1,summarizedChapters:1,appearanceProbability:1,firstChapterOrder:0,revision:1};
const scene=(id,evidence,description,categoryName)=>({id,projectId:'qa',chapterOrder:0,chapterTitle:'第20章 标题',categoryName,source:{chapterId:'chapter-1'},evidence,reviewRequired:false,candidateCharacterIds:[],participantSelectionRequired:false,draft:{description,characterIds:[],charactersConfirmed:true,revision:1}});
function data(projectId){
 if(!projects.has(projectId))projects.set(projectId,{projectName:projectId,characters:{items:[character],page:1,pageSize:5,total:1,totalPages:1,summarizedChapters:1},characterIndex:[character],scenes:[scene('office','办公室中，两位同事礼貌会面并查看案卷。','旧要求：窗边使用柔和日光。','亲吻场景'),scene('archive','资料室中，工作人员整理分类案卷。','旧要求：使用均匀顶光。','同睡场景')],assets:[],jobs:[],placements:[],cover:null,models:[{id:'image',name:'测试图像模型',generationModelId:'fake-generation',editModelId:'fake-edit'}]});
 return projects.get(projectId);
}
const client=new IllustrationClient(async(command,args)=>{
 calls.push({command,...args});
 if(command==='get_global_defaults')return {defaults:{imageModelId:'image'}};
 if(command!=='illustration_request')throw Error('Unexpected command '+command);
 if(args.path.startsWith('/api/illustration-capabilities'))return {sizes:[{size:'1024x1536',ratio:'2:3'}],modes:['text_to_image','image_to_image'],maxReferences:8};
 if(args.method==='GET'&&args.path.includes('/illustrations?'))return structuredClone(data(args.path.split('/')[3]));
 if(args.method==='PUT'&&args.path.endsWith('/draft')){
  const body=args.body,scene=data(body.projectId).scenes.find(scene=>scene.id===body.sceneId);
  if(body.expectedRevision!==scene.draft.revision)throw Error('Stale scene revision');
  scene.draft={description:body.description,characterIds:body.characterIds,charactersConfirmed:body.charactersConfirmed,revision:scene.draft.revision+1};
  return {draft:structuredClone(scene.draft)};
 }
 if(args.method==='POST'&&args.path.endsWith('/illustration-prompt-drafts'))return {draft:{id:'prompt-'+calls.length,revision:1,effectivePrompt:'办公室插图提示词',generatedPrompt:'办公室插图提示词',context:{templateVersion:'illustration-draft-v5',includedChapters:1}}};
 throw Error('Unexpected request '+args.method+' '+args.path);
},null);
let root;
function mount(projectId='qa'){
 root?.unmount();root=createRoot(document.getElementById('app'));
 root.render(<section className="renovel-illustrations" style={{inset:0}}><div className="ri-overlay-content"><IllustrationWorkspace projectId={projectId} coverOnly={false} client={client} initialTarget={{purpose:'scene',targetId:'office'}}/></div></section>);
}
window.sceneFixture={calls,projects,mount};mount();
`;
let sceneWorkspaceBundle;
async function renderSceneWorkspace(t) {
  sceneWorkspaceBundle ??= build({ absWorkingDir: root, stdin: { contents: sceneWorkspaceFixture, loader: 'tsx', resolveDir: root }, bundle: true, platform: 'browser', format: 'iife', write: false, define: { 'process.env.NODE_ENV': '"production"' } });
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(5000);
  const errors = []; page.on('pageerror', error => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, []));
  await page.route('http://127.0.0.1:32124/**', route => route.fulfill({ contentType: 'text/html', body: '<!doctype html><html><body style="margin:0"><div id="app"></div></body></html>' }));
  const boot = async () => {
    await page.addStyleTag({ content: await readFile(new URL('../src/illustrations/styles.css', import.meta.url), 'utf8') });
    await page.addScriptTag({ content: (await sceneWorkspaceBundle).outputFiles[0].text });
    await page.getByLabel('场景生成要求（可选）').waitFor();
  };
  await page.goto('http://127.0.0.1:32124/scene-instructions'); await boot();
  return { page, boot };
}

test('identified scene evidence stays separate from unsaved requirements across refresh, target switches and reload', { skip: !chromium }, async t => {
  const { page, boot } = await renderSceneWorkspace(t);
  const input = page.getByLabel('场景生成要求（可选）');
  const cards = page.locator('.ri-scene-list .ri-scene p');
  assert.deepEqual(await page.locator('.ri-scene-list .ri-scene strong').allTextContents(), ['第20章 标题 场景1 亲吻场景', '第20章 标题 场景2 同睡场景']);
  const expectedEvidence = ['办公室中，两位同事礼貌会面并查看案卷。', '资料室中，工作人员整理分类案卷。'];
  assert.deepEqual(await cards.allTextContents(), expectedEvidence, 'legacy draft text must never replace identified evidence');
  assert.equal(await input.inputValue(), '旧要求：窗边使用柔和日光。');
  await input.fill('两位成年同事在办公室礼貌会面，使用自然窗光。');
  await page.getByRole('button', { name: '刷新资料', exact: true }).click();
  assert.deepEqual(await cards.allTextContents(), expectedEvidence);
  await page.locator('.ri-scene').nth(1).click();
  assert.equal(await input.inputValue(), '旧要求：使用均匀顶光。');
  await input.fill('资料室中整理案卷，保留书架并使用柔和顶光。');
  await page.locator('.ri-scene').first().click();
  assert.equal(await input.inputValue(), '两位成年同事在办公室礼貌会面，使用自然窗光。');
  await page.getByRole('button', { name: '角色立绘', exact: true }).click();
  const characterInput = page.getByLabel('生成要求（可选）', { exact: true });
  assert.equal(await characterInput.inputValue(), '', 'the remembered scene must not initialize a character draft');
  await characterInput.fill('成年职员，普通便衣，全身立绘。');
  await page.getByRole('button', { name: '场景插图', exact: true }).click();
  assert.equal(await input.inputValue(), '两位成年同事在办公室礼貌会面，使用自然窗光。');
  await page.evaluate(() => window.sceneFixture.mount('another-project'));
  await page.locator('.ri-workspace-heading .ri-eyebrow').filter({ hasText: 'another-project' }).waitFor();
  assert.equal(await input.inputValue(), '旧要求：窗边使用柔和日光。', 'same scene IDs in another project must not share drafts');
  await page.evaluate(() => window.sceneFixture.mount('qa'));
  await page.locator('.ri-workspace-heading .ri-eyebrow').filter({ hasText: 'qa' }).waitFor();
  assert.equal(await input.inputValue(), '两位成年同事在办公室礼貌会面，使用自然窗光。');
  assert.equal(await page.evaluate(() => window.sceneFixture.calls.filter(call => ['PUT', 'POST', 'PATCH'].includes(call.method)).length), 0, 'typing, refresh and navigation must not confirm participants or call models');
  await page.reload(); await boot();
  assert.deepEqual(await cards.allTextContents(), expectedEvidence);
  assert.equal(await input.inputValue(), '两位成年同事在办公室礼貌会面，使用自然窗光。');
  await page.locator('.ri-scene').nth(1).click();
  assert.equal(await input.inputValue(), '资料室中整理案卷，保留书架并使用柔和顶光。');
});

test('saving and reopening scene requirements only changes the drawing draft and preserves empty edits', { skip: !chromium }, async t => {
  const { page } = await renderSceneWorkspace(t);
  const input = page.getByLabel('场景生成要求（可选）');
  await input.fill('办公室会面，成年角色穿普通便衣，案卷保持在桌上。');
  await page.getByRole('button', { name: '一键生成提示词', exact: true }).click();
  await page.waitForFunction(() => document.querySelector('textarea[placeholder="点击一键生成提示词，或在此输入你希望使用的提示词"]').value === '办公室插图提示词');
  const saved = await page.evaluate(() => window.sceneFixture.calls.find(call => call.method === 'PUT').body);
  assert.equal(saved.description, '办公室会面，成年角色穿普通便衣，案卷保持在桌上。');
  assert.equal('evidence' in saved, false);
  assert.equal(await page.locator('.ri-scene p').first().textContent(), '办公室中，两位同事礼貌会面并查看案卷。');
  assert.equal(await page.evaluate(() => window.sceneFixture.projects.get('qa').scenes[0].evidence), '办公室中，两位同事礼貌会面并查看案卷。');
  await page.evaluate(() => window.sceneFixture.mount('qa'));
  await input.waitFor();
  assert.equal(await input.inputValue(), saved.description, 'saved legacy draft is still readable after a full workspace remount');
  await input.fill('');
  await page.locator('.ri-scene').nth(1).click(); await page.locator('.ri-scene').first().click();
  assert.equal(await input.inputValue(), '', 'an intentionally empty draft must not fall back to the previous instructions');
  await page.getByRole('button', { name: '一键生成提示词', exact: true }).click();
  await page.waitForFunction(() => window.sceneFixture.calls.filter(call => call.method === 'PUT').length === 2);
  assert.equal(await page.evaluate(() => window.sceneFixture.calls.filter(call => call.method === 'PUT').at(-1).body.description), '');
  assert.equal(await page.locator('.ri-scene p').first().textContent(), '办公室中，两位同事礼貌会面并查看案卷。');
  assert.equal(await page.evaluate(() => window.sceneFixture.calls.some(call => call.path?.endsWith('/jobs'))), false);
});
