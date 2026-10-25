import assert from 'node:assert/strict';
import { build } from 'esbuild';
import { mkdir, readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';

// Actual React/focus/layout against a deterministic local service fixture, not native acceptance.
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
import {applySelection} from './packages/skin/src/apply';
import {NIGHT_TOKENS} from './packages/skin/src/model';
const actor=(id,name,count,extra={})=>({id,name,aliases:[],description:'首次出现：办公室内正常着装的成年职员。',appearanceChapters:count,summarizedChapters:1000,appearanceProbability:count/1000,firstChapterOrder:0,revision:1,primaryPortraitAssetId:null,...extra});
const state={calls:[],characters:[actor('target','于大章',9,{aliases:['大章'],primaryPortraitAssetId:'portrait-primary'}),...Array.from({length:7},(_,i)=>actor('high-'+i,'高频角色'+i,8-i)),actor('source','于警官',1,{aliases:['于队']}),actor('equal','同频角色',1),actor('lower','低频角色',0),actor('incomplete','缺版本资料',20,{revision:undefined})],redirects:{},failure:false,hold:false};
const asset=(id)=>({id,targetId:'target',projectId:'qa',purpose:'character',width:1024,height:1536,mimeType:'image/png',byteLen:20,blobHash:id,originStyleGroup:'japanese_anime',createdAt:1});
state.assets=[asset('portrait-primary'),asset('portrait-alternate')];
state.scene={id:'office',projectId:'qa',chapterOrder:0,source:{chapterId:'chapter',chapterHash:'h',summaryRevisionId:'s1',candidateId:'candidate',sourceId:'s',sourceRevision:1,splitRevision:1},evidence:'于警官在办公室整理案卷。',reviewRequired:false,rewriteDecision:'none',candidateCharacterIds:['source'],participantSelectionRequired:false,draft:{description:'保持普通办公室光线。',characterIds:['source'],charactersConfirmed:true,revision:1}};
state.history=[{id:'old-job',status:'succeeded',createdAt:1,request:{projectId:'qa',purpose:'character',targetId:'source',mode:'text_to_image',styleId:'japanese_anime',requestedSize:'1024x1536',userInstructions:'普通便衣站姿',effectivePrompt:'历史资料保留',referenceAssetIds:[],participantCharacterIds:[],unknownStyleConfirmed:false,contextRevision:'old',modelId:'image'}}];
state.originalHistory=JSON.stringify(state.history);
state.merge=()=>{const source=state.characters.find(c=>c.id==='source'),target=state.characters.find(c=>c.id==='target');target.aliases=[...target.aliases,source.name,...source.aliases];target.revision++;target.appearanceChapters++;target.appearanceProbability=target.appearanceChapters/1000;state.redirects.source='target';state.characters=state.characters.filter(c=>c.id!=='source');state.scene={...state.scene,candidateCharacterIds:['target'],participantSelectionRequired:true,draft:{...state.scene.draft,characterIds:['target'],charactersConfirmed:false,revision:state.scene.draft.revision+1}};return structuredClone(target);};
const client=new IllustrationClient(async(command,args)=>{
 if(command==='illustration_asset_url')return {url:'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7'};
 if(command==='illustration_release_asset_url')return {};
 if(command==='get_global_defaults')return {defaults:{imageModelId:'image'}};
 if(command!=='illustration_request')throw Error('Unexpected command');
 state.calls.push(structuredClone(args));
 if(args.path.startsWith('/api/illustration-capabilities'))return {sizes:[{size:'1024x1536',ratio:'2:3'}],modes:['text_to_image','image_to_image'],maxReferences:16};
 if(args.path.endsWith('/characters/source/merge')&&args.method==='POST'){
  if(state.failure)throw Error('角色资料已更新，请刷新后重试。');
  if(state.hold)await new Promise(resolve=>state.release=resolve);
  return {character:state.merge()};
 }
 if(args.path.endsWith('/scenes/office/draft')&&args.method==='PUT'){
  assertFixture(args.body.expectedRevision===state.scene.draft.revision,'Expected current scene revision');
  state.scene={...state.scene,participantSelectionRequired:false,draft:{description:args.body.description,characterIds:args.body.characterIds,charactersConfirmed:true,revision:state.scene.draft.revision+1}};
  return {draft:state.scene.draft};
 }
 if(args.method!=='GET')throw Error('Unexpected model/project mutation');
 if(args.path.endsWith('/illustration-prompt-drafts'))return {drafts:[]};
 const url=new URL('http://fixture'+args.path),page=Number(url.searchParams.get('characterPage')||1),query=(url.searchParams.get('characterSearch')||'').toLowerCase();
 const rows=state.characters.filter(c=>(c.name+' '+c.aliases.join(' ')).toLowerCase().includes(query));
 return structuredClone({projectName:'普通办公室合并验收',characters:{items:rows.slice((page-1)*5,page*5),page,pageSize:5,total:rows.length,totalPages:Math.ceil(rows.length/5),summarizedChapters:1000},characterIndex:state.characters,characterRedirects:state.redirects,identityRecovery:state.identityRecovery??null,scenes:[state.scene],assets:state.assets,jobs:state.history,placements:[],cover:null,models:[{id:'image',name:'本地测试图像配置',generationModelId:'fixture-gen',editModelId:'fixture-edit'}]});
},null);
function assertFixture(value,message){if(!value)throw Error(message)}
state.setTheme=mode=>applySelection(document,{schemaVersion:1,mode,customSkinId:mode==='custom'?'glass':null,updatedAt:1},mode==='custom'?{id:'glass',tone:'dark',tokens:NIGHT_TOKENS}:null);
state.updateTarget=()=>{const target=state.characters.find(c=>c.id==='target');target.description='更新后的首次角色描述';target.primaryPortraitAssetId='portrait-alternate';target.revision++;};
state.setTheme('light');window.fixture=state;
createRoot(document.getElementById('app')).render(<div className='renovel-illustrations' style={{inset:0}}><div className='ri-overlay-content'><IllustrationWorkspace projectId='qa' coverOnly={false} client={client} initialTarget={{purpose:'character',targetId:'source'}}/></div></div>);
`;
const bundle = await build({absWorkingDir:root,stdin:{contents:fixture,loader:'tsx',resolveDir:root},bundle:true,platform:'browser',format:'iife',write:false,define:{'process.env.NODE_ENV':'"production"'}});
const css = (await readFile(new URL('../src/illustrations/styles.css',import.meta.url),'utf8')).replace('@import "./character-merge.css";','') + '\n' + await readFile(new URL('../src/illustrations/character-merge.css',import.meta.url),'utf8');
const button=(page,name)=>page.getByRole('button',{name,exact:true});
const mergeRequests=page=>page.evaluate(()=>window.fixture.calls.filter(call=>call.path.endsWith('/merge')));
const openSource=page=>button(page,'合并角色：于警官').click();
const chooseTarget=async page=>{await page.getByRole('radio',{name:/^于大章/}).check();await button(page,'继续').click();};
const openScene=async page=>{await button(page,'场景插图').click();await page.locator('.ri-scene').click();await page.getByRole('heading',{name:'第 1 章场景',exact:true}).waitFor();};

async function render(t,viewport={width:960,height:640}){
 const browser=await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
 const page=await browser.newPage({viewport});page.setDefaultTimeout(6000);
 const errors=[];page.on('pageerror',error=>errors.push(error.message));
 t.after(async()=>{try{assert.deepEqual(errors,[]);}finally{await browser.close();}});
 await page.route('http://127.0.0.1:32129/**',route=>route.fulfill({contentType:'text/html',body:'<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"></head><body style="margin:0;font-family:Arial,sans-serif"><div id="app"></div></body></html>'}));
 await page.goto('http://127.0.0.1:32129/');await page.addStyleTag({content:css});await page.addScriptTag({content:bundle.outputFiles[0].text});
 await page.getByRole('heading',{name:'于警官',exact:true}).waitFor();return page;
}

test('every role has merge; equal or higher chapter counts qualify, including rounded equal percentages',{skip:!chromium},async t=>{
 const page=await render(t);assert.equal(await page.locator('.ri-character-row').count(),5);assert.equal(await page.locator('.ri-character-row-actions button').count(),5);
 await openSource(page);assert.equal(await page.getByRole('radio').count(),9);
 for(const excluded of ['低频角色','于警官','缺版本资料'])assert.equal(await page.getByRole('radio',{name:new RegExp(excluded)}).count(),0);
 assert.equal(await page.getByRole('radio',{name:/同频角色/}).count(),1,'equal chapter counts are valid merge targets');
 assert.equal(await page.getByRole('radio',{name:/高频角色6/}).count(),1,'2/1000 exceeds 1/1000 even though both display 0%');
 assert.equal(await button(page,'继续').isDisabled(),true);
 await page.getByLabel('搜索合并目标').fill('大章');assert.equal(await page.getByRole('radio').count(),1);
 await chooseTarget(page);await page.getByRole('heading',{name:'将「于警官」合并到「于大章」？',exact:true}).waitFor();
 await button(page,'返回选择').click();await button(page,'取消').click();assert.deepEqual(await mergeRequests(page),[]);
 assert.equal(await button(page,'合并角色：于警官').evaluate(el=>el===document.activeElement),true);
});

test('confirmed merge sends frozen revisions once and opens canonical role asset library across pages',{skip:!chromium},async t=>{
 const page=await render(t);await openSource(page);await chooseTarget(page);await button(page,'确认合并').click();
 await page.getByRole('heading',{name:'于大章',exact:true}).waitFor();await page.getByText('已合并到「于大章」',{exact:false}).waitFor();
 assert.equal(await page.locator('.ri-character.ri-selected strong').textContent(),'于大章');assert.equal(await page.locator('.ri-asset').count(),2);
 assert.deepEqual((await mergeRequests(page)).map(call=>call.body),[{targetCharacterId:'target',expectedSourceRevision:1,expectedTargetRevision:1}]);
 assert.equal(await page.evaluate(()=>JSON.stringify(window.fixture.history)===window.fixture.originalHistory),true);
 assert.equal(await page.getByRole('dialog').count(),0);
});

test('revision conflicts remain visible and merging state prevents duplicate submits and premature close',{skip:!chromium},async t=>{
 const page=await render(t);await page.evaluate(()=>window.fixture.failure=true);await openSource(page);await chooseTarget(page);await button(page,'确认合并').click();
 await page.getByText('角色资料已更新，请刷新后重试。',{exact:true}).waitFor();assert.equal(await page.getByRole('heading',{name:'于警官',exact:true}).count(),1);
 await page.evaluate(()=>{window.fixture.failure=false;window.fixture.hold=true});await chooseTarget(page);await button(page,'确认合并').click();
 assert.equal(await button(page,'正在合并…').isDisabled(),true);assert.equal(await page.getByRole('dialog').getByRole('button',{name:'关闭',exact:true}).isDisabled(),true);
 await page.keyboard.press('Escape');assert.equal(await page.getByRole('dialog').count(),1);assert.equal((await mergeRequests(page)).length,2);
 await page.evaluate(()=>window.fixture.release());await page.getByRole('heading',{name:'于大章',exact:true}).waitFor();
});

test('cached source-only scene follows the canonical alias and defaults to target primary after merge',{skip:!chromium},async t=>{
 const page=await render(t);await openScene(page);await button(page,'图生图').click();
 await page.getByPlaceholder('补充构图、服饰、动作或希望修改的内容').fill('保留办公室案卷和正常服饰。');
 await page.getByLabel('可编辑的生成提示词').fill('合并前的旧角色提示词');
 assert.equal(await button(page,'生成对应角色立绘').count(),1);
 await button(page,'角色立绘').click();await openSource(page);await chooseTarget(page);await button(page,'确认合并').click();await page.getByRole('heading',{name:'于大章',exact:true}).waitFor();
 await openScene(page);assert.equal(await page.getByLabel('于大章的参考立绘').inputValue(),'portrait-primary');
 assert.equal(await page.getByLabel('可编辑的生成提示词').inputValue(),'');assert.equal(await page.getByPlaceholder('补充构图、服饰、动作或希望修改的内容').inputValue(),'保留办公室案卷和正常服饰。');
 await page.getByLabel('搜索场景参与角色').fill('于警官');assert.equal(await page.locator('.ri-actor-options label').count(),1);assert.match(await page.locator('.ri-actor-options label').innerText(),/于大章/);
 assert.equal(await button(page,'生成对应角色立绘').count(),0);assert.equal(await button(page,'一键生成提示词').isDisabled(),true);
 assert.equal(await page.evaluate(()=>window.fixture.calls.filter(call=>call.path.endsWith('/draft')&&call.method==='PUT').length),0,'merge must not silently reconfirm scene participants');
 await button(page,'确认使用当前场景角色').click();await page.waitForFunction(()=>!document.querySelector('.ri-prompt-heading button').disabled);
 const saved=await page.evaluate(()=>window.fixture.calls.find(call=>call.path.endsWith('/draft')&&call.method==='PUT'));
 assert.deepEqual(saved.body.characterIds,['target']);assert.equal(saved.body.expectedRevision,2);
 await page.getByLabel('于大章的参考立绘').selectOption('portrait-alternate');assert.equal(await page.getByLabel('于大章的参考立绘').inputValue(),'portrait-alternate');
 assert.equal(await page.evaluate(()=>window.fixture.calls.some(call=>call.path.includes('/prompt')&&call.method!=='GET'||call.path.endsWith('/jobs')&&call.method==='POST')),false);
});

test('refresh updates selected role metadata from the full index when another page is visible',{skip:!chromium},async t=>{
 const page=await render(t);await openSource(page);await chooseTarget(page);await button(page,'确认合并').click();await page.getByRole('heading',{name:'于大章',exact:true}).waitFor();
 await page.locator('.ri-sidebar').getByRole('button',{name:'下一页',exact:true}).click();await page.waitForFunction(()=>!document.querySelector('.ri-character-list')?.textContent.includes('于大章'));
 await page.evaluate(()=>window.fixture.updateTarget());await button(page,'刷新资料').click();
 await page.locator('.ri-target-summary').getByText('更新后的首次角色描述',{exact:true}).waitFor();
 assert.equal(await page.locator('.ri-asset').nth(0).locator('.ri-primary-portrait-badge').count(),0);assert.equal(await page.locator('.ri-asset').nth(1).locator('.ri-primary-portrait-badge').count(),1);
 assert.equal(await page.getByRole('heading',{name:'于大章',exact:true}).count(),1);
});

test('highest-frequency role opens an explicit empty state without guessing incomplete candidate metadata',{skip:!chromium},async t=>{
 const page=await render(t);await page.locator('.ri-sidebar').getByRole('button',{name:'上一页',exact:true}).click();await button(page,'合并角色：于大章').click();
 await page.getByText('没有可合并的角色',{exact:true}).waitFor();assert.equal(await page.getByRole('radio').count(),0);assert.equal(await button(page,'继续').isDisabled(),true);assert.deepEqual(await mergeRequests(page),[]);
});

test('identity recovery only describes uncertain images still present, never a permanent historical scene warning',{skip:!chromium},async t=>{
 const page=await render(t);
 await page.evaluate(()=>window.fixture.identityRecovery={version:1,uncertainAssetIds:['portrait-primary','already-deleted',null],restoredCharacterIds:['target'],requiresSceneConfirmation:true});
 await button(page,'刷新资料').click();await page.getByText('历史图片归属无法确认，已保留当前资产库。',{exact:true}).waitFor();
 await page.getByText('查看相关角色或图片（1 张）',{exact:true}).click();assert.match(await page.locator('.ri-recovery-notice').innerText(),/于大章/);
 await page.evaluate(()=>window.fixture.identityRecovery.uncertainAssetIds=['already-deleted']);await button(page,'刷新资料').click();
 await page.getByText('历史图片归属无法确认，已保留当前资产库。',{exact:true}).waitFor({state:'detached'});
 assert.equal(await page.getByText('请确认本场景中需要入画的角色',{exact:false}).count(),0);
 assert.equal(await page.evaluate(()=>window.fixture.calls.filter(call=>call.method!=='GET').length),0);
});

test('a live scene refresh resolves a merged identity before filtering candidates and keeps explicit portrait versions',{skip:!chromium},async t=>{
 const page=await render(t);await openScene(page);await button(page,'图生图').click();await page.getByLabel('可编辑的生成提示词').fill('旧角色的提示词');
 await page.evaluate(()=>window.fixture.merge());await button(page,'刷新资料').click();
 await page.getByLabel('于大章的参考立绘').waitFor();assert.equal(await page.getByLabel('于大章的参考立绘').inputValue(),'portrait-primary');
 assert.equal(await page.getByLabel('可编辑的生成提示词').inputValue(),'');assert.equal(await button(page,'确认使用当前场景角色').count(),1);
 await page.getByLabel('于大章的参考立绘').selectOption('portrait-alternate');await button(page,'刷新资料').click();assert.equal(await page.getByLabel('于大章的参考立绘').inputValue(),'portrait-alternate');
 assert.equal(await page.evaluate(()=>window.fixture.calls.filter(call=>call.method!=='GET').length),0,'refresh alone does not persist participant confirmation');
});

test('merge candidate and confirmation dialogs fit small portrait, landscape, keyboard-height layouts in three themes',{skip:!chromium},async t=>{
 const page=await render(t,{width:320,height:740});await openSource(page);
 const evidence=process.env.RENOVEL_CHARACTER_MERGE_EVIDENCE;if(evidence)await mkdir(evidence,{recursive:true});
 for(const [width,height] of [[320,740],[844,390],[320,280]])for(const theme of ['light','dark','custom']){
  await page.setViewportSize({width,height});await page.evaluate(mode=>window.fixture.setTheme(mode),theme);
  const bounds=await page.getByRole('dialog').evaluate(el=>({rect:el.getBoundingClientRect().toJSON(),overflow:el.scrollWidth>el.clientWidth,body:document.documentElement.scrollWidth>innerWidth,radio:getComputedStyle(el.querySelector('input[type=radio]')).width,list:el.querySelector('.ri-merge-candidates').getBoundingClientRect().toJSON(),footer:el.querySelector('footer').getBoundingClientRect().toJSON(),cardTextFits:[...el.querySelectorAll('.ri-merge-candidate')].every(row=>row.querySelector(':scope > span').getBoundingClientRect().bottom<=row.getBoundingClientRect().bottom+1)}));
  assert.ok(bounds.rect.left>=0&&bounds.rect.right<=width+1&&bounds.rect.top>=0&&bounds.rect.bottom<=height+1,JSON.stringify({width,height,theme,bounds}));assert.equal(bounds.overflow,false);assert.equal(bounds.body,false);assert.equal(bounds.radio,'20px');assert.ok(bounds.footer.bottom<=height+1);assert.equal(bounds.cardTextFits,true,'candidate descriptions remain inside their own card');
  await page.getByRole('radio',{name:/高频角色6/}).check();assert.equal(await page.getByRole('radio',{name:/高频角色6/}).isChecked(),true);
  if(evidence&&width===320&&height===740)await page.screenshot({path:evidence+'/merge-list-'+theme+'.png'});
  await button(page,'继续').click();assert.equal(await button(page,'返回选择').evaluate(el=>el===document.activeElement),true);
  await button(page,'确认合并').focus();await page.keyboard.press('Tab');assert.equal(await page.getByRole('dialog').getByRole('button',{name:'关闭',exact:true}).evaluate(el=>el===document.activeElement),true);
  if(evidence&&width===320&&height===740)await page.screenshot({path:evidence+'/merge-confirm-'+theme+'.png'});
  await page.keyboard.press('Escape');assert.equal(await page.getByLabel('搜索合并目标').evaluate(el=>el===document.activeElement),true);
 }
 assert.deepEqual(await mergeRequests(page),[]);
});
