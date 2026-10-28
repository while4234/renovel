import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || "playwright")); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }
const root = fileURLToPath(new URL("../../..", import.meta.url));
const fixture = `
import React,{useState} from 'react';
import {createRoot} from 'react-dom/client';
import {BatchGenerationDialog} from './apps/ui/src/illustrations/batch-generation';
const models=[{id:'portrait',name:'竖屏模型',generationModelId:'p',editModelId:'p'},{id:'other',name:'另一个模型',generationModelId:'o',editModelId:'o'}];
const rows=Array.from({length:7},(_,c)=>Array.from({length:3},(_,i)=>({scene:{id:'c'+c+'s'+i,projectId:'qa',chapterOrder:c,chapterTitle:'第'+(c+1)+'章',categoryId:i<2?'dialogue':'conflict',categoryName:i<2?'对话':'冲突',source:{chapterId:'c'+c},reviewRequired:false},locked:false,hasAsset:false,eligibleCharacterIds:c===6?[]:['actor'],textToImageSelectable:true,imageToImageSelectable:c!==6}))).flat();
rows.forEach(r=>{r.scene.candidateCharacterIds=['actor',...(Number(r.scene.source.chapterId.slice(1))%2===0&&r.scene.id.endsWith('s1')?['second','third']:[])]});
window.characters=[{id:'third',name:'同行者',appearanceProbability:.2,firstChapterOrder:2,appearanceChapters:2,summarizedChapters:7},{id:'actor',name:'旅行者',appearanceProbability:1,firstChapterOrder:0,appearanceChapters:7,summarizedChapters:7},{id:'second',name:'向导',appearanceProbability:.6,firstChapterOrder:1,appearanceChapters:4,summarizedChapters:7}];
window.illustrated=false;window.calls=[];window.failCapabilities=false;window.failOptions=false;window.optionsVersion=0;
window.categoryCatalog={templateId:'summary',categories:[{id:'dialogue',name:'对话'},{id:'conflict',name:'冲突'},{id:'unseen',name:'尚未出现的类别名称非常长也应完整展示'}]};
const client={command:async()=>({models:[],templates:[]}),batchOptions:async()=>{window.calls.push({kind:'options'});if(window.failOptions)throw new Error('刷新失败');return {scenes:rows.map(r=>window.illustrated&&r.scene.id==='c0s0'?{...r,hasAsset:true,textToImageSelectable:false,imageToImageSelectable:false}:r).map(r=>window.optionsVersion&&r.scene.source.chapterId==='c0'?{...r,locked:true,textToImageSelectable:false,imageToImageSelectable:false}:r),sceneCategoryCatalog:window.categoryCatalog,models,characters:window.characters,defaults:{mode:'text_to_image',imageModelId:'portrait'},batches:[]}},
capabilities:async id=>{window.calls.push({kind:'capabilities',id});await new Promise(r=>setTimeout(r,id==='portrait'?30:80));if(window.failCapabilities)throw new Error('尺寸读取失败');return {sizes:[{size:'1024x1024',ratio:'1:1'},{size:id==='portrait'?'880x1328':'1365x2048',ratio:'2:3'}],modes:['text_to_image','image_to_image']}},
createBatch:async(projectId,input)=>{window.calls.push({kind:'create',input});return{id:'batch',status:'completed',scenes:[],total:input.sceneIds.length,succeeded:0}}};
const started=()=>{};
function App(){const[open,setOpen]=useState(true);return <main className="renovel-illustrations" style={{inset:0}}><div className="ri-overlay-content"><button onClick={()=>setOpen(true)}>打开一键生成</button></div>{open?<BatchGenerationDialog projectId="qa" workspace={{models,scenes:rows.map(r=>r.scene)}} client={client} onStarted={started} onClose={()=>setOpen(false)}/>:null}</main>}
createRoot(document.getElementById('app')).render(<App/>);
`;
let bundle;
async function render(t) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const context = await browser.newContext({ viewport: { width: 390, height: 844 } });
  const page = await context.newPage();
  page.setDefaultTimeout(6000);
  const errors = []; page.on("pageerror", error => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, []));
  return mount(page);
}
async function mount(page) {
  await page.route("http://127.0.0.1:32123/**", route => route.fulfill({ contentType: "text/html", body: '<!doctype html><html><body style="margin:0"><div id="app"></div></body></html>' }));
  await page.goto("http://127.0.0.1:32123/");
  await page.addStyleTag({ content: await readFile(new URL("../src/illustrations/styles.css", import.meta.url), "utf8") });
  bundle ??= await build({ absWorkingDir: root, stdin: { contents: fixture, loader: "tsx", resolveDir: root }, bundle: true, platform: "browser", format: "iife", write: false, define: { "process.env.NODE_ENV": '"production"' } });
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  await page.waitForFunction(() => document.querySelector('select[aria-label="画面尺寸"]')?.value === '880x1328');
  return page;
}

