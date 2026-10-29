import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || 'playwright')); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }
const root = fileURLToPath(new URL('../../..', import.meta.url));
const fixture = `
import React from 'react';
import {createRoot} from 'react-dom/client';
import {IllustrationWorkspace} from './apps/ui/src/illustrations/workspace';
const scenes=Array.from({length:14},(_,i)=>({id:'scene-'+i,chapterOrder:Math.floor(i/7),chapterTitle:'第'+(Math.floor(i/7)+1)+'章',categoryName:'旅行',source:{chapterId:'chapter-'+Math.floor(i/7)},evidence:'成年旅人一起修复灯塔。',reviewRequired:false,candidateCharacterIds:[],draft:{description:'灯塔',characterIds:[],revision:1}}));
const assets=Array.from({length:8},(_,i)=>({id:'image-'+i,projectId:'qa',targetId:'scene-13',purpose:'scene',width:640,height:960,originStyleGroup:'japanese_anime'}));
assets.push({...assets[0],id:'other-image',targetId:'scene-0'});
const data={projectName:'定位验收',characters:{items:[],page:1,totalPages:1,total:0,summarizedChapters:2},characterIndex:[],assets,scenes,models:[],jobs:[],placements:[],cover:null};
const batch={id:'batch',projectId:'qa',purpose:'scene',status:'running',total:14,succeeded:2,scenes:scenes.map((s,i)=>({id:'item-'+i,batchId:'batch',projectId:'qa',sceneId:s.id,chapterId:s.source.chapterId,chapterOrder:s.chapterOrder,status:i===13?'placement_pending':i===0?'succeeded':'queued',assetId:i===13?'image-7':i===0?'other-image':null,promptAttempts:1,imageAttempts:1}))};
const state={data,batch,reads:0,batchReads:0,fail:false,hold:false,pending:[]};window.fixture=state;
const client={capabilities:async()=>({sizes:[],modes:[]}),workspace:async()=>{state.reads++;if(state.hold)await new Promise(r=>state.pending.push(r));if(state.fail)throw Error('资料读取失败');return structuredClone(data)},getBatch:async()=>{state.batchReads++;return structuredClone(batch)},batchOptions:async()=>({defaults:{},models:[],batches:[],scenes:scenes.map(scene=>({scene})),characters:[]}),command:async()=>({defaults:{},models:[],templates:[]}),acquirePreview:()=>({url:Promise.resolve('data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7'),release:()=>{}})};
createRoot(document.getElementById('app'),{onUncaughtError:e=>{window.fixture.error=String(e.stack)}}).render(<div className='renovel-illustrations' style={{inset:0}}><div className='ri-overlay-content'><IllustrationWorkspace projectId='qa' client={client} coverOnly={false} initialBatchId='batch'/></div></div>);
`;
let bundle;
async function render(t) {
  bundle ??= await build({absWorkingDir:root,stdin:{contents:fixture,loader:'tsx',resolveDir:root},bundle:true,write:false,format:'iife',define:{'process.env.NODE_ENV':'"production"'}});
  const browser = await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  const page = await browser.newPage({viewport:{width:390,height:844}});
  page.setDefaultTimeout(6000);
  const errors=[];page.on('pageerror',e=>errors.push(e.message));t.after(async()=>{try{assert.deepEqual(errors,[]);assert.equal(await page.evaluate(()=>window.fixture?.error),undefined);}finally{await browser.close();}});
  await page.route('http://127.0.0.1:32128/**',r=>r.fulfill({contentType:'text/html',body:'<!doctype html><div id="app"></div>'}));
  await page.goto('http://127.0.0.1:32128/');
  await page.addStyleTag({content:await readFile(new URL('../src/illustrations/styles.css',import.meta.url),'utf8')});
  await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.getByRole('heading',{name:'一键生成进度',exact:true}).waitFor();
  return page;
}

