import assert from 'node:assert/strict';
import { build } from 'esbuild';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || 'playwright')); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }
const root = fileURLToPath(new URL('../../..', import.meta.url));
const fixture = `
import React from 'react';
import {createRoot} from 'react-dom/client';
import {IllustrationClient} from './apps/ui/src/illustrations/client';
import {IllustrationWorkspace} from './apps/ui/src/illustrations/workspace';
let characters=Array.from({length:7},(_,i)=>({id:'character-'+i,name:'角色'+i,aliases:[],description:'办公室成年职员'+i,appearanceProbability:1,appearanceChapters:1,summarizedChapters:1,firstChapterOrder:0,revision:1}));
const calls=[],redirects={'old-6':'character-6'};
const input=(targetId,purpose='character')=>({projectId:'qa',purpose,targetId,mode:'text_to_image',styleId:'japanese_anime',requestedSize:'1024x1536',userInstructions:'普通便衣、自然站姿',referenceAssetIds:[],participantCharacterIds:[],unknownStyleConfirmed:false,contextRevision:'old-context'});
const jobs=[{id:'active-old',status:'sent',createdAt:1,request:{...input('old-6'),effectivePrompt:'旧角色进行中的任务',modelId:'image'}},{id:'completed-old',status:'succeeded',createdAt:2,request:{...input('old-6'),effectivePrompt:'旧角色已完成的任务',modelId:'image'}}];
const drafts=[['old-6','character','old'],['character-6','character','new'],['character-1','character','other'],['old-6','scene','scene']].map(([targetId,purpose,id])=>({draft:{id,purpose,targetId,revision:1,effectivePrompt:'历史-'+id,generatedPrompt:'历史-'+id,context:{templateVersion:'illustration-draft-v4',contextHash:'old-context'}},input:input(targetId,purpose)}));
const originalReceipts=JSON.stringify({jobs,drafts});
const client=new IllustrationClient(async(command,args)=>{
 calls.push({command,...args});
 if(command==='get_global_defaults')return {defaults:{imageModelId:'image'}};
 if(command!=='illustration_request'||args.method!=='GET')throw Error('Unexpected mutation');
 if(args.path.startsWith('/api/illustration-capabilities'))return {sizes:[{size:'1024x1536',ratio:'2:3'}],modes:['text_to_image','image_to_image'],maxReferences:8};
 if(args.path.endsWith('/illustration-prompt-drafts'))return structuredClone({drafts});
 if(args.path.includes('/jobs/'))return {job:structuredClone(jobs.find(job=>args.path.endsWith('/'+job.id)))};
 const page=Number(new URL('http://local'+args.path).searchParams.get('characterPage')||1);
 return structuredClone({projectName:'验收',characters:{items:characters.slice((page-1)*5,page*5),page,pageSize:5,total:characters.length,totalPages:Math.ceil(characters.length/5),summarizedChapters:1},characterIndex:characters,characterRedirects:redirects,scenes:[],assets:[],jobs,placements:[],cover:null,models:[{id:'image',name:'测试图像模型',generationModelId:'fake-gen',editModelId:'fake-edit'}]});
},null);
let root;
function mount(targetId='old-6'){root?.unmount();root=createRoot(document.getElementById('app'));root.render(<IllustrationWorkspace projectId='qa' coverOnly={false} client={client} initialTarget={{purpose:'character',targetId}}/>)}
window.fixture={calls,jobs,drafts,originalReceipts,mount,mergeCurrent(){redirects['character-0']='character-6';characters=characters.filter(c=>c.id!=='character-0')}};mount();
`;
const bundle = await build({absWorkingDir:root,stdin:{contents:fixture,loader:'tsx',resolveDir:root},bundle:true,platform:'browser',format:'iife',write:false,define:{'process.env.NODE_ENV':'"production"'}});

async function render(t) {
  const browser = await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page = await browser.newPage(); page.setDefaultTimeout(5000);
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  t.after(()=>assert.deepEqual(errors,[]));
  await page.setContent('<!doctype html><html><body><div id="app"></div></body></html>');
  await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.getByRole('heading',{name:'角色6',exact:true}).waitFor();
  return page;
}

test('a merged-character deep link reaches page two and keeps its original active task blocking duplicate generation',{skip:!chromium},async t=>{
  const page=await render(t);
  assert.equal(await page.locator('.ri-character').count(),2);
  assert.equal(await page.locator('.ri-character.ri-selected strong').textContent(),'角色6');
  await page.locator('[aria-label="当前对象生成任务"] [data-job-status="sent"]').waitFor();
  await page.getByLabel('可编辑的生成提示词').fill('普通办公室角色立绘');
  assert.equal(await page.locator('.ri-generate-footer button').isDisabled(),true);
  assert.equal(await page.evaluate(()=>JSON.stringify({jobs:window.fixture.jobs,drafts:window.fixture.drafts})===window.fixture.originalReceipts),true);
  assert.equal(await page.evaluate(()=>window.fixture.calls.some(call=>call.method&&call.method!=='GET')),false);
});

test('history and completed-task reuse resolve merged roles without altering stored provenance',{skip:!chromium},async t=>{
  const page=await render(t);
  await page.getByRole('button',{name:'历史提示词',exact:true}).click();
  assert.equal(await page.locator('.ri-prompt-history article').count(),2);
  await page.locator('.ri-prompt-history article').filter({hasText:'历史-old'}).getByRole('button',{name:'载入此版'}).click();
  assert.ok(await page.locator('.ri-generator textarea').count(),(await page.locator('body').innerText()).slice(0,2000));
  assert.equal(await page.getByPlaceholder('补充构图、服饰、动作或希望修改的内容').inputValue(),'普通便衣、自然站姿');
  assert.equal(await page.getByLabel('可编辑的生成提示词').inputValue(),'');
  await page.getByText('这版记录中的角色已合并；',{exact:false}).waitFor();
  await page.getByRole('button',{name:'生成记录',exact:false}).click();
  await page.locator('.ri-job-list article').filter({hasText:'旧角色已完成的任务'}).getByRole('button',{name:'载入此草稿'}).click();
  await page.getByRole('heading',{name:'角色6',exact:true}).waitFor();
  await page.getByText('任务中的角色已合并；',{exact:false}).waitFor();
  assert.equal(await page.getByLabel('可编辑的生成提示词').inputValue(),'');
  assert.equal(await page.evaluate(()=>JSON.stringify({jobs:window.fixture.jobs,drafts:window.fixture.drafts})===window.fixture.originalReceipts),true);
  assert.equal(await page.evaluate(()=>window.fixture.calls.some(call=>call.method&&call.method!=='GET')),false);
});

test('refreshing after the selected role merges follows its canonical role even on another page',{skip:!chromium},async t=>{
  const page=await render(t);
  await page.evaluate(()=>window.fixture.mount('character-0'));
  await page.getByRole('heading',{name:'角色0',exact:true}).waitFor();
  await page.evaluate(()=>window.fixture.mergeCurrent());
  await page.getByRole('button',{name:'刷新资料',exact:true}).click();
  await page.getByRole('heading',{name:'角色6',exact:true}).waitFor();
  assert.equal(await page.locator('.ri-character.ri-selected strong').textContent(),'角色6');
  assert.equal(await page.locator('.ri-character').count(),1);
});