test("applied rules survive a new page when chapter caches fill localStorage, while cancel keeps the saved rules", { skip: !chromium }, async t => {
  const page = await render(t);
  await page.evaluate(() => {
    const original = Storage.prototype.setItem;
    Storage.prototype.setItem = function(key, value) {
      if (key.startsWith('renovel.illustrations.random-selection.')) throw new DOMException('quota full', 'QuotaExceededError');
      return original.call(this, key, value);
    };
  });
  await page.getByRole('button', {name:'随机选择',exact:true}).click();
  const dialog = page.getByRole('dialog', {name:'按章节随机选择'});
  await dialog.getByLabel('本次最多生成图片数').fill('5');
  await dialog.getByRole('button', {name:'添加必选角色',exact:true}).click();
  await dialog.getByRole('button', {name:'添加必选角色',exact:true}).click();
  await dialog.getByRole('button', {name:'应用随机选择'}).click();
  await page.getByRole('button', {name:'开始一键生成（4）',exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>localStorage.getItem('renovel.illustrations.random-selection.v1.qa')), null);
  const reopened = await mount(await page.context().newPage());
  await reopened.getByRole('button', {name:'随机选择',exact:true}).click();
  const saved = reopened.getByRole('dialog', {name:'按章节随机选择'});
  await saved.getByRole('button', {name:'应用随机选择'}).waitFor();
  assert.equal(await saved.getByLabel('本次最多生成图片数').inputValue(), '5');
  assert.deepEqual(await saved.locator('select[aria-label^="必选角色"]').evaluateAll(es=>es.map(e=>e.value)), ['actor','second']);
  await saved.getByLabel('本次最多生成图片数').fill('9');
  await saved.getByRole('button', {name:'取消',exact:true}).click();
  await reopened.close();
  const afterCancel = await mount(await page.context().newPage());
  await afterCancel.getByRole('button', {name:'随机选择',exact:true}).click();
  await afterCancel.getByRole('button', {name:'应用随机选择'}).waitFor();
  assert.equal(await afterCancel.getByLabel('本次最多生成图片数').inputValue(), '5');
});