test('completed images cross chapter, scene and asset pages, focus once, and return to live progress', {skip:!chromium}, async t=>{
  const page=await render(t);
  assert.equal(await page.getByRole('button',{name:'查看插图',exact:true}).count(),2);
  await page.locator('[data-scene-id="scene-13"]').scrollIntoViewIfNeeded();
  const scroll=await page.locator('.ri-batch-progress').evaluate(e=>e.scrollTop);
  await page.locator('[data-scene-id="scene-13"]').click();
  const card=page.locator('[data-asset-id="image-7"]');
  await page.waitForFunction(()=>document.activeElement?.getAttribute('data-asset-id')==='image-7');
  assert.equal(await page.locator('.ri-sidebar select').inputValue(),'chapter-1');
  assert.match(await page.locator('.ri-scene.ri-selected').innerText(),/场景7/);
  assert.equal(await page.locator('.ri-library .ri-asset').count(),2);
  const rect=await card.boundingBox();assert.ok(rect.y<844&&rect.y+rect.height>0);
  await page.getByRole('button',{name:'返回生成进度',exact:true}).click();
  await page.waitForFunction(()=>document.activeElement?.getAttribute('data-scene-id')==='scene-13');
  assert.ok(Math.abs(await page.locator('.ri-batch-progress').evaluate(e=>e.scrollTop)-scroll)<2);
  await page.evaluate(()=>{fixture.batch.status='completed';fixture.batch.succeeded=14;});
  await page.locator('[data-scene-id="scene-13"]').click();
  await card.waitFor();
  await page.getByRole('button',{name:'返回生成进度',exact:true}).click();
  await page.waitForFunction(()=>document.querySelector('.ri-batch-summary strong')?.textContent==='14 / 14 个场景已完成');
});

test('missing scene, removed image and load errors keep the batch visible', {skip:!chromium}, async t=>{
  const page=await render(t);
  await page.evaluate(()=>{fixture.fail=true;});
  await page.locator('[data-scene-id="scene-13"]').click();
  await page.getByRole('alert').filter({hasText:'资料读取失败'}).waitFor();
  await page.evaluate(()=>{fixture.fail=false;fixture.data.assets=fixture.data.assets.filter(x=>x.id!=='image-7');});
  await page.locator('[data-scene-id="scene-13"]').click();
  await page.getByRole('alert').filter({hasText:'此插图已不存在'}).waitFor();
  await page.evaluate(()=>{fixture.data.scenes=fixture.data.scenes.filter(x=>x.id!=='scene-13');});
  await page.locator('[data-scene-id="scene-13"]').click();
  await page.getByRole('alert').filter({hasText:'此场景已不存在'}).waitFor();
  await page.getByRole('heading',{name:'一键生成进度',exact:true}).waitFor();
});

test('asset focus waits for the modal to release inert before the next native frame', {skip:!chromium}, async t=>{
  const page=await render(t);
  await page.evaluate(()=>{
    const schedule=window.requestAnimationFrame.bind(window);
    window.requestAnimationFrame=callback=>{
      if(document.querySelector('.ri-overlay-content[inert]')){
        callback(performance.now());
        return 0;
      }
      return schedule(callback);
    };
  });
  await page.locator('[data-scene-id="scene-0"]').click();
  await page.waitForFunction(()=>document.activeElement?.getAttribute('data-asset-id')==='other-image');
  assert.equal(await page.locator('.ri-overlay-content').getAttribute('inert'),null);
});

test('latest navigation wins and closing the dialog cancels pending navigation', {skip:!chromium}, async t=>{
  const page=await render(t);
  await page.evaluate(()=>{fixture.hold=true;});
  await page.locator('[data-scene-id="scene-13"]').click();
  await page.locator('[data-scene-id="scene-0"]').click();
  await page.evaluate(()=>{fixture.pending[1]();});
  await page.locator('[data-asset-id="other-image"]').waitFor();
  await page.evaluate(()=>{fixture.pending[0]();fixture.hold=false;});
  assert.equal(await page.locator('.ri-sidebar select').inputValue(),'chapter-0');
  await page.getByRole('button',{name:'返回生成进度',exact:true}).click();
  await page.evaluate(()=>{fixture.hold=true;fixture.pending=[];});
  await page.locator('[data-scene-id="scene-13"]').click();
  await page.locator('.ri-batch-modal>header').getByRole('button',{name:'关闭',exact:true}).click();
  await page.evaluate(()=>{fixture.pending[0]();fixture.hold=false;});
  assert.equal(await page.locator('.ri-sidebar select').inputValue(),'chapter-0');
});
