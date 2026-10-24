import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";
import { build } from "esbuild";

// Optional rendered regression: uses the actual legacy stylesheet cascade, never a user app.
const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || "playwright")); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }

test("illustration text action stays on one line alongside settings across native viewport sizes", { skip: !chromium }, async t => {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await page.setContent('<!doctype html><html><body style="margin:0"><div class="pipeline-workspace" data-v-f1c28e26><div class="workspace-main" data-v-f1c28e26><header class="pipeline-header" data-v-f1c28e26><div class="project-info-section" data-v-f1c28e26>项目名称</div><div class="stage-indicator-compact" data-v-f1c28e26>书籍拆分　内容总结　识别待处理</div><div class="header-actions" data-v-f1c28e26><button type="button" class="header-action-btn renovel-illustration-entry" data-v-f1c28e26>插图工作台</button><button type="button" class="header-action-btn" data-v-f1c28e26 aria-label="项目设置">⚙</button></div></header><main class="workspace-content" data-v-f1c28e26>章节导航</main></div></div></body></html>');
  // Integration loads before mobile.css; Vue's scoped stylesheet can arrive last.
  for (const file of ["illustration-integration.css", "assets/index-tAdUFASl.css", "mobile.css", "assets/Progress-BU3DqSiX.css"]) {
    await page.addStyleTag({ content: await readFile(new URL(`../public/workbench/${file}`, import.meta.url), "utf8") });
  }
  for (const [width, height] of [[320,740],[390,844],[402,874],[440,956],[844,390],[960,640],[1024,768],[1280,800],[1440,900]]) {
    await page.setViewportSize({width,height});
    const result = await page.locator(".renovel-illustration-entry").evaluate(button => {
      const bounds = button.getBoundingClientRect();
      const label = document.createRange(); label.selectNodeContents(button);
      const text = label.getBoundingClientRect();
      const settings = button.nextElementSibling.getBoundingClientRect();
      return { button:bounds.toJSON(),text:text.toJSON(),settings:settings.toJSON(),whiteSpace:getComputedStyle(button).whiteSpace,scrollWidth:button.scrollWidth,clientWidth:button.clientWidth,header:button.closest("header").getBoundingClientRect().toJSON(),overflow:document.documentElement.scrollWidth>innerWidth };
    });
    assert.equal(result.whiteSpace,"nowrap",`${width}: wrapping must not be restored by mobile.css`);
    assert.ok(result.button.height>=44,`${width}: touch target`);
    assert.ok(result.text.width<=result.button.width && result.text.height<=result.button.height,`${width}: label fits`);
    assert.ok(result.button.right<=result.settings.left+1,`${width}: settings overlap`);
    assert.ok(result.button.right<=width && result.button.left>=0,`${width}: viewport bounds`);
    assert.ok(result.button.bottom<=result.header.bottom+1,`${width}: header contains text action`);
    assert.equal(result.overflow,false,`${width}: no horizontal page overflow`);
  }
});