test("preference read/write errors retain existing selection and can be retried", { skip: !chromium }, async t => {
  const page = await render(t);
  await page.getByRole('button', {name:'一键全选',exact:true}).click();
  await page.evaluate(()=>{window.originalDatabaseOpen=indexedDB.open.bind(indexedDB);indexedDB.open=()=>{throw new Error('storage unavailable')};});
  await page.getByRole('button', {name:'随机选择',exact:true}).click();
  const dialog = page.getByRole('dialog', {name:'按章节随机选择'});
  await dialog.getByText(/无法读取随机选择配置/).waitFor();
  assert.equal(await dialog.getByRole('button', {name:'应用随机选择'}).isDisabled(), true);
  await page.evaluate(()=>{indexedDB.open=window.originalDatabaseOpen;});
  await dialog.getByRole('button', {name:'重新读取配置'}).click();
  await page.waitForFunction(()=>!document.querySelector('.ri-random-modal>footer .ri-primary').disabled);
  await dialog.getByLabel('本次最多生成图片数').fill('5');
  assert.match(await dialog.locator('[aria-live]').innerText(), /5 章 · 5 个场景/);
  await page.evaluate(()=>{window.originalTransaction=IDBDatabase.prototype.transaction;IDBDatabase.prototype.transaction=function(name,mode,...rest){if(mode==='readwrite')throw new Error('write unavailable');return window.originalTransaction.call(this,name,mode,...rest);};});
  await dialog.getByRole('button', {name:'应用随机选择'}).click();
  await dialog.getByText(/无法保存随机选择配置/).waitFor();
  assert.match(await page.locator('.ri-batch-modal>footer').textContent(), /21/);
  await page.evaluate(()=>{IDBDatabase.prototype.transaction=window.originalTransaction;});
  await dialog.getByRole('button', {name:'应用随机选择'}).click();
  await page.getByRole('button', {name:'开始一键生成（5）',exact:true}).waitFor();
});

test("random selection replaces across all chapters, saves only applied rules and never starts a job", { skip: !chromium }, async t => {
  const page = await render(t);
  await page.getByRole('button', {name:'图生图',exact:true}).click();
  await page.getByRole('button', {name:'一键全选',exact:true}).click();
  await page.getByRole('button', {name:'随机选择',exact:true}).click();
  assert.equal(await page.locator('.ri-batch-modal-mask').getAttribute('inert'), '');
  const dialog = page.getByRole('dialog', {name:'按章节随机选择'});
  await dialog.getByLabel('每章场景数量').fill('0');
  assert.equal(await dialog.getByRole('button', {name:'应用随机选择'}).isDisabled(), true);
  await dialog.getByLabel('每章场景数量').fill('2');
  await dialog.getByLabel('本次最多生成图片数').fill('20');
  await dialog.getByRole('button', {name:'添加优先级'}).click();
  assert.equal(await dialog.getByLabel('第1优先场景类型').locator('option').count(), 3);
  await dialog.getByRole('button', {name:'添加优先级'}).click();
  assert.equal(await dialog.getByLabel('第2优先场景类型').locator('option[value="dialogue"]').count(), 0);
  await dialog.getByRole('button', {name:'应用随机选择'}).click();
  await page.getByRole('button', {name:'开始一键生成（12）',exact:true}).waitFor();
  assert.equal(await page.evaluate(()=>window.calls.filter(c=>c.kind==='create').length),0);
  await page.getByRole('button', {name:'随机选择',exact:true}).click();
  assert.equal(await dialog.getByLabel('每章场景数量').inputValue(),'2');
  assert.equal(await dialog.getByLabel('本次最多生成图片数').inputValue(),'20');
  await dialog.getByLabel('每章场景数量').fill('4');
  await dialog.getByLabel('本次最多生成图片数').fill('5');
  await page.keyboard.press('Escape');
  assert.equal(await page.getByRole('button', {name:'随机选择',exact:true}).evaluate(e=>e===document.activeElement),true);
  await page.getByRole('button', {name:'关闭',exact:true}).click();
  await page.getByRole('button', {name:'打开一键生成'}).click();
  await page.getByRole('button', {name:'随机选择',exact:true}).click();
  assert.equal(await dialog.getByLabel('每章场景数量').inputValue(),'2');
  assert.equal(await dialog.getByLabel('本次最多生成图片数').inputValue(),'20');
  await dialog.getByRole('button', {name:'取消',exact:true}).click();
  assert.equal(await page.getByRole('button', {name:'开始一键生成（0）',exact:true}).isDisabled(),true);
});

