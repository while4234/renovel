import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { build } from 'esbuild';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

// Isolated real React/Chrome lifecycle checks with an in-memory bridge fixture.
// No installed app, user project, model request, or native storage is accessed.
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
import {BackgroundJobs} from './apps/ui/src/illustrations/background-jobs';
import {applySelection} from './packages/skin/src/apply';
const input=(targetId,projectId='qa')=>({projectId,purpose:'character',targetId,mode:'text_to_image',styleId:'japanese_anime',requestedSize:'1024x1536',userInstructions:'普通办公室便装',referenceAssetIds:[],participantCharacterIds:[],unknownStyleConfirmed:false,contextRevision:'context'});
const characters=['a','b'].map(id=>({id,name:id==='a'?'角色甲':'角色乙',aliases:[],description:'办公室成年职员',appearanceProbability:1,appearanceChapters:1,summarizedChapters:1,firstChapterOrder:0,revision:1,primaryPortraitAssetId:'asset-'+id}));
const jobs=[['job-a','failed','draft-a','a'],['job-unknown','unknown','shared','a'],['job-active','running','shared','a'],['job-b','failed','draft-b','b'],['job-other','succeeded','draft-other','a','other']].map(([id,status,promptDraftId,targetId,projectId='qa'])=>({id,projectId,status,createdAt:100,updatedAt:101,error:null,assetId:status==='succeeded'?'asset-a':null,request:{...input(targetId,projectId),modelId:'image',promptDraftId,effectivePrompt:'提示词-'+promptDraftId}}));
const drafts=[['draft-a','a',1],['draft-a-revision-2','a',2],['shared','a',1],['draft-b','b',1]].map(([id,targetId,revision])=>({draft:{id,purpose:'character',targetId,draftKey:targetId==='a'?'same-key':'b-key',revision,effectivePrompt:'提示词-'+id,generatedPrompt:'提示词-'+id,context:{templateVersion:'illustration-draft-v5',contextHash:'context'}},input:input(targetId)}));
const assets=characters.map(c=>({id:'asset-'+c.id,projectId:'qa',purpose:'character',targetId:c.id,blobHash:'pixels-'+c.id,mimeType:'image/png',width:1024,height:1536,byteLen:3,requestedSize:'1024x1536',originStyleGroup:'japanese_anime',createdAt:1}));
const cover={assetId:'asset-a'},placements=[{id:'placement',sceneId:'scene',assetId:'asset-b',status:'valid',caption:'办公室'}];
const state={calls:[],jobs,drafts,assets,cover,placements,characters,deletedJobs:new Set(),deletedDrafts:new Set(),heldHistory:[],heldWorkspace:[],heldDelete:[],holdDelete:false,holdHistory:false,holdNextWorkspace:false,failDelete:false};
const preserved=()=>JSON.stringify({assets,cover,placements,primary:characters.map(c=>c.primaryPortraitAssetId)});
state.originalPreserved=preserved(); state.preserved=preserved;
const visibleJobs=()=>jobs.filter(j=>!state.deletedJobs.has(j.id));
const overview=()=>visibleJobs().map(j=>({id:j.id,projectId:j.projectId,projectName:j.projectId==='qa'?'办公室验收':'其他项目',status:j.status,purpose:j.request.purpose,targetId:j.request.targetId,assetId:j.assetId,error:j.error,createdAt:j.createdAt,updatedAt:j.updatedAt}));
function remove(selections){
 if(state.failDelete)throw Error('fixture database commit failed');
 const deletedJobIds=[],deletedPromptDraftIds=[],skipped=[];
 for(const s of selections){
  const j=visibleJobs().find(j=>j.id===s.jobId&&j.projectId===s.projectId);
  const reason=!j?'missing':['queued','sent','running'].includes(j.status)?'active':j.status!==s.expectedStatus||j.updatedAt!==s.expectedUpdatedAt?'changed':null;
  if(reason)skipped.push({jobId:s.jobId,reason});else{state.deletedJobs.add(j.id);deletedJobIds.push(j.id)}
 }
 for(const id of deletedJobIds){
  const draftId=jobs.find(j=>j.id===id).request.promptDraftId;
  if(draftId&&!visibleJobs().some(j=>j.request.promptDraftId===draftId)){state.deletedDrafts.add(draftId);deletedPromptDraftIds.push(draftId)}
 }
 return {deletedJobIds,deletedPromptDraftIds:[...new Set(deletedPromptDraftIds)],skipped};
}
const client=new IllustrationClient(async(command,args)=>{
 state.calls.push({command,...args});
 if(command==='get_global_defaults')return {defaults:{imageModelId:'image'}};
 if(command==='illustration_asset_url')return {url:'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVQIHWP4z8DwHwAFgAI/ScLbtAAAAABJRU5ErkJggg=='};
 if(command==='illustration_release_asset_url')return {};
 if(command!=='illustration_request')throw Error('Unexpected fixture command');
 const {method,path,body}=args;
 if(method==='POST'&&path==='/api/illustration-jobs/delete')return state.holdDelete?new Promise(resolve=>state.heldDelete.push(()=>resolve(remove(body.jobs)))):remove(body.jobs);
 if(method==='POST'&&path.endsWith('/abandon')){
  const j=visibleJobs().find(j=>path.endsWith('/'+j.id+'/abandon'));
  if(!j||j.status!=='unknown')throw Error('fixture changed unknown job');
  const result=remove([{projectId:j.projectId,jobId:j.id,expectedStatus:j.status,expectedUpdatedAt:j.updatedAt}]);
  return {...result,job:{...j,status:'abandoned'}};
 }
 if(method!=='GET')throw Error('Unexpected fixture mutation '+method+' '+path);
 if(path==='/api/illustration-jobs')return structuredClone({jobs:overview()});
 if(path.startsWith('/api/illustration-capabilities'))return {sizes:[{size:'1024x1536',ratio:'2:3'}],modes:['text_to_image','image_to_image'],maxReferences:8};
 if(path.endsWith('/illustration-prompt-drafts')){
  const snapshot=structuredClone({drafts:drafts.filter(row=>!state.deletedDrafts.has(row.draft.id))});
  return state.holdHistory?new Promise(resolve=>state.heldHistory.push(()=>resolve(snapshot))):snapshot;
 }
 if(path.includes('/jobs/'))return {job:structuredClone(visibleJobs().find(j=>path.endsWith('/'+j.id)))};
 const snapshot=structuredClone({projectName:'办公室验收',characters:{items:characters,page:1,pageSize:5,total:2,totalPages:1,summarizedChapters:1},characterIndex:characters,scenes:[],assets,jobs:visibleJobs().filter(j=>j.projectId==='qa'),placements,cover,models:[{id:'image',name:'测试模型',generationModelId:'fixture-only',editModelId:'fixture-edit'}]});
 if(state.holdNextWorkspace){state.holdNextWorkspace=false;return new Promise(resolve=>state.heldWorkspace.push(()=>resolve(snapshot)))}
 return snapshot;
},null);
state.releaseHistory=()=>{state.holdHistory=false;state.heldHistory.splice(0).forEach(resolve=>resolve())};
state.releaseWorkspace=()=>state.heldWorkspace.splice(0).forEach(resolve=>resolve());
state.releaseDelete=()=>{state.holdDelete=false;state.heldDelete.splice(0).forEach(resolve=>resolve())};
state.client=client; window.fixture=state;
applySelection(document,{schemaVersion:1,mode:'light',customSkinId:null,updatedAt:1});
createRoot(document.getElementById('app')).render(<><div className='renovel-illustrations'><div className='ri-overlay-content'><IllustrationWorkspace projectId='qa' coverOnly={false} client={client}/></div></div><BackgroundJobs client={client} onOpen={()=>{}}/></>);
`;
const bundle = await build({absWorkingDir:root,stdin:{contents:fixture,loader:'tsx',resolveDir:root},bundle:true,platform:'browser',format:'iife',write:false,loader:{'.css':'empty'},define:{'process.env.NODE_ENV':'"production"'}});
const css = (await Promise.all(['styles.css','background-jobs.css'].map(name=>readFile(new URL('../src/illustrations/'+name,import.meta.url),'utf8')))).join('\n');
const button=(page,name)=>name==='生成记录'?page.locator('.ri-tabs button').filter({hasText:name}):page.getByRole('button',{name,exact:true});
const globalRow=(page,id)=>page.locator('.ri-background-list article[data-job-id="'+id+'"]');
const projectRow=(page,id)=>page.locator('.ri-job-list article[data-job-id="'+id+'"]');
const promptField=page=>page.getByLabel('可编辑的生成提示词');
async function render(t){
 const browser=await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
 const page=await browser.newPage({viewport:{width:1280,height:800}});page.setDefaultTimeout(5000);
 const errors=[];page.on('pageerror',e=>errors.push(e.message));
 t.after(async()=>{try{assert.deepEqual(errors,[]);assert.equal(await page.evaluate(()=>window.fixture.preserved()),await page.evaluate(()=>window.fixture.originalPreserved),'assets, cover, placements and primary portraits untouched');assert.equal(await page.evaluate(()=>window.fixture.calls.some(c=>c.method==='POST'&&c.path.endsWith('/jobs'))),false,'no image generation');}finally{await browser.close()}});
 await page.route('**/*',route=>route.fulfill({contentType:'text/html',body:'<!doctype html><html><body><nav class="sidebar-container"><div class="menu-items"></div></nav><div id="app"></div></body></html>'}));
 await page.goto('http://127.0.0.1:32129/history-delete-fixture');
 await page.addStyleTag({content:css+'\nbody{margin:0;font-family:Arial;color:var(--text-primary)}.sidebar-container{width:48px}.menu-items{display:flex;flex-direction:column}.renovel-illustrations{inset:0 0 0 50px}'});
 await page.addScriptTag({content:bundle.outputFiles[0].text});
 await page.getByRole('heading',{name:'角色甲',exact:true}).waitFor();
 await page.locator('.ri-background-trigger').waitFor();
 return page;
}
async function deleteGlobal(page,id){
 await page.locator('.ri-background-trigger').click();
 await globalRow(page,id).getByRole('button',{name:'删除通知',exact:true}).click();
 await button(page,'确认清理通知').click();
 await page.getByRole('alertdialog').waitFor({state:'detached'});
 await button(page,'关闭媒体任务面板').click();
}
async function openHistory(page){await button(page,'历史提示词').click();await page.locator('.ri-prompt-history').waitFor()}
async function loadDraft(page,id){await openHistory(page);await page.locator('.ri-prompt-history article').filter({has:page.locator('p.ri-hint',{hasText:'提示词-'+id+'…'})}).getByRole('button',{name:'载入此版',exact:true}).click()}
async function selectCharacter(page,name){await page.locator('.ri-character').filter({hasText:name}).click();await page.getByRole('heading',{name,exact:true}).waitFor()}

test('global deletion removes the project row and currently loaded job draft while retaining another revision of the same key',{skip:!chromium},async t=>{
 const page=await render(t);
 await button(page,'生成记录').click();
 await projectRow(page,'job-a').getByRole('button',{name:'载入此草稿',exact:true}).click();
 assert.equal(await promptField(page).inputValue(),'提示词-draft-a');
 await deleteGlobal(page,'job-a');
 await page.waitForFunction(()=>document.querySelector('textarea[placeholder^="点击一键"]')?.value==='');
 await openHistory(page);
 assert.equal(await page.locator('.ri-prompt-history p.ri-hint').filter({hasText:/^提示词-draft-a…$/}).count(),0);
 assert.equal(await page.locator('.ri-prompt-history p.ri-hint').filter({hasText:'提示词-draft-a-revision-2…'}).count(),1);
 await button(page,'生成记录').click();assert.equal(await projectRow(page,'job-a').count(),0);
 assert.equal(await projectRow(page,'job-active').count(),1);
});

test('switching targets cannot reload a cached draft after its only task is cleared',{skip:!chromium},async t=>{
 const page=await render(t);
 await loadDraft(page,'draft-a');await selectCharacter(page,'角色乙');
 await deleteGlobal(page,'job-a');await selectCharacter(page,'角色甲');
 assert.equal(await promptField(page).inputValue(),'');
 await openHistory(page);assert.equal(await page.locator('.ri-prompt-history p.ri-hint').filter({hasText:/^提示词-draft-a…$/}).count(),0);
});

test('a newly typed prompt after deletion is independent from the removed history during later events and target switching',{skip:!chromium},async t=>{
 const page=await render(t);await loadDraft(page,'draft-a');await deleteGlobal(page,'job-a');
 assert.equal(await promptField(page).inputValue(),'');
 await promptField(page).fill('新的办公室画面，正常便装与自然光');
 await deleteGlobal(page,'job-b');
 assert.equal(await promptField(page).inputValue(),'新的办公室画面，正常便装与自然光');
 await selectCharacter(page,'角色乙');await selectCharacter(page,'角色甲');
 assert.equal(await promptField(page).inputValue(),'新的办公室画面，正常便装与自然光');
});

test('clearing one unknown task keeps the shared prompt revision used by a running task and updates an already-open history list',{skip:!chromium},async t=>{
 const page=await render(t);await loadDraft(page,'shared');await openHistory(page);
 await deleteGlobal(page,'job-unknown');
 assert.equal(await promptField(page).inputValue(),'提示词-shared');
 assert.equal(await page.locator('.ri-prompt-history p.ri-hint').filter({hasText:'提示词-shared…'}).count(),1);
 await deleteGlobal(page,'job-a');
 assert.equal(await page.locator('.ri-prompt-history p.ri-hint').filter({hasText:/^提示词-draft-a…$/}).count(),0);
 assert.equal(await promptField(page).inputValue(),'提示词-shared');
 await button(page,'生成记录').click();assert.equal(await projectRow(page,'job-unknown').count(),0);assert.equal(await projectRow(page,'job-active').count(),1);
});

test('late prompt-history and workspace snapshots cannot resurrect deleted records or reloadable drafts',{skip:!chromium},async t=>{
 const page=await render(t);
 await page.evaluate(()=>{window.fixture.holdHistory=true;window.fixture.holdNextWorkspace=true});
 await button(page,'刷新资料').click();await button(page,'历史提示词').click();
 await page.waitForFunction(()=>window.fixture.heldHistory.length===1&&window.fixture.heldWorkspace.length===1);
 await deleteGlobal(page,'job-a');
 await page.evaluate(()=>{window.fixture.releaseHistory();window.fixture.releaseWorkspace()});
 await page.locator('.ri-prompt-history').waitFor();
 assert.equal(await page.locator('.ri-prompt-history p.ri-hint').filter({hasText:/^提示词-draft-a…$/}).count(),0);
 await button(page,'生成记录').click();assert.equal(await projectRow(page,'job-a').count(),0);
});

test('abandon removes unknown from both views immediately and preserves the shared draft without resubmission',{skip:!chromium},async t=>{
 const page=await render(t);await button(page,'生成记录').click();
 await projectRow(page,'job-unknown').getByRole('button',{name:'核查后放弃',exact:true}).click();
 const dialog=page.getByRole('dialog',{name:'放弃结果未知任务的追踪'});
 assert.match(await dialog.innerText(),/项目生成记录.*不代表上游停止/);
 await dialog.getByRole('checkbox').check();await button(page,'确认放弃追踪').click();await dialog.waitFor({state:'detached'});
 assert.equal(await projectRow(page,'job-unknown').count(),0);
 await page.locator('.ri-background-trigger').click();assert.equal(await globalRow(page,'job-unknown').count(),0);await button(page,'关闭媒体任务面板').click();
 await button(page,'角色立绘').click();await openHistory(page);assert.equal(await page.locator('.ri-prompt-history p.ri-hint').filter({hasText:'提示词-shared…'}).count(),1);
});

test('a loaded job using a shared prompt survives removal of its job wrapper and remains available after switching targets',{skip:!chromium},async t=>{
 const page=await render(t);await button(page,'生成记录').click();
 await projectRow(page,'job-unknown').getByRole('button',{name:'载入此草稿',exact:true}).click();
 await deleteGlobal(page,'job-unknown');
 assert.equal(await promptField(page).inputValue(),'提示词-shared');
 await selectCharacter(page,'角色乙');await selectCharacter(page,'角色甲');
 assert.equal(await promptField(page).inputValue(),'提示词-shared');
});

test('pending persistent deletion keeps focus in confirmation and ignores repeated submit until acknowledged',{skip:!chromium},async t=>{
 const page=await render(t);await page.evaluate(()=>{window.fixture.holdDelete=true});
 await page.locator('.ri-background-trigger').click();await globalRow(page,'job-a').getByRole('button',{name:'删除通知',exact:true}).click();
 await button(page,'确认清理通知').evaluate(button=>{button.click();button.click()});
 await page.waitForFunction(()=>window.fixture.heldDelete.length===1);
 await page.waitForFunction(()=>document.activeElement?.id==='renovel-media-task-panel');
 await page.keyboard.press('Tab');assert.equal(await page.getByRole('alertdialog').evaluate(el=>el===document.activeElement),true);
 await page.keyboard.press('Escape');assert.equal(await page.getByRole('alertdialog').count(),1);
 assert.equal(await page.evaluate(()=>window.fixture.deletedJobs.has('job-a')),false);
 await page.evaluate(()=>window.fixture.releaseDelete());await page.getByRole('alertdialog').waitFor({state:'detached'});
 assert.equal(await globalRow(page,'job-a').count(),0);
 assert.equal(await page.evaluate(()=>window.fixture.calls.filter(c=>c.path==='/api/illustration-jobs/delete').length),1);
});

test('a server commit failure changes neither project history nor a loaded prompt and a newly active event is skipped by CAS',{skip:!chromium},async t=>{
 const page=await render(t);await loadDraft(page,'draft-a');
 await page.evaluate(()=>{window.fixture.failDelete=true});
 await page.locator('.ri-background-trigger').click();await globalRow(page,'job-a').getByRole('button',{name:'删除通知',exact:true}).click();await button(page,'确认清理通知').click();
 await page.getByRole('alert').filter({hasText:'清理未完成'}).waitFor();await button(page,'取消').click();await button(page,'关闭媒体任务面板').click();
 assert.equal(await promptField(page).inputValue(),'提示词-draft-a');
 await page.evaluate(()=>{window.fixture.failDelete=false});
 await page.locator('.ri-background-trigger').click();await globalRow(page,'job-a').getByRole('button',{name:'删除通知',exact:true}).click();
 await page.evaluate(()=>{const job=window.fixture.jobs.find(j=>j.id==='job-a');job.status='running';job.updatedAt=102});
 await button(page,'确认清理通知').click();await page.getByRole('alertdialog').waitFor({state:'detached'});
 await page.waitForFunction(()=>document.querySelector('.ri-background-list [data-job-id="job-a"] [data-status="running"]'));
 assert.equal(await globalRow(page,'job-a').getByRole('checkbox').isDisabled(),true);
 await button(page,'关闭媒体任务面板').click();assert.equal(await promptField(page).inputValue(),'提示词-draft-a');
});