test("task navigation selects a character beyond page one and the exact scene without submitting work", { skip: !chromium }, async t => {
  const root = fileURLToPath(new URL("../../..", import.meta.url));
  const fixture = `
import React from "react";
import {createRoot} from "react-dom/client";
import {IllustrationWorkspace} from "./apps/ui/src/illustrations/workspace";
import {IllustrationClient} from "./apps/ui/src/illustrations/client";
const characters=Array.from({length:7},(_,i)=>({id:'character-'+i,name:'角色'+i,aliases:[],description:'角色资料'+i,appearanceProbability:1,appearanceChapters:1,summarizedChapters:1,revision:1}));
const calls=[];
const client=new IllustrationClient(async(command,args)=>{
 calls.push({command,...args});
 if(command==='get_global_defaults')return {success:true,data:{}};
 if(command!=='illustration_request'||args.method!=='GET')throw Error('Unexpected mutation');
 if(args.path.startsWith('/api/illustration-capabilities'))return {success:true,data:{sizes:[],modes:[]}};
 const page=Number(new URL('http://local'+args.path).searchParams.get('characterPage')||1);
 return {success:true,data:{projectName:'验收',characters:{items:characters.slice((page-1)*5,page*5),page,pageSize:5,total:7,totalPages:2,summarizedChapters:1},characterIndex:characters,scenes:[{id:'scene-z',chapterOrder:2,source:{chapterId:'chapter-2'},evidence:'办公室会面',reviewRequired:false}],assets:[],jobs:[],placements:[],cover:null,models:[]}};
},null);
let root;
window.mountTarget=initialTarget=>{root?.unmount();root=createRoot(document.getElementById('app'));root.render(<IllustrationWorkspace projectId="project-a" coverOnly={false} client={client} initialTarget={initialTarget}/>);};
window.calls=calls;window.mountTarget({purpose:'character',targetId:'character-6'});
`;
  const bundle = await build({absWorkingDir:root,stdin:{contents:fixture,loader:"tsx",resolveDir:root},bundle:true,platform:"browser",format:"iife",write:false,define:{"process.env.NODE_ENV":'"production"'}});
  const browser = await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page=await browser.newPage();
  await page.setContent('<!doctype html><html><body><div id="app"></div></body></html>');
  await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.locator('.ri-character.ri-selected strong').filter({hasText:'角色6'}).waitFor();
  assert.equal(await page.locator('.ri-character').count(),2);
  await page.getByRole('heading',{name:'角色6',exact:true}).waitFor();
  await page.evaluate(()=>window.mountTarget({purpose:'scene',targetId:'scene-z'}));
  await page.getByRole('heading',{name:'第 3 章场景',exact:true}).waitFor();
  assert.equal(await page.locator('.ri-sidebar select').inputValue(),'chapter-2');
  assert.equal(await page.locator('.ri-scene.ri-selected').count(),1);
  assert.equal(await page.evaluate(()=>window.calls.some(call=>call.method&&call.method!=='GET')),false);
});

test("Android navigation keeps image tasks fourth and sync/settings together at the right edge", { skip: !chromium }, async t => {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await page.setContent(`<!doctype html><html><body style="margin:0"><div class="sidebar-container" data-v-735b0bc2><div class="sidebar collapsed" data-v-e1cbdbf2><div class="menu-container" data-v-e1cbdbf2><div class="menu-section" data-v-e1cbdbf2><div class="menu-items" data-v-e1cbdbf2>
    <a class="menu-item" data-v-e1cbdbf2 href="#/projects"><span class="menu-icon">◇</span></a>
    <a class="menu-item" data-v-e1cbdbf2 href="#/model-management"><span class="menu-icon">◇</span></a>
    <a class="menu-item" data-v-e1cbdbf2 href="#/prompt-management"><span class="menu-icon">◇</span></a>
    <div class="ri-task-navigation-slot"><button class="ri-background-trigger"><svg width="20" height="20"></svg><span class="ri-background-trigger-label">图片任务</span><span class="ri-background-new">99+</span></button></div>
    <a class="menu-item renovel-settings-nav" data-v-e1cbdbf2><span class="renovel-settings-nav-label">设置</span></a>
    <a class="menu-item renovel-sync-nav" data-v-e1cbdbf2><span class="renovel-sync-nav-label">同步</span></a>
  </div></div></div></div></div></body></html>`);
  for (const file of ["../public/workbench/assets/index-tAdUFASl.css", "../src/illustrations/background-jobs.css", "../public/workbench/mobile.css"]) {
    await page.addStyleTag({ content: await readFile(new URL(file, import.meta.url), "utf8") });
  }
  await page.addStyleTag({ content: "* { transition: none !important; animation: none !important; }" });
  for (const [width, height] of [[320,740],[390,844],[402,874],[440,956],[844,390]]) {
    await page.setViewportSize({width,height});
    const bounds = await page.evaluate(() => {
      const rect = selector => document.querySelector(selector).getBoundingClientRect().toJSON();
      return {ancestors:['body','.sidebar-container','.sidebar','.menu-container','.menu-section','.menu-items'].map(selector=>({selector,box:rect(selector),display:getComputedStyle(document.querySelector(selector)).display,columns:getComputedStyle(document.querySelector(selector)).gridTemplateColumns})),firstThree:[...document.querySelectorAll('.menu-item[href]')].map(el=>el.getBoundingClientRect().toJSON()),task:rect('.ri-background-trigger'),badge:rect('.ri-background-new'),sync:rect('.renovel-sync-nav'),settings:rect('.renovel-settings-nav'),overflow:document.documentElement.scrollWidth>innerWidth};
    });
    assert.ok(bounds.firstThree[2].right<=bounds.task.left+1,`${width}: task is after the first three columns`);
    assert.ok(bounds.task.right<=bounds.sync.left+1,`${width}: sync is right of image tasks`);
    assert.equal(bounds.sync.left,bounds.settings.left,`${width}: sync and settings share the fifth column`);
    assert.ok(bounds.sync.bottom<=bounds.settings.top+1,`${width}: sync above settings`);
    for (const item of [...bounds.firstThree,bounds.task,bounds.sync,bounds.settings]) {
      assert.ok(item.width>=44 && item.height>=44,`${width}: 44px touch target ${JSON.stringify(bounds)}`);
      assert.ok(item.left>=0 && item.right<=width,`${width}: navigation remains inside viewport`);
    }
    assert.ok(bounds.badge.left>=bounds.task.left && bounds.badge.right<=bounds.task.right && bounds.badge.bottom<=bounds.task.bottom,`${width}: badge contained in its own task button`);
    assert.equal(bounds.overflow,false,`${width}: no horizontal overflow`);
  }
});

