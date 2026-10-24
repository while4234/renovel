import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

// Actual React/client rendering with a fake bridge. Backend transactions and installed-app
// acceptance are verified separately; these cases cover user confirmation and UI refresh.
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
import {InsertReader} from './apps/ui/src/illustrations/reader';
const settings=window.fixtureSettings;
const calls=[],events=[];
const asset=(id,purpose,targetId=null)=>({id,projectId:'qa',purpose,targetId,width:1024,height:1536,requestedSize:'1024x1536',originStyleGroup:'japanese_anime'});
const characters=[{id:'actor',name:'办公室职员',aliases:[],description:'成年职员，普通办公室便装',appearanceProbability:1,appearanceChapters:1,summarizedChapters:1,firstChapterOrder:0,revision:1,primaryPortraitAssetId:'portrait'}];
const scene={id:'office',projectId:'qa',chapterOrder:0,evidence:'两位成年职员在办公室核对文件。',reviewRequired:false,candidateCharacterIds:['actor'],participantSelectionRequired:false,source:{chapterId:'chapter',sourceRevisionId:'source',splitRevisionId:'split',chapterHash:'hash',summaryRevisionId:'summary',candidateId:'candidate',startByte:0,endByte:10},draft:{description:'保持普通办公室环境',characterIds:['actor'],charactersConfirmed:true,revision:1}};
const data={projectName:'删除交互验收',characters:{items:characters,page:1,pageSize:5,total:1,totalPages:1,summarizedChapters:1},characterIndex:characters,scenes:[scene],assets:[asset('portrait','character','actor'),asset('portrait-alternate','character','actor'),asset('cover','cover'),asset('scene-image','scene','office')],jobs:[],placements:[{id:'placement-1',assetId:'scene-image',sceneId:'office'}],cover:{assetId:'cover'},models:[{id:'image',name:'测试图像模型',generationModelId:'fake-gen',editModelId:'fake-edit'}]};
const client=new IllustrationClient(async(command,args)=>{
 calls.push({command,...args});
 if(command==='get_global_defaults')return {defaults:{imageModelId:'image'}};
 if(command==='illustration_asset_url')return {url:'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7'};
 if(command==='illustration_release_asset_url')return {};
 if(command!=='illustration_request')throw Error('Unexpected command '+command);
 if(args.method==='DELETE'){
  if(settings.blocked)return {success:false,error:{message:'ILLUSTRATION_ASSET_IN_USE: image is referenced by an active or unknown task'}};
  if(settings.holdDelete)await new Promise(resolve=>{window.fixture.releaseDelete=resolve});
  const id=decodeURIComponent(args.path.split('/').pop());
  if(args.path.includes('/placements/')){data.placements=data.placements.filter(item=>item.id!==id);return {success:true,data:{}};}
  data.assets=data.assets.filter(item=>item.id!==id);
  data.placements=data.placements.filter(item=>item.assetId!==id);
  if(data.cover?.assetId===id)data.cover=null;
  for(const item of characters)if(item.primaryPortraitAssetId===id)item.primaryPortraitAssetId=null;
  return {success:true,data:{}};
 }
 if(args.method==='POST'&&args.path.endsWith('/placements')){await new Promise(resolve=>{window.fixture.releaseInsert=resolve});return {};}
 if(args.method!=='GET')throw Error('Unexpected mutation '+args.method);
 if(args.path.startsWith('/api/illustration-capabilities'))return {sizes:[{size:'1024x1536',ratio:'2:3'}],modes:['text_to_image','image_to_image'],maxReferences:8};
 if(args.path.endsWith('/chapters/chapter/reader'))return {outputHash:'output',unresolvedPlacementIds:[],blocks:[{type:'text',text:'两位成年职员在办公室核对文件。'},...data.placements.map(item=>({type:'image',asset:data.assets.find(asset=>asset.id===item.assetId),caption:'办公室',placementId:item.id}))]};
 if(args.path.startsWith('/api/projects/qa/illustrations?'))return structuredClone(data);
 throw Error('Unexpected read '+args.path);
},null);
window.addEventListener('renovel:illustrations:changed',event=>events.push(event.detail));
window.fixture={calls,events,data,settings};
createRoot(document.getElementById('app')).render(<div className='renovel-illustrations' style={{inset:0}}><div className='ri-overlay-content'>{settings.reader?<InsertReader projectId='qa' scene={scene} asset={data.assets.find(item=>item.id==='scene-image')} client={client} onClose={()=>calls.push({callback:'close'})} onInserted={async()=>{calls.push({callback:'inserted'})}} onRemoved={async()=>{calls.push({callback:'removed'})}}/>:<IllustrationWorkspace projectId='qa' coverOnly={settings.purpose==='cover'} client={client} initialTarget={settings.purpose==='scene'?{purpose:'scene',targetId:'office'}:undefined}/>}</div></div>);
`;
const bundle = await build({ absWorkingDir: root, stdin: { contents: fixture, loader: 'tsx', resolveDir: root }, bundle: true, platform: 'browser', format: 'iife', write: false, define: { 'process.env.NODE_ENV': '"production"' } });

async function render(t, settings = {}) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 320, height: 740 } });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, [], 'no React/browser errors'));
  await page.route('http://127.0.0.1:32124/**', route => route.fulfill({ contentType: 'text/html', body: '<!doctype html><html><body style="margin:0"><div id="app"></div></body></html>' }));
  await page.goto('http://127.0.0.1:32124/');
  await page.evaluate(value => { window.fixtureSettings = value; }, settings);
  await page.addStyleTag({ content: await readFile(new URL('../src/illustrations/styles.css', import.meta.url), 'utf8') });
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  await page.locator(settings.reader ? '.ri-reader-body figure' : '.ri-library .ri-asset').first().waitFor();
  return page;
}
const deletes = page => page.evaluate(() => window.fixture.calls.filter(call => call.method === 'DELETE'));

for (const purpose of ['cover', 'character', 'scene']) {
  test(`confirmed ${purpose} deletion reloads bindings and notifies cover/body views; retaining sends no request`, { skip: !chromium }, async t => {
    const page = await render(t, { purpose });
    const target = page.locator('.ri-library .ri-asset').first();
    await target.getByRole('button', { name: '删除', exact: true }).click();
    const confirmation = page.locator('.ri-delete-confirm');
    assert.match(await confirmation.innerText(), /正文中引用它的插图会同步移除，封面和主立绘绑定也会一并解除/);
    assert.equal((await deletes(page)).length, 0);
    await confirmation.getByRole('button', { name: '保留', exact: true }).click();
    assert.equal(await confirmation.count(), 0);
    assert.equal((await deletes(page)).length, 0);
    await target.getByRole('button', { name: '删除', exact: true }).click();
    assert.equal(await confirmation.evaluate(element => element.scrollWidth <= element.clientWidth + 1), true, 'confirmation wraps at 320 CSS pixels');
    await confirmation.getByRole('button', { name: '确认删除', exact: true }).click();
    await page.getByText('图片已删除，正文中的相关插图及封面、主立绘绑定已同步解除。', { exact: true }).waitFor();
    assert.equal((await deletes(page)).length, 1);
    assert.deepEqual(await page.evaluate(() => window.fixture.events), [{ projectId: 'qa', kind: 'placement' }, { projectId: 'qa', kind: 'cover' }]);
    assert.equal(await page.evaluate(() => {
      const calls = window.fixture.calls;
      const index = calls.findIndex(call => call.method === 'DELETE');
      return calls.slice(index + 1).some(call => call.method === 'GET' && call.path.startsWith('/api/projects/qa/illustrations?'));
    }), true, 'refreshes workspace from returned service state after deletion');
    if (purpose === 'cover') {
      assert.equal(await page.locator('.ri-sidebar').getByText('RENovel', { exact: true }).count(), 1);
      assert.equal(await page.getByAltText('当前完整项目封面').count(), 0);
    } else if (purpose === 'character') {
      assert.equal(await page.locator('.ri-primary-portrait-badge').count(), 0);
      assert.equal(await page.locator('.ri-library .ri-asset').count(), 1, 'alternate portrait is retained without being promoted');
      await page.getByText('尚未设置主立绘，可在下方资产库指定。', { exact: true }).waitFor();
    } else {
      assert.equal(await page.locator('.ri-library .ri-asset').count(), 0);
      assert.deepEqual(await page.evaluate(() => window.fixture.data.placements), []);
    }
  });
}

test('active or unknown task rejection remains beside confirmation, preserves the asset and only retries on user confirmation', { skip: !chromium }, async t => {
  const page = await render(t, { purpose: 'scene', blocked: true });
  await page.locator('.ri-library').getByRole('button', { name: '删除', exact: true }).click();
  const confirmation = page.locator('.ri-delete-confirm');
  await confirmation.getByRole('button', { name: '确认删除', exact: true }).click();
  const error = confirmation.locator('.ri-notice-error');
  await error.waitFor();
  assert.match(await error.innerText(), /进行中或结果未确认/);
  assert.match(await error.innerText(), /核查并明确放弃追踪/);
  assert.doesNotMatch(await error.innerText(), /ILLUSTRATION_ASSET_IN_USE/);
  assert.equal(await page.locator('.ri-library .ri-asset').count(), 1);
  assert.equal((await deletes(page)).length, 1);
  assert.deepEqual(await page.evaluate(() => window.fixture.events), []);
  assert.equal(await page.evaluate(() => window.fixture.data.placements.length), 1);
  await page.evaluate(() => { window.fixture.settings.blocked = false; });
  await confirmation.getByRole('button', { name: '确认删除', exact: true }).click();
  await page.getByText('图片已删除，正文中的相关插图及封面、主立绘绑定已同步解除。', { exact: true }).waitFor();
  assert.equal((await deletes(page)).length, 2);
});

test('rapid confirmation sends one DELETE while the response is pending', { skip: !chromium }, async t => {
  const page = await render(t, { purpose: 'character', holdDelete: true });
  await page.locator('.ri-library .ri-asset').first().getByRole('button', { name: '删除', exact: true }).click();
  await page.locator('.ri-delete-confirm .ri-danger').evaluate(button => { button.click(); button.click(); });
  await page.waitForFunction(() => typeof window.fixture.releaseDelete === 'function');
  assert.equal((await deletes(page)).length, 1);
  assert.equal(await page.locator('.ri-delete-confirm .ri-danger').isDisabled(), true);
  assert.equal(await page.locator('.ri-delete-confirm').getByRole('button', { name: '保留', exact: true }).isDisabled(), true);
  await page.evaluate(() => window.fixture.releaseDelete());
  await page.getByText('图片已删除，正文中的相关插图及封面、主立绘绑定已同步解除。', { exact: true }).waitFor();
  assert.equal((await deletes(page)).length, 1);
  assert.equal(await page.locator('.ri-library .ri-asset').count(), 1);
});

test('reader removal uses its own pending label, keeps the asset, and insertion retains its distinct pending label', { skip: !chromium }, async t => {
  const page = await render(t, { reader: true, holdDelete: true });
  await page.getByRole('button', { name: '从正文移除插图', exact: true }).click();
  const footerButton = page.locator('.ri-reader-modal footer .ri-primary');
  assert.equal(await footerButton.textContent(), '正在移除…');
  assert.equal(await footerButton.isDisabled(), true);
  assert.equal(await page.getByRole('button', { name: '正在插入…', exact: true }).count(), 0);
  await page.evaluate(() => window.fixture.releaseDelete());
  await page.locator('.ri-reader-body figure').waitFor({ state: 'detached' });
  assert.equal(await page.evaluate(() => window.fixture.data.assets.some(asset => asset.id === 'scene-image')), true);
  assert.deepEqual(await page.evaluate(() => window.fixture.calls.filter(call => call.callback)), [{ callback: 'removed' }]);
  await footerButton.click();
  assert.equal(await footerButton.textContent(), '正在插入…');
  assert.equal(await footerButton.isDisabled(), true);
  await page.evaluate(() => window.fixture.releaseInsert());
  await page.waitForFunction(() => window.fixture.calls.some(call => call.callback === 'close'));
  assert.equal(await footerButton.textContent(), '确认插入正文');
  assert.deepEqual(await page.evaluate(() => window.fixture.calls.filter(call => call.callback)), [{ callback: 'removed' }, { callback: 'inserted' }, { callback: 'close' }]);
});
