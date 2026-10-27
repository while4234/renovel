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
import {IllustrationClient} from './apps/ui/src/illustrations/client';
import {IllustrationWorkspace} from './apps/ui/src/illustrations/workspace';
const styles=['photorealistic','japanese_game_cg','japanese_anime','korean_manhwa'];
const characters=['旅行者','向导'].map((name,i)=>({id:'actor-'+i,name,aliases:[],description:'成年旅行者',appearanceProbability:1-i/2,firstChapterOrder:i,revision:1}));
const asset=(id,purpose,targetId,style)=>({id,projectId:'qa',purpose,targetId,width:64,height:96,originStyleGroup:style,createdAt:1});
const assets=styles.flatMap(style=>Array.from({length:8},(_,i)=>asset(style+i,'character',i===0?'old-actor':'actor-0',style)));
assets.push(asset('guide','character','actor-1','photorealistic'),asset('unknown','character','actor-0',null));
assets.push(...Array.from({length:13},(_,i)=>asset('scene-'+i,'scene','scene-'+i,styles[i%4])));
assets.push(...Array.from({length:13},(_,i)=>asset('cover-'+i,'cover',null,styles[i%4])));
assets.reverse();
const scenes=Array.from({length:13},(_,i)=>({id:'scene-'+i,chapterOrder:Math.floor(i/8),source:{chapterId:'chapter-'+Math.floor(i/8)},evidence:'讨论地图',reviewRequired:false}));
const data={projectName:'资产库验收',characters:{items:characters,page:1,pageSize:5,total:2,totalPages:1},characterIndex:characters,characterRedirects:{'old-actor':'actor-0'},scenes,assets,jobs:[],placements:[],cover:null,models:[]};
for(const character of characters)character.primaryPortraitAssetId=window.fixtureSettings.primaryPortraits?.[character.id]??null;
data.placements=(window.fixtureSettings.insertedAssets??[]).map(assetId=>({id:'placed-'+assetId,sceneId:assetId,assetId}));
const client=new IllustrationClient(async(command,args)=>{
 if(command==='get_global_defaults')return {defaults:{}};
 if(command==='illustration_asset_url')return {url:'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7'};
 if(command==='illustration_release_asset_url')return {};
 if(command==='illustration_request'&&args.method==='PUT'&&args.path.endsWith('/primary-portrait')) {
   const character=characters.find(character=>args.path.includes('/characters/'+character.id+'/'));
   character.primaryPortraitAssetId=args.body.assetId;return {character};
 }
 if(command==='illustration_request'&&args.method==='POST'&&args.path.endsWith('/placements')) {
   if(window.fixtureSettings.failInsert)throw Error('测试插入失败');
   data.placements.push({id:'placement',sceneId:args.body.sceneId,assetId:args.body.assetId});return {};
 }
 if(command!=='illustration_request'||args.method!=='GET')throw Error('Unexpected mutation');
 if(args.path.endsWith('/reader'))return {outputHash:'fixture-hash',blocks:[{type:'text',text:'旅行者在庭院讨论地图。'}],unresolvedPlacementIds:[]};
 if(args.path.startsWith('/api/illustration-capabilities'))return {sizes:[],modes:[]};
 if(args.path.startsWith('/api/projects/qa/illustrations?'))return structuredClone(data);
 throw Error('Unexpected read '+args.path);
},null);
createRoot(document.getElementById('app')).render(<div className='renovel-illustrations' style={{inset:0}}><div className='ri-overlay-content'><IllustrationWorkspace projectId='qa' coverOnly={false} client={client}/></div></div>);
`;
const bundle = await build({ absWorkingDir: root, stdin: { contents: fixture, loader: 'tsx', resolveDir: root }, bundle: true, platform: 'browser', format: 'iife', write: false, define: { 'process.env.NODE_ENV': '"production"' } });

async function render(t, settings = {}) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(5000);
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, []));
  await page.setContent('<!doctype html><html><body style="margin:0"><div id="app"></div></body></html>');
  await page.addStyleTag({ content: await readFile(new URL('../src/illustrations/styles.css', import.meta.url), 'utf8') });
  await page.evaluate(value => { window.fixtureSettings = value; }, settings);
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  await page.getByRole('button', { name: '项目资产库', exact: true }).click();
  const modal = page.getByRole('dialog', { name: '项目资产库', exact: true });
  await modal.waitFor();
  await modal.getByRole('tab', { name: /角色立绘/ }).click();
  await modal.getByLabel('立绘风格', { exact: true }).waitFor();
  return { page, modal };
}

test('asset pagination returns only the modal scrollport to the top for portraits, scenes and covers', { skip: !chromium }, async t => {
  const { page, modal } = await render(t);
  for (const name of ['角色立绘', '场景插画', '封面']) {
    await modal.getByRole('tab', { name: new RegExp(name) }).click();
    const content = modal.locator(':scope > .ri-modal-content');
    const pager = modal.getByRole('navigation', { name: '分页' });
    for (const [button, expectedPage] of [['下一页', '2 /'], ['上一页', '1 /']]) {
      await pager.scrollIntoViewIfNeeded();
      assert.ok(await content.evaluate(element => element.scrollTop) > 100, 'starts near the bottom');
      const outerScroll = await page.locator('.ri-overlay-content').evaluate(element => element.scrollTop);
      await pager.getByRole('button', { name: button }).click();
      await page.waitForFunction(() => document.querySelector('.ri-project-library-modal > .ri-modal-content').scrollTop === 0);
      assert.ok((await pager.innerText()).includes(expectedPage));
      assert.equal(await page.locator('.ri-overlay-content').evaluate(element => element.scrollTop), outerScroll, 'underlying workspace stays in place');
    }
  }
});

test('style filtering composes with canonical character and name, resets pages and preserves unknown styles in All', { skip: !chromium }, async t => {
  const { page, modal } = await render(t);
  const style = modal.getByLabel('立绘风格', { exact: true });
  const role = modal.getByRole('combobox', { name: /^角色（仅显示已有立绘，按出现概率排序）/ });
  const search = modal.getByLabel('搜索角色名', { exact: true });
  assert.deepEqual(await style.locator('option').allTextContents(), ['全部风格', '真人', '3D', '日漫', '韩漫']);
  for (const [id, label, total] of [['photorealistic', '真人', 9], ['japanese_game_cg', '3D', 8], ['japanese_anime', '日漫', 8], ['korean_manhwa', '韩漫', 8]]) {
    await style.selectOption(id);
    assert.equal(await modal.locator('.ri-section-heading h3 span').innerText(), String(total));
    assert.deepEqual(await modal.locator('.ri-asset-meta > strong').allTextContents(), Array(6).fill(label));
    assert.match(await modal.locator('.ri-pager').innerText(), /1 \/ 2/);
    await modal.getByRole('button', { name: '下一页', exact: true }).click();
    assert.match(await modal.locator('.ri-pager').innerText(), /2 \/ 2/);
  }
  await role.selectOption('actor-0');
  assert.match(await modal.locator('.ri-pager').innerText(), /1 \/ 2/);
  assert.equal(await modal.locator('.ri-section-heading h3 span').innerText(), '8', 'merged identity is included');
  await search.fill('向导');
  await modal.getByText('没有匹配的立绘', { exact: true }).waitFor();
  assert.equal(await modal.locator('.ri-pager').count(), 0);
  await role.selectOption('');
  await style.selectOption('photorealistic');
  assert.equal(await modal.locator('.ri-asset').count(), 1);
  assert.equal(await modal.locator('.ri-asset-context').innerText(), '角色立绘 · 向导');
  await search.fill('');
  await style.selectOption('');
  assert.equal(await modal.locator('.ri-section-heading h3 span').innerText(), '34', 'All includes assets with unknown style');
  await modal.getByRole('button', { name: '关闭', exact: true }).click();
  await page.getByRole('button', { name: '项目资产库', exact: true }).click();
  assert.equal(await style.inputValue(), '');
  assert.match(await modal.locator('.ri-pager').innerText(), /1 \/ 6/);
});

test('portrait filters fit desktop, Android and reduced keyboard-height viewports', { skip: !chromium }, async t => {
  const { page, modal } = await render(t);
  for (const [width, height] of [[768,1024],[960,640],[1024,768],[1280,800],[1440,900],[320,740],[390,844],[402,874],[440,956],[844,390],[320,280],[320,232]]) {
    await page.setViewportSize({ width, height });
    await page.locator('.renovel-illustrations').evaluate((element, width) => {
      // The installed mobile shell reserves space for navigation above the overlay.
      element.style.top = width <= 900 ? '106px' : '0';
      element.style.height = width <= 900 ? 'calc(100dvh - 106px)' : '100dvh';
    }, width);
    const metrics = await modal.evaluate(element => {
      const content = element.querySelector(':scope > .ri-modal-content');
      return { overflow: element.scrollWidth > element.clientWidth || content.scrollWidth > content.clientWidth, contentHeight: content.clientHeight };
    });
    assert.equal(metrics.overflow, false, `${width}x${height}: no horizontal overflow`);
    assert.ok(metrics.contentHeight >= 44, `${width}x${height}: scrollable filters remain usable`);
    for (const field of ['立绘风格', '搜索角色名', '未设置主立绘']) {
      const input = modal.getByLabel(field, { exact: true });
      await input.scrollIntoViewIfNeeded();
      const bounds = await input.boundingBox();
      assert.ok(bounds.x >= 0 && bounds.x + bounds.width <= width, `${field} fits at ${width}`);
      assert.equal(await input.evaluate(element => { const rect = element.getBoundingClientRect(); return element.contains(document.elementFromPoint(rect.x + rect.width / 2, rect.y + rect.height / 2)); }), true, `${field} is not obscured at ${width}x${height}`);
    }
  }
});

test('missing-primary filter follows canonical characters, composes with style and refreshes after setting or clearing a primary', { skip: !chromium }, async t => {
  const { page, modal } = await render(t, { primaryPortraits: { 'actor-1': 'guide' } });
  const checkbox = modal.getByRole('checkbox', { name: '未设置主立绘', exact: true });
  const total = modal.locator('.ri-section-heading h3 span');
  assert.equal(await checkbox.isChecked(), false);
  assert.equal(await total.innerText(), '34');
  await modal.getByRole('button', { name: '下一页', exact: true }).click();
  await checkbox.check();
  assert.equal(await total.innerText(), '33', 'all portraits of the unassigned canonical character remain, including redirected assets');
  assert.match(await modal.locator('.ri-pager').innerText(), /1 \/ 6/);
  assert.equal(await modal.locator(':scope > .ri-modal-content').evaluate(element => element.scrollTop), 0);
  await modal.getByLabel('立绘风格', { exact: true }).selectOption('photorealistic');
  assert.equal(await total.innerText(), '8');
  await modal.getByRole('button', { name: '设为主立绘', exact: true }).first().click();
  await modal.getByText('没有匹配的立绘', { exact: true }).waitFor();
  assert.equal(await total.innerText(), '0', 'setting one primary removes every portrait belonging to that character');
  assert.equal(await checkbox.isChecked(), true);
  await checkbox.uncheck();
  assert.equal(await total.innerText(), '9');
  await modal.getByRole('button', { name: '取消主立绘', exact: true }).first().click();
  await modal.getByRole('button', { name: '取消主立绘', exact: true }).waitFor({ state: 'hidden' });
  await checkbox.check();
  assert.equal(await total.innerText(), '8');
  await modal.getByLabel('搜索角色名', { exact: true }).fill('向导');
  await modal.getByText('没有匹配的立绘', { exact: true }).waitFor();
  await modal.getByRole('button', { name: '关闭', exact: true }).click();
  await page.getByRole('button', { name: '项目资产库', exact: true }).click();
  assert.equal(await checkbox.isChecked(), false, 'reopening defaults to all portraits');
  assert.equal(await total.innerText(), '34');
});

test('uninserted filter combines with chapters, resets pagination and removes confirmed insertions immediately', { skip: !chromium }, async t => {
  const { page, modal } = await render(t, { insertedAssets: ['scene-0', 'scene-9'] });
  await modal.getByRole('tab', { name: /场景插画/ }).click();
  const checkbox = modal.getByRole('checkbox', { name: '未插入正文', exact: true });
  const total = modal.locator('.ri-section-heading h3 span');
  assert.equal(await checkbox.isChecked(), false);
  assert.equal(await total.innerText(), '13');
  await modal.getByRole('button', { name: '下一页', exact: true }).click();
  await checkbox.check();
  assert.equal(await total.innerText(), '11');
  assert.match(await modal.locator('.ri-pager').innerText(), /1 \/ 2/);
  await modal.getByRole('combobox', { name: /^章节（按章节顺序）/ }).selectOption('chapter-0');
  assert.equal(await total.innerText(), '7');
  await modal.getByRole('button', { name: '下一页', exact: true }).click();
  await modal.getByRole('button', { name: '插入正文', exact: true }).click();
  await page.getByRole('dialog', { name: '确认插入位置', exact: true }).getByRole('button', { name: '确认插入正文', exact: true }).click();
  await modal.waitFor();
  assert.equal(await checkbox.isChecked(), true);
  assert.equal(await total.innerText(), '6');
  assert.equal(await modal.locator('.ri-pager').count(), 0, 'shrinking to one page hides pagination');
  assert.equal(await modal.locator('.ri-asset').count(), 6, 'the remaining page is displayed');
  assert.equal(await modal.getByRole('button', { name: '已插入', exact: true }).count(), 0);
  await checkbox.uncheck();
  assert.equal(await total.innerText(), '8');
  assert.equal(await modal.getByRole('button', { name: '已插入', exact: true }).count(), 1);
  await modal.getByRole('tab', { name: /封面/ }).click();
  assert.equal(await modal.getByRole('checkbox').count(), 0);
  assert.equal(await total.innerText(), '13');
});

test('fully inserted chapter shows a filter-specific empty state and unchecking restores all images', { skip: !chromium }, async t => {
  const { modal } = await render(t, { insertedAssets: Array.from({ length: 8 }, (_, i) => 'scene-' + i) });
  await modal.getByRole('tab', { name: /场景插画/ }).click();
  await modal.getByRole('combobox', { name: /^章节（按章节顺序）/ }).selectOption('chapter-0');
  await modal.getByRole('checkbox', { name: '未插入正文', exact: true }).check();
  await modal.getByText('没有匹配的插画', { exact: true }).waitFor();
  assert.equal(await modal.locator('.ri-pager').count(), 0);
  await modal.getByRole('checkbox', { name: '未插入正文', exact: true }).uncheck();
  assert.equal(await modal.locator('.ri-section-heading h3 span').innerText(), '8');
});

test('asset library headings scroll away instead of covering cards in regular and custom themes', { skip: !chromium }, async t => {
  const { page, modal } = await render(t);
  for (const theme of ['light', 'custom']) {
    await page.evaluate(theme => { document.documentElement.dataset.renovelThemeMode = theme; }, theme);
    for (const [width, height] of [[390,844], [1280,800]]) {
      await page.setViewportSize({ width, height });
      for (const name of ['角色立绘', '场景插画']) {
        await modal.getByRole('tab', { name: new RegExp(name) }).click();
        const heading = modal.locator('.ri-section-heading');
        assert.equal(await heading.evaluate(element => getComputedStyle(element).position), 'static');
        await modal.locator('.ri-pager').scrollIntoViewIfNeeded();
        const content = await modal.locator(':scope > .ri-modal-content').boundingBox();
        const bounds = await heading.boundingBox();
        assert.ok(bounds.y + bounds.height <= content.y, `${theme} ${name} ${width}: heading leaves the scrollport`);
      }
    }
  }
});

for (const outcome of ['confirm', 'cancel', 'failure']) {
  test(`scene insertion ${outcome} preserves the project library page, chapter and scroll`, { skip: !chromium }, async t => {
    const { page, modal } = await render(t, { failInsert: outcome === 'failure' });
    await page.setViewportSize({ width: 320, height: 740 });
    await modal.getByRole('tab', { name: /场景插画/ }).click();
    await modal.getByRole('combobox', { name: /^章节（按章节顺序）/ }).selectOption('chapter-0');
    await modal.getByRole('button', { name: '下一页', exact: true }).click();
    const insert = modal.getByRole('button', { name: '插入正文', exact: true }).first();
    await insert.scrollIntoViewIfNeeded();
    const before = await modal.locator(':scope > .ri-modal-content').evaluate(element => element.scrollTop);
    assert.ok(before > 0);
    await insert.click();
    const reader = page.getByRole('dialog', { name: '确认插入位置', exact: true });
    await reader.waitFor();
    assert.equal(await modal.isVisible(), false, 'library is hidden behind the reader');
    if (outcome !== 'cancel') {
      await reader.getByRole('button', { name: '确认插入正文', exact: true }).click();
      if (outcome === 'failure') {
        await reader.getByText('测试插入失败', { exact: true }).waitFor();
        assert.equal(await modal.isVisible(), false, 'failed insert remains available for retry');
      }
    }
    if (outcome !== 'confirm') await reader.getByRole('button', { name: '关闭', exact: true }).click();
    await modal.waitFor();
    assert.match(await modal.locator('.ri-pager').innerText(), /2 \/ 2/);
    assert.equal(await modal.getByRole('combobox', { name: /^章节（按章节顺序）/ }).inputValue(), 'chapter-0');
    assert.equal(await modal.locator(':scope > .ri-modal-content').evaluate(element => element.scrollTop), before);
    assert.equal(await modal.getByRole('button', { name: '已插入', exact: true }).count(), outcome === 'confirm' ? 1 : 0);
  });
}

test('portrait pages group the highest-occurrence character first, including redirected identities and filtered styles', { skip: !chromium }, async t => {
  const { modal } = await render(t);
  const names = [];
  for (let page = 1; page <= 6; page += 1) {
    names.push(...await modal.locator('.ri-asset-context').allTextContents());
    if (page < 6) await modal.getByRole('button', { name: '下一页', exact: true }).click();
  }
  assert.deepEqual(names, [...Array(33).fill('角色立绘 · 旅行者'), '角色立绘 · 向导']);
  await modal.getByLabel('立绘风格', { exact: true }).selectOption('photorealistic');
  assert.deepEqual(await modal.locator('.ri-asset-context').allTextContents(), Array(6).fill('角色立绘 · 旅行者'));
  await modal.getByRole('button', { name: '下一页', exact: true }).click();
  assert.deepEqual(await modal.locator('.ri-asset-context').allTextContents(), ['角色立绘 · 旅行者', '角色立绘 · 旅行者', '角色立绘 · 向导']);
});