test("total limit validates, previews a partial final chapter and submits only the selected scenes", { skip: !chromium }, async t => {
  const page = await render(t);
  await page.getByRole('button', {name:'一键全选',exact:true}).click();
  await page.getByRole('button', {name:'随机选择',exact:true}).click();
  const dialog = page.getByRole('dialog', {name:'按章节随机选择'});
  const total = dialog.getByLabel('本次最多生成图片数');
  assert.equal(await total.inputValue(), '10');
  for (const value of ['', '0', '-1', '1.5', '9007199254740992']) {
    await total.fill(value);
    assert.equal(await dialog.getByRole('button', {name:'应用随机选择'}).isDisabled(), true);
    assert.match(await dialog.locator('[aria-live]').textContent(), /填写有效数量/);
  }
  await dialog.getByLabel('每章场景数量').fill('2');
  await total.fill('5');
  await dialog.getByRole('button', {name:'添加优先级'}).click();
  assert.match(await dialog.locator('[aria-live]').textContent(), /3 章 · 5 个场景，预计生成 5 张图片（本次上限 5 张）/);
  await dialog.getByRole('button', {name:'应用随机选择'}).click();
  const start = page.getByRole('button', {name:'开始一键生成（5）',exact:true});
  await start.waitFor();
  assert.equal(await page.evaluate(()=>window.calls.filter(c=>c.kind==='create').length), 0);
  await page.getByRole('button', {name:'随机选择',exact:true}).click();
  assert.equal(await total.inputValue(), '5');
  await dialog.getByRole('button', {name:'取消',exact:true}).click();
  await start.click();
  const input = await page.evaluate(()=>window.calls.find(c=>c.kind==='create').input);
  assert.equal(input.sceneIds.length, 5);
  assert.deepEqual(input.sceneIds.map(id=>id.slice(0,2)), ['c0','c0','c1','c1','c2']);
  assert.ok(input.sceneIds.every(id=>!id.endsWith('s2')), 'priority category remains in effect');
});

test("refresh failure preserves selection, refreshed locks are excluded and template changes require review", { skip: !chromium }, async t => {
  const page=await render(t);
  await page.getByRole('button',{name:'一键全选',exact:true}).click();
  await page.getByRole('button',{name:'随机选择',exact:true}).click();
  const dialog=page.getByRole('dialog',{name:'按章节随机选择'});
  await dialog.getByRole('button',{name:'添加优先级'}).click();
  await page.evaluate(()=>{window.failOptions=true});
  await dialog.getByRole('button',{name:'应用随机选择'}).click();
  await dialog.getByRole('alert').waitFor();
  assert.match(await page.locator('.ri-batch-modal>footer').textContent(),/21/);
  await page.evaluate(()=>{window.failOptions=false;window.optionsVersion=1;window.categoryCatalog={templateId:'new',categories:[]}});
  await dialog.getByRole('button',{name:'应用随机选择'}).click();
  await dialog.getByText(/请确认后再次应用/).waitFor();
  await dialog.getByRole('button',{name:'应用随机选择'}).click();
  await page.getByRole('button',{name:'开始一键生成（6）',exact:true}).waitFor();
});