test("numbered scene reference previews follow the frozen request order, not asset creation order", { skip: !chromium }, async t => {
  const root = fileURLToPath(new URL("../../..", import.meta.url));
  const fixture = `
import React from 'react';
import {createRoot} from 'react-dom/client';
import {GenerationPanel} from './apps/ui/src/illustrations/generation-panel';
const characters=[{id:'a',name:'角色甲'},{id:'b',name:'角色乙'}];
const asset=id=>({id:'asset-'+id,projectId:'qa',purpose:'character',targetId:id,width:1,height:1,originStyleGroup:'japanese_anime'});
const client={command:async()=>({defaults:{}}),capabilities:async()=>({sizes:[{size:'1024x1536',ratio:'2:3'}],modes:['image_to_image'],maxReferenceImages:2}),acquirePreview:()=>({url:Promise.resolve('data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7'),release(){}})};
const workspace={characterIndex:characters,characters:{items:characters,page:1,totalPages:1,total:2},assets:[asset('b'),asset('a')],models:[{id:'model',name:'测试',editModelId:'model'}],jobs:[]};
createRoot(document.getElementById('app')).render(<GenerationPanel projectId="qa" purpose="scene" targetId="scene" title="场景" scene={{reviewRequired:false,candidateCharacterIds:['a','b'],participantSelectionRequired:false,draft:{charactersConfirmed:true,characterIds:['a','b'],description:'同场'}}} workspace={workspace} client={client} onRefresh={async()=>{}} onJob={()=>{}} onOpenCharacter={()=>{}} savedDraft={{modelId:'model',mode:'image_to_image',referenceAssetIds:['asset-a','asset-b'],participantCharacterIds:['a','b']}} />);
`;
  const bundle = await build({absWorkingDir:root,stdin:{contents:fixture,loader:'tsx',resolveDir:root},bundle:true,platform:'browser',format:'iife',write:false,define:{'process.env.NODE_ENV':'"production"'}});
  const browser = await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page = await browser.newPage();
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await page.setContent('<div id="app"></div>');
  await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.locator('.ri-reference-strip > div').first().waitFor();
  assert.deepEqual(await page.locator('.ri-reference-strip > div > span').allTextContents(),['参考图 1 · 角色甲','参考图 2 · 角色乙']);
  await page.locator('.ri-reference-strip button').first().click();
  assert.deepEqual(await page.locator('.ri-reference-strip > div > span').allTextContents(),['参考图 1 · 角色乙']);
  assert.deepEqual(errors,[]);
});
