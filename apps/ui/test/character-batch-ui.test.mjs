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
import React,{useState} from 'react';import{createRoot}from'react-dom/client';
import{CharacterBatchGenerationDialog}from'./apps/ui/src/illustrations/character-batch-generation';
const characters=Array.from({length:21},(_,i)=>({id:'c'+i,name:i===0?'角色姓名很长也需要在两列中完整显示':'角色'+i,appearanceProbability:(30-i)/30,appearanceChapters:30-i,summarizedChapters:30,firstChapterOrder:i,revision:1,aliases:[],description:'中性角色',primaryPortraitAssetId:i===0?'a0':null}));
const portraits=[{id:'a0',targetId:'c0',originStyleGroup:'photorealistic'},{id:'a1',targetId:'c1',originStyleGroup:'photorealistic'},{id:'a2',targetId:'c1',originStyleGroup:'japanese_game_cg'}].map(a=>({...a,projectId:'qa',purpose:'character',mimeType:'image/png',width:1024,height:1536,createdAt:1}));
const models=[{id:'both',name:'双模式模型',generationModelId:'gen',editModelId:'edit'},{id:'text',name:'仅文生图模型',generationModelId:'gen',editModelId:''}];
window.calls=[];window.failOptions=false;window.filled=false;window.locked=false;
const options=()=>({purpose:'character',scenes:[],characters,models,defaults:{imageModelId:'both',mode:'text_to_image'},batches:[],characterOptions:characters.map(c=>({character:c,portraits:portraits.filter(a=>a.targetId===c.id).concat(window.filled?[{id:'fresh-'+c.id,projectId:'qa',targetId:c.id,purpose:'character',originStyleGroup:'japanese_anime',width:1,height:1}]:[]),activeStyleIds:window.locked&&c.id==='c0'?['photorealistic']:[]}))});
const client={command:async()=>({models:[],templates:[{id:'template',name:'立绘模板'}]}),characterBatchOptions:async()=>{if(window.failOptions)throw new Error('fixture refresh failed');return options()},
capabilities:async id=>({sizes:[{size:'1024x1024',ratio:'1:1'},{size:'1024x1536',ratio:'2:3'},{size:'2048x3072',ratio:'2:3'}],modes:id==='both'?['text_to_image','image_to_image']:['text_to_image'],resolution:{parameter:'resolution',options:[{value:'1K',sizes:['1024x1024','1024x1536']},{value:'2K',sizes:['2048x3072']}]}}),
createCharacterBatch:async(projectId,input)=>{window.calls.push(input);return{batch:{id:'batch',purpose:'character',status:'completed',succeeded:0,failed:0,skipped:0,cancelled:0,total:0,scenes:[],characterItems:[]}}}};
const started=()=>{};
function App(){const[open,setOpen]=useState(true);return <main className="renovel-illustrations" style={{inset:0}}><div className="ri-overlay-content"><button onClick={()=>setOpen(true)}>打开角色批次</button></div>{open?<CharacterBatchGenerationDialog projectId="qa" projectName="角色批次测试" client={client} onStarted={started} onClose={()=>setOpen(false)} onOpenCharacter={()=>{}}/>:null}</main>}
createRoot(document.getElementById('app')).render(<App/>);
`;
let bundle;
async function render(t, viewport = { width: 390, height: 844 }) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport }); page.setDefaultTimeout(6000);
  const errors=[];page.on("pageerror",error=>errors.push(error.message));t.after(()=>assert.deepEqual(errors,[]));
  await page.route("http://127.0.0.1:32124/**", route => route.fulfill({ contentType:"text/html",body:'<!doctype html><html><body style="margin:0"><div id="app"></div></body></html>' }));
  await page.goto("http://127.0.0.1:32124/");
  await page.addStyleTag({content:await readFile(new URL("../src/illustrations/styles.css",import.meta.url),"utf8")});
  bundle ??= await build({ absWorkingDir:root,stdin:{contents:fixture,loader:"tsx",resolveDir:root},bundle:true,platform:"browser",format:"iife",write:false,define:{"process.env.NODE_ENV":'"production"'} });
  await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.waitForFunction(()=>document.querySelector('select[aria-label="分辨率"]')?.value==='1K');
  return page;
}

test("character selection keeps two columns and all pages; skip toggle changes counts without clearing choices",{skip:!chromium},async t=>{
  const page=await render(t);
  assert.equal(await page.getByRole('checkbox',{name:/选择角色/}).count(),10);
  assert.equal(await page.locator('.ri-batch-character-grid input:checked').count(),0);
  assert.equal(await page.getByLabel('跳过已有角色立绘').isChecked(),false);
  await page.getByRole('button',{name:'3D',exact:false}).click();
  await page.getByRole('button',{name:'一键全选',exact:true}).click();
  await page.getByRole('button',{name:'开始生成（42 张）'}).waitFor();
  await page.getByLabel('跳过已有角色立绘').check();
  await page.getByRole('button',{name:'开始生成（39 张）'}).waitFor();
  assert.match(await page.getByRole('status').textContent(),/跳过已有 3 张，其中 1 位角色/);
  await page.getByRole('button',{name:'下一页',exact:true}).click();
  assert.equal(await page.locator('.ri-batch-character-grid input:checked').count(),10);
  await page.getByRole('button',{name:'下一页',exact:true}).click();
  assert.equal(await page.getByRole('checkbox',{name:/选择角色/}).count(),1);
  await page.getByRole('button',{name:'一键反选',exact:true}).click();
  assert.equal(await page.getByRole('button',{name:'开始生成（0 张）'}).isDisabled(),true);
  await page.getByRole('button',{name:'一键全选',exact:true}).click();
  await page.getByRole('button',{name:'开始生成（39 张）'}).click();
  const calls=await page.evaluate(()=>window.calls);assert.equal(calls.length,1);assert.equal(calls[0].characterIds.length,21);assert.equal(calls[0].skipExistingPortraits,true);assert.equal(calls[0].styleIds.length,2);
});

test("appearance selection replaces across pages, refreshes eligibility, keeps choices on failure and accepts zero matches",{skip:!chromium},async t=>{
  const page=await render(t);
  await page.getByRole('button',{name:'一键全选',exact:true}).click();
  await page.getByRole('button',{name:'按出现率勾选',exact:true}).click();
  const dialog=page.getByRole('dialog',{name:'按出现率勾选',exact:true});
  for(const value of ['','-1','101','50.001']){await dialog.getByRole('textbox').fill(value);assert.equal(await dialog.getByRole('button',{name:'确认勾选'}).isDisabled(),true);}
  await dialog.getByRole('textbox').fill('50');
  await page.evaluate(()=>{window.failOptions=true});await dialog.getByRole('button',{name:'确认勾选'}).click();await dialog.getByRole('alert').waitFor();
  assert.match(await page.locator('.ri-character-batch-modal>footer').textContent(),/21 张/);
  await page.evaluate(()=>{window.failOptions=false;window.locked=true});await dialog.getByRole('button',{name:'确认勾选'}).click();
  await page.getByRole('button',{name:'开始生成（15 张）'}).waitFor();assert.equal(await page.evaluate(()=>window.calls.length),0);
  await page.getByRole('button',{name:'按出现率勾选',exact:true}).click();await dialog.getByRole('textbox').fill('100');await dialog.getByRole('button',{name:'确认勾选'}).click();
  assert.equal(await page.getByRole('button',{name:'开始生成（0 张）'}).isDisabled(),true);
});

test("image mode has independent references and model/resolution controls; mode switch clears roles only",{skip:!chromium},async t=>{
  const page=await render(t);
  await page.getByLabel('分辨率',{exact:true}).selectOption('2K');assert.equal(await page.getByLabel('画面比例',{exact:true}).inputValue(),'2048x3072');
  await page.getByLabel('图像模型',{exact:true}).selectOption('text');await page.waitForFunction(()=>document.querySelector('select[aria-label="分辨率"]').value==='1K');
  await page.getByRole('button',{name:'3D',exact:false}).click();await page.getByLabel('跳过已有角色立绘').check();await page.getByRole('button',{name:'一键全选',exact:true}).click();
  await page.getByRole('button',{name:'图生图',exact:true}).click();assert.equal(await page.locator('.ri-batch-character-grid input:checked').count(),0);
  await page.waitForFunction(()=>document.querySelector('.ri-form-grid select')?.value==='both');
  assert.equal(await page.getByLabel('跳过已有角色立绘').count(),0);
  await page.getByRole('button',{name:'一键全选',exact:true}).click();
  assert.equal(await page.getByRole('button',{name:'开始生成（2 张）'}).isDisabled(),true);
  assert.equal(await page.getByLabel('角色姓名很长也需要在两列中完整显示的参考立绘').inputValue(),'a0');
  await page.getByLabel('角色1的参考立绘').selectOption('a2');
  await page.getByRole('button',{name:'开始生成（2 张）'}).click();
  const [body]=await page.evaluate(()=>window.calls);assert.deepEqual(body.styleIds,[]);assert.equal(body.skipExistingPortraits,false);assert.deepEqual(body.referenceAssetByCharacter,{c0:'a0',c1:'a2'});
});

test("keyboard-height and narrow screens retain two columns, reachable footer and modal focus",{skip:!chromium},async t=>{
  const page=await render(t,{width:320,height:740});
  const layout=await page.locator('.ri-batch-character-grid').evaluate(element=>({columns:getComputedStyle(element).gridTemplateColumns.split(' ').length,overflow:element.scrollWidth>element.clientWidth}));
  assert.equal(layout.columns,2);assert.equal(layout.overflow,false);
  await page.getByRole('button',{name:'按出现率勾选',exact:true}).click();await page.setViewportSize({width:320,height:280});
  const box=await page.locator('.ri-appearance-modal-mask .ri-modal').evaluate(element=>({bottom:element.getBoundingClientRect().bottom,footer:element.querySelector('footer').getBoundingClientRect().bottom}));
  assert.ok(box.bottom<=280);assert.ok(box.footer<=280);
  await page.getByRole('dialog',{name:'按出现率勾选',exact:true}).getByRole('textbox').fill('50');await page.keyboard.press('Escape');
  assert.equal(await page.getByRole('button',{name:'按出现率勾选',exact:true}).evaluate(element=>element===document.activeElement),true);
});