test("required characters are ranked by probability, combined with AND, deduplicated and saved only on apply", { skip: !chromium }, async t => {
  const page = await render(t);
  await page.getByRole('button', {name:'随机选择',exact:true}).click();
  const dialog = page.getByRole('dialog', {name:'按章节随机选择'});
  const add = dialog.getByRole('button', {name:'添加必选角色',exact:true});
  await dialog.getByLabel('本次最多生成图片数').fill('5');
  await add.click();
  assert.deepEqual(await dialog.getByLabel('必选角色1',{exact:true}).locator('option').allTextContents(), ['旅行者 · 出现概率 100%','向导 · 出现概率 60%','同行者 · 出现概率 20%']);
  const first = dialog.getByLabel('必选角色1',{exact:true});
  await first.focus();
  await page.keyboard.press('ArrowDown');
  assert.equal(await first.inputValue(), 'second');
  assert.equal(await first.evaluate(e=>e===document.activeElement), true);
  await page.keyboard.press('ArrowDown');
  assert.equal(await first.inputValue(), 'third');
  await first.selectOption('actor');
  await add.click();
  assert.equal(await dialog.getByLabel('必选角色2',{exact:true}).inputValue(), 'second');
  assert.equal(await dialog.getByLabel('必选角色2',{exact:true}).locator('option[value="actor"]').count(), 0);
  await add.click();
  assert.equal(await add.isDisabled(), true);
  await dialog.getByRole('button',{name:'删除必选角色3',exact:true}).click();
  assert.match(await dialog.locator('[aria-live]').textContent(), /4 章 · 4 个场景/);
  await dialog.getByRole('button',{name:'应用随机选择'}).click();
  await page.getByRole('button',{name:'开始一键生成（4）',exact:true}).waitFor();
  await page.getByRole('button',{name:'随机选择',exact:true}).click();
  assert.equal(await dialog.getByLabel('必选角色2',{exact:true}).inputValue(), 'second');
  await dialog.getByRole('button',{name:'删除必选角色2',exact:true}).click();
  await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.getByRole('button',{name:'随机选择',exact:true}).click();
  assert.equal(await dialog.getByLabel('必选角色2',{exact:true}).inputValue(), 'second');
  await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.getByRole('button',{name:'开始一键生成（4）',exact:true}).click();
  assert.deepEqual(await page.evaluate(()=>window.calls.find(c=>c.kind==='create').input.sceneIds), ['c0s1','c2s1','c4s1','c6s1']);
});

test("missing required characters block refreshed selection instead of silently relaxing it", { skip: !chromium }, async t => {
  const page = await render(t);
  await page.getByRole('button',{name:'一键全选',exact:true}).click();
  await page.getByRole('button',{name:'随机选择',exact:true}).click();
  const dialog = page.getByRole('dialog',{name:'按章节随机选择'});
  await dialog.getByRole('button',{name:'添加必选角色',exact:true}).click();
  await page.evaluate(()=>{window.characters=window.characters.filter(c=>c.id!=='actor')});
  await dialog.getByRole('button',{name:'应用随机选择'}).click();
  await dialog.getByRole('alert').waitFor();
  assert.match(await dialog.getByRole('alert').textContent(), /必选角色已不可用/);
  assert.equal(await dialog.getByRole('button',{name:'应用随机选择'}).isDisabled(), true);
  assert.match(await page.locator('.ri-batch-modal>footer').textContent(), /21/);
  await dialog.getByRole('button',{name:'删除必选角色1',exact:true}).click();
  assert.equal(await dialog.getByRole('button',{name:'应用随机选择'}).isEnabled(), true);
});

test("required character editor has no fixed row limit and remains usable when no scene contains them all", { skip: !chromium }, async t => {
  const page = await render(t);
  await page.getByRole('button',{name:'关闭',exact:true}).click();
  await page.evaluate(()=>{window.characters.push(...Array.from({length:12},(_,i)=>({id:'extra'+i,name:'额外角色'+i,appearanceProbability:.1,firstChapterOrder:i,appearanceChapters:1,summarizedChapters:10})))});
  await page.getByRole('button',{name:'打开一键生成'}).click();
  await page.getByRole('button',{name:'随机选择',exact:true}).click();
  const dialog = page.getByRole('dialog',{name:'按章节随机选择'});
  const add = dialog.getByRole('button',{name:'添加必选角色',exact:true});
  for (let i=0;i<15;i++) await add.click();
  assert.equal(await dialog.locator('select[aria-label^="必选角色"]').count(),15);
  assert.equal(await add.isDisabled(),true);
  assert.equal(await dialog.getByRole('button',{name:'应用随机选择'}).isDisabled(),true);
  await dialog.getByRole('button',{name:'删除必选角色15',exact:true}).click();
  assert.equal(await add.isEnabled(),true);
  await dialog.getByRole('button',{name:'取消',exact:true}).click();
  assert.equal(await page.getByRole('button',{name:'开始一键生成（0）',exact:true}).isDisabled(),true);
});

test("skip illustrated chapters defaults off, refreshes whole chapters and persists only on apply", { skip: !chromium }, async t => {
  const page=await render(t);
  await page.getByRole('button',{name:'随机选择',exact:true}).click();
  const dialog=page.getByRole('dialog',{name:'按章节随机选择'});
  const skip=dialog.getByLabel('跳过已有插画的章节');
  assert.equal(await skip.isChecked(),false);
  await skip.check();
  await dialog.getByRole('button',{name:'取消',exact:true}).click();
  await page.getByRole('button',{name:'随机选择',exact:true}).click();
  assert.equal(await skip.isChecked(),false);
  await skip.check();
  await page.evaluate(()=>{window.illustrated=true});
  await dialog.getByRole('button',{name:'应用随机选择'}).click();
  await page.getByRole('button',{name:'开始一键生成（6）',exact:true}).waitFor();
  assert.match(await page.getByRole('status').textContent(),/另跳过 1 章已有插画/);
  assert.equal(await page.evaluate(()=>window.calls.filter(c=>c.kind==='create').length),0);
  await page.getByRole('button',{name:'随机选择',exact:true}).click();
  assert.equal(await skip.isChecked(),true);
  await skip.uncheck();
  await dialog.getByRole('button',{name:'应用随机选择'}).click();
  await page.getByRole('button',{name:'开始一键生成（7）',exact:true}).waitFor();
});

test("keyboard-height dialog reclaims shell navigation space and keeps its footer and input accessible", { skip: !chromium }, async t => {
  const page=await render(t);
  await page.getByRole('button',{name:'随机选择',exact:true}).click();
  await page.setViewportSize({width:320,height:232});
  await page.locator('main.renovel-illustrations').evaluate(e=>{e.style.top='96px';e.style.height='136px'});
  const layout=await page.locator('.ri-random-modal').evaluate(e=>({bottom:e.getBoundingClientRect().bottom,footer:e.querySelector('footer').getBoundingClientRect().bottom,content:e.querySelector('.ri-modal-content').clientHeight}));
  assert.ok(layout.bottom<=232 && layout.footer<=layout.bottom);
  assert.ok(layout.content>=80);
  await page.getByLabel('每章场景数量').fill('2');
  await page.getByLabel('本次最多生成图片数').fill('5');
  await page.getByRole('button',{name:'应用随机选择'}).click();
  await page.getByRole('button',{name:'开始一键生成（5）',exact:true}).waitFor();
});

test("sizes reset to portrait on reopening, preserve explicit ratio across models and recover from capability failure", { skip: !chromium }, async t => {
  const page=await render(t);
  const size=page.getByLabel('画面尺寸',{exact:true});
  assert.deepEqual(await page.evaluate(()=>window.calls.filter(c=>c.kind==='capabilities').map(c=>c.id)),['portrait']);
  await size.selectOption('1024x1024');
  await page.getByLabel('生图模型',{exact:true}).selectOption('other');
  await page.waitForFunction(()=>document.querySelector('select[aria-label="画面尺寸"]')?.value==='1024x1024');
  await page.getByRole('button',{name:'关闭',exact:true}).click();
  await page.getByRole('button',{name:'打开一键生成'}).click();
  await page.waitForFunction(()=>document.querySelector('select[aria-label="画面尺寸"]')?.value==='880x1328');
  await page.evaluate(()=>{window.failCapabilities=true});
  await page.getByLabel('生图模型',{exact:true}).selectOption('other');
  await page.getByRole('button',{name:'重试尺寸读取'}).waitFor();
  assert.equal(await size.isDisabled(),true);
  await page.evaluate(()=>{window.failCapabilities=false});
  await page.getByRole('button',{name:'重试尺寸读取'}).click();
  await page.waitForFunction(()=>document.querySelector('select[aria-label="画面尺寸"]')?.value==='1365x2048');
  await page.getByLabel('生图模型',{exact:true}).selectOption('portrait');
  await page.getByLabel('生图模型',{exact:true}).selectOption('other');
  await page.waitForFunction(()=>document.querySelector('select[aria-label="画面尺寸"]')?.value==='1365x2048');
});
