import assert from 'node:assert/strict';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

// Real React, localStorage, focus and layout in isolated Chrome. Persistence/CAS
// endpoints are fixtures; these tests are not installed-app acceptance.
const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || 'playwright')); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }
const root = fileURLToPath(new URL('../../..', import.meta.url));
const origin = 'http://127.0.0.1:32128';
const storageKey = 'renovel.illustration-job-dismissals.v1';
const fixture = `
import React from 'react';
import {createRoot} from 'react-dom/client';
import {BackgroundJobs} from './apps/ui/src/illustrations/background-jobs';
import {IllustrationClient} from './apps/ui/src/illustrations/client';
import {VIDEO_JOBS_CHANGED} from './apps/ui/src/illustrations/video-composer';
import {IMAGE_JOBS_CHANGED_EVENT} from './apps/ui/src/illustrations/background-job-state';
import {JOB_DISMISSALS_STORAGE_KEY} from './apps/ui/src/illustrations/background-job-dismissals';
import {jobEventSignature} from './apps/ui/src/illustrations/background-job-dismissals';
import {applySelection} from './packages/skin/src/apply';
import {NIGHT_TOKENS} from './packages/skin/src/model';
const state={calls:[],opened:[],lastRevision:-1,lastJobs:[],videoJobs:[],videoCounts:{activeCount:0,results:[]},failStorage:false,writes:0,jobEventSignature};
const nativeSetItem=Storage.prototype.setItem;
Storage.prototype.setItem=function(key,value){
 if(key===JOB_DISMISSALS_STORAGE_KEY){state.writes++;if(state.failStorage)throw new DOMException('Fixture quota failure','QuotaExceededError');}
 return nativeSetItem.call(this,key,value);
};
const client=new IllustrationClient(async(command,args)=>{
 const {method,path,body}=args;
 state.calls.push({method,path,body});
 if(command!=='illustration_request')throw Error('Unexpected fixture command');
 if(method==='GET'&&path==='/api/video-jobs/notifications')return state.videoCounts;
 if(method==='GET'&&path.startsWith('/api/video-jobs?page='))return {jobs:state.videoJobs,page:1,totalPages:1,
  clearableCount:state.videoJobs.filter(job=>job.clearable).length,failedCount:state.videoJobs.filter(job=>job.clearable&&job.status!=='succeeded').length};
 if(method==='POST'&&path==='/api/video-jobs/cleanup'){
  const matched=job=>job.clearable&&(body.scope==='all'||(body.scope==='failed'&&job.status!=='succeeded')||
      (body.scope==='selected'&&body.jobs.some(item=>item.id===job.id&&item.revision===job.revision)));
  const cleared=state.videoJobs.filter(matched).length;
  state.videoJobs=state.videoJobs.filter(job=>!matched(job));
  return {cleared,skipped:0};
 }
 if(method==='POST'&&path==='/api/illustration-jobs/delete'){
  const response=await fetch('/fixture-delete',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify(body)});
  if(!response.ok)throw Error('Fixture persistence failure');
  return response.json();
 }
 if(method!=='GET'||path!=='/api/illustration-jobs')throw Error('Unexpected fixture request');
 const response=await fetch('/fixture-jobs');
 const data=await response.json();
 state.lastJobs=data.jobs;state.lastRevision=data.revision;
 return {jobs:data.jobs};
},null);
state.refreshVideo=()=>window.dispatchEvent(new CustomEvent(VIDEO_JOBS_CHANGED));
state.refresh=()=>window.dispatchEvent(new CustomEvent(IMAGE_JOBS_CHANGED_EVENT));
state.setTheme=mode=>applySelection(document,{schemaVersion:1,mode,customSkinId:mode==='custom'?'glass':null,updatedAt:1},mode==='custom'?{id:'glass',tone:'dark',tokens:NIGHT_TOKENS}:null);
window.fixture=state;
state.setTheme('light');
createRoot(document.getElementById('app')).render(<BackgroundJobs client={client} onOpen={view=>state.opened.push(view)}/>);
`;
const bundle = await build({ absWorkingDir: root, stdin: { contents: fixture, loader: 'tsx', resolveDir: root }, bundle: true, platform: 'browser', format: 'iife', write: false, loader: { '.css': 'empty' }, define: { 'process.env.NODE_ENV': '"production"' } });
const css = await readFile(new URL('../src/illustrations/background-jobs.css', import.meta.url), 'utf8');
const job = (id, status = 'succeeded', extra = {}) => ({ id, status, projectId: 'qa-' + id, projectName: '办公室项目 ' + id, purpose: 'cover', targetId: null, assetId: status === 'succeeded' ? 'asset-' + id : null, error: null, createdAt: 100, updatedAt: 101, ...extra });
const row = (page, id) => page.locator(`article[data-job-id="${id}"]`);
const button = (page, name) => page.getByRole('button', { name, exact: true });
const noticeStorage = page => page.evaluate(key => localStorage.getItem(key), storageKey);
const openPanel = page => page.locator('.ri-background-trigger').click();
const confirmClear = page => button(page, '确认清理通知').click();

async function render(t, jobs, viewport = { width: 320, height: 740 }) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  const page = await browser.newPage({ viewport });
  page.setDefaultTimeout(5000);
  let currentJobs = structuredClone(jobs), revision = 0, failure = false;
  const deletions = [], deleted = new Set();
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  t.after(async () => {
    try {
      assert.deepEqual(errors, [], 'no React/browser errors');
      const calls = await page.evaluate(() => window.fixture.calls);
      assert.ok(calls.length);
      assert.ok(calls.every(call => call.method === 'GET' && (call.path === '/api/illustration-jobs' || call.path === '/api/video-jobs/notifications' || /^\/api\/video-jobs\?page=\d+$/.test(call.path)) || call.method === 'POST' && ['/api/illustration-jobs/delete','/api/video-jobs/cleanup'].includes(call.path)), 'media task center only reads or dismisses notifications');
    } finally { await browser.close(); }
  });
  await page.route(origin + '/**', async route => {
    const pathname = new URL(route.request().url()).pathname;
    if (pathname === '/fixture-jobs') return route.fulfill({ json: { jobs: currentJobs, revision } });
    if (pathname === '/fixture-delete') {
      const selection = route.request().postDataJSON().jobs;
      deletions.push(selection);
      if (failure) return route.fulfill({ status: 500, json: { error: 'fixture persistence failure' } });
      const deletedJobIds = [], skipped = [];
      for (const item of selection) {
        const current = currentJobs.find(job => job.id === item.jobId && job.projectId === item.projectId);
        const reason = !current ? 'missing' : ['queued','sent','running'].includes(current.status) ? 'active' : current.status !== item.expectedStatus || current.updatedAt !== item.expectedUpdatedAt ? 'changed' : null;
        if (reason) skipped.push({ jobId: item.jobId, reason });
        else { deletedJobIds.push(item.jobId); deleted.add(item.jobId); }
      }
      currentJobs = currentJobs.filter(job => !deleted.has(job.id));
      return route.fulfill({ json: { deletedJobIds, deletedPromptDraftIds: deletedJobIds.map(id => 'draft-' + id), skipped } });
    }
    if (pathname === '/fixture.js') return route.fulfill({ contentType: 'text/javascript', body: bundle.outputFiles[0].text });
    if (pathname === '/fixture.css') return route.fulfill({ contentType: 'text/css', body: css });
    return route.fulfill({ contentType: 'text/html', body: '<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="/fixture.css"><style>body{margin:0;font-family:Arial,sans-serif;background:var(--bg-base);color:var(--text-primary)}.sidebar-container{width:48px}.menu-items{display:flex;flex-direction:column}#outside{position:absolute;right:0;bottom:0}</style></head><body><nav class="sidebar-container"><div class="menu-items"></div></nav><button id="outside">外部内容</button><div id="app"></div><script src="/fixture.js"></script></body></html>' });
  });
  await page.goto(origin);
  await page.waitForFunction(() => window.fixture?.lastRevision === 0);
  await page.locator('.ri-background-trigger').waitFor();
  const update = async next => {
    currentJobs = structuredClone(next).filter(job => !deleted.has(job.id)); revision++;
    await page.evaluate(() => window.fixture.refresh());
    await page.waitForFunction(value => window.fixture.lastRevision === value, revision);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  };
  return { page, update, deletions, setFailure: value => { failure = value; }, current: () => structuredClone(currentJobs) };
}

test('single persistent delete is explicit, cancel is read-only, and reload keeps deleted history quiet', { skip: !chromium }, async t => {
  const { page, deletions, current } = await render(t, [job('one'), job('two')]);
  await openPanel(page);
  await row(page, 'one').getByRole('button', { name: '删除通知', exact: true }).click();
  assert.match(await page.getByRole('alertdialog').innerText(), /项目生成记录及不再被其他任务使用的提示词草稿/);
  assert.match(await page.getByRole('alertdialog').innerText(), /成功图片、封面和正文插图会保留/);
  assert.equal(await noticeStorage(page), null);
  await button(page, '取消').click();
  assert.equal(await row(page, 'one').count(), 1);
  assert.equal(deletions.length, 0);
  assert.equal(await noticeStorage(page), null);
  await row(page, 'one').getByRole('button', { name: '删除通知', exact: true }).click();
  await confirmClear(page);
  // Confirmation temporarily replaces the list; wait for the acknowledged
  // deletion to close it before asserting which history rows remain.
  await page.getByRole('alertdialog').waitFor({ state: 'detached' });
  await row(page, 'one').waitFor({ state: 'detached' });
  assert.equal(await row(page, 'two').count(), 1);
  assert.deepEqual(current().map(item => item.id), ['two'], 'server history removed only after acknowledgement');
  assert.equal(await noticeStorage(page), null, 'new deletion has no device-only dismissal');
  assert.deepEqual(deletions[0], [{ projectId:'qa-one',jobId:'one',expectedStatus:'succeeded',expectedUpdatedAt:101 }]);
  await page.reload();
  await page.waitForFunction(() => window.fixture?.lastRevision === 0);
  assert.equal(await page.locator('.ri-background-new').count(), 0);
  await openPanel(page);
  assert.equal(await row(page, 'one').count(), 0);
  assert.equal(await row(page, 'two').count(), 1);
});

test('selection survives pagination, select-current-page only adds eligible rows, and deselect does not dismiss', { skip: !chromium }, async t => {
  // The timeline is chronological, including running jobs. Give this row a
  // newer timestamp so this pagination fixture intentionally puts it first.
  const jobs = [job('active', 'running', { createdAt: 102 }), ...Array.from({ length: 12 }, (_, i) => job(String(i + 1).padStart(2, '0')))];
  const { page, deletions } = await render(t, jobs);
  await openPanel(page);
  assert.equal(await row(page, 'active').getByRole('checkbox').isDisabled(), true);
  await button(page, '选择当前页').click();
  assert.equal(await button(page, '删除已选（9）').count(), 1);
  await button(page, '下一页').click();
  await row(page, '10').getByRole('checkbox').check();
  assert.equal(await button(page, '删除已选（10）').count(), 1);
  await button(page, '上一页').click();
  assert.equal(await row(page, '01').getByRole('checkbox').isChecked(), true);
  await button(page, '取消选择').click();
  assert.equal(await button(page, '删除已选（0）').isDisabled(), true);
  assert.equal(await noticeStorage(page), null);
  await row(page, '01').getByRole('checkbox').check();
  await button(page, '下一页').click();
  await row(page, '10').getByRole('checkbox').check();
  await button(page, '删除已选（2）').click();
  assert.match(await page.getByRole('alertdialog').innerText(), /删除所选 2 条/);
  await confirmClear(page);
  await page.getByRole('alertdialog').waitFor({ state:'detached' });
  assert.equal(deletions[0].length, 2);
  await button(page, '上一页').click();
  assert.equal(await row(page, '01').count(), 0);
  assert.equal(await row(page, '10').count(), 0);
  assert.equal(await row(page, 'active').count(), 1);
});

test('clear all retains queued/sent/running and atomically removes unknown tracking after explicit warning', { skip: !chromium }, async t => {
  const jobs = ['queued', 'sent', 'running', 'succeeded', 'failed', 'cancelled', 'unknown', 'abandoned'].map(status => job(status, status));
  const { page, update } = await render(t, jobs);
  await openPanel(page);
  for (const status of ['queued', 'sent', 'running']) assert.equal(await row(page, status).getByRole('button', { name: '删除通知', exact: true }).isDisabled(), true);
  await button(page, '清空全部通知').click();
  assert.match(await page.getByRole('alertdialog').innerText(), /清空 5 条图片任务通知/);
  assert.match(await page.getByRole('alertdialog').innerText(), /同时放弃本地追踪，不代表上游停止/);
  await confirmClear(page);
  await page.getByRole('alertdialog').waitFor({ state:'detached' });
  assert.deepEqual(await page.locator('article[data-job-id]').evaluateAll(items => items.map(item => item.dataset.jobId)), ['queued', 'running', 'sent']);
  assert.equal(await button(page, '清空全部通知').isDisabled(), true);
  assert.equal(await button(page, '清空失败事件').isDisabled(), true);
  assert.equal(await button(page, '选择当前页').isDisabled(), true);
  await button(page, '关闭媒体任务面板').click();
  await page.reload();
  await page.waitForFunction(() => window.fixture?.lastRevision === 0);
  assert.equal(await page.locator('.ri-background-new').count(), 0, 'cleared unknown is quiet after reload');
  await update([...jobs, job('new-result', 'succeeded', { updatedAt:102 })]);
  assert.match(await page.locator('.ri-background-trigger').getAttribute('aria-label'), /1 项新结果/);
  await openPanel(page);
  assert.equal(await row(page, 'new-result').count(), 1);
  assert.equal(await row(page, 'unknown').count(), 0, 'durable deletion does not resurrect abandoned tracking');
  assert.equal(await row(page, 'failed').count(), 0);
});

test('clear-failed explicitly covers four non-success states and preserves mixed success and active jobs', { skip: !chromium }, async t => {
  const jobs = ['queued', 'sent', 'running', 'succeeded', 'failed', 'cancelled', 'unknown', 'abandoned'].map(status => job(status, status));
  const { page, deletions } = await render(t, jobs);
  await openPanel(page);
  await button(page, '清空失败事件').click();
  const text = await page.getByRole('alertdialog').innerText();
  assert.match(text, /清空 4 条失败事件通知/);
  assert.match(text, /生成失败、已取消、结果未知和已放弃追踪/);
  assert.match(text, /不代表上游停止/);
  await confirmClear(page);
  await page.getByRole('alertdialog').waitFor({ state:'detached' });
  assert.deepEqual(await page.locator('article[data-job-id]').evaluateAll(items => items.map(item => item.dataset.jobId)), ['queued', 'running', 'sent', 'succeeded']);
  assert.equal(await button(page, '清空失败事件').isDisabled(), true);
  assert.equal(await button(page, '清空全部通知').isEnabled(), true);
  assert.equal(deletions[0].length, 4);
});

for (const kind of ['清空全部通知', '清空失败事件']) {
  test(`${kind} freezes exact confirmed events while newer results and arrivals survive`, { skip: !chromium }, async t => {
    const original = [job('failed', 'failed'), job('unknown', 'unknown')];
    const { page, update, deletions } = await render(t, original);
    await openPanel(page);
    await button(page, kind).click();
    await update([original[0], job('unknown', 'succeeded', { updatedAt: 102 }), job('new-failed', 'failed')]);
    assert.match(await page.getByRole('alertdialog').locator('h2').innerText(), /2 条/);
    assert.match(await page.locator('.ri-background-trigger').getAttribute('aria-label'), /2 项新结果/);
    await confirmClear(page);
    await page.getByRole('alertdialog').waitFor({ state:'detached' });
    assert.equal(await row(page, 'failed').count(), 0);
    assert.equal(await row(page, 'unknown').count(), 1);
    assert.equal(await row(page, 'new-failed').count(), 1);
    assert.equal(deletions[0].length, 2, 'original CAS selection frozen; server rejects the changed result');
    assert.match(await page.getByRole('status').filter({ hasText:'已清理' }).innerText(), /1 条记录.*跳过/);
  });
}

test('server persistence failure keeps records visible, cancelled retry stays unchanged on reload', { skip: !chromium }, async t => {
  const { page, setFailure } = await render(t, [job('one', 'failed')]);
  await openPanel(page);
  setFailure(true);
  await button(page, '清空失败事件').click();
  await confirmClear(page);
  await page.getByRole('alert').filter({hasText:'清理未完成'}).waitFor();
  assert.match(await page.getByRole('alert').innerText(), /清理未完成，记录仍然保留/);
  assert.equal(await noticeStorage(page), null);
  assert.equal(await page.getByRole('alertdialog').count(), 1);
  await button(page, '取消').click();
  assert.equal(await row(page, 'one').count(), 1);
  await page.reload();
  await page.waitForFunction(() => window.fixture?.lastRevision === 0);
  await openPanel(page);
  assert.equal(await row(page, 'one').count(), 1);
  assert.equal(await noticeStorage(page), null);
});

test('legacy v1 migrates only exact terminal signatures and retains a same-id newer result', { skip: !chromium }, async t => {
  const original = job('old','failed'), before = job('changed','unknown');
  const { page, deletions } = await render(t, [original,job('changed','succeeded',{updatedAt:102}),job('active','running')]);
  await page.evaluate(({key,jobs}) => localStorage.setItem(key,JSON.stringify({version:1,events:jobs.map(window.fixture.jobEventSignature)})), {key:storageKey,jobs:[original,before]});
  await page.reload();
  await page.waitForFunction(key => JSON.parse(localStorage.getItem(key)).events.length === 0, storageKey);
  assert.deepEqual(deletions[0].map(row=>row.jobId), ['old']);
  assert.match(await page.locator('.ri-background-trigger').getAttribute('aria-label'), /1 项新结果/);
  await openPanel(page);
  assert.equal(await row(page,'old').count(),0);
  assert.equal(await row(page,'changed').count(),1);
  assert.equal(await row(page,'active').count(),1);
});

test('legacy migration persistence failure is visible, retry is explicit, and local marker failure never deletes a newer event', { skip: !chromium }, async t => {
  const original = job('old','failed');
  const { page, setFailure, deletions } = await render(t, [original]);
  await page.evaluate(({key,job}) => localStorage.setItem(key,JSON.stringify({version:1,events:[window.fixture.jobEventSignature(job)]})), {key:storageKey,job:original});
  setFailure(true);
  await page.reload(); await openPanel(page);
  await page.getByRole('alert').filter({hasText:'旧清理记录尚未同步'}).waitFor();
  assert.equal(await row(page,'old').count(),1);
  assert.equal(JSON.parse(await noticeStorage(page)).events.length,1);
  setFailure(false);
  await page.evaluate(()=>{window.fixture.failStorage=true;});
  await button(page,'重试迁移').click();
  await page.getByRole('alert').filter({hasText:'旧清理记录已同步'}).waitFor();
  assert.equal(await row(page,'old').count(),0,'server acknowledged removal is genuine despite local marker failure');
  assert.equal(JSON.parse(await noticeStorage(page)).events.length,1);
  await page.evaluate(()=>{window.fixture.failStorage=false;});
  await button(page,'重试迁移').click();
  await page.waitForFunction(key=>JSON.parse(localStorage.getItem(key)).events.length===0,storageKey);
  assert.equal(deletions.length,2,'retiring an already-migrated marker does not send another delete');
});

test('checkboxes participate in the focus trap, Escape cancels confirmation and a second Escape closes the panel', { skip: !chromium }, async t => {
  const { page } = await render(t, [job('one')]);
  await openPanel(page);
  const checkbox = row(page, 'one').getByRole('checkbox');
  await checkbox.focus();
  await page.keyboard.press('Space');
  assert.equal(await checkbox.isChecked(), true);
  await page.keyboard.press('Tab');
  assert.equal(await row(page, 'one').getByRole('button', { name: '查看所属项目图片', exact: true }).evaluate(item => item === document.activeElement), true);
  const close = button(page, '关闭媒体任务面板');
  await close.focus();
  await page.keyboard.press('Shift+Tab');
  assert.equal(await row(page, 'one').getByRole('button', { name: '删除通知', exact: true }).evaluate(item => item === document.activeElement), true);
  await page.keyboard.press('Tab');
  assert.equal(await close.evaluate(item => item === document.activeElement), true);
  await button(page, '删除已选（1）').click();
  assert.equal(await button(page, '取消').evaluate(item => item === document.activeElement), true);
  await page.keyboard.press('Escape');
  await page.getByRole('alertdialog').waitFor({ state: 'detached' });
  assert.equal(await noticeStorage(page), null);
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === '关闭媒体任务面板');
  await page.keyboard.press('Escape');
  await page.getByRole('dialog').waitFor({ state: 'detached' });
  await page.waitForFunction(() => document.activeElement?.classList.contains('ri-background-trigger'));
  assert.equal(await page.locator('.ri-background-trigger').evaluate(item => item === document.activeElement), true);
});

test('video tasks update the closed media badge and keep completion unread until the video tab is opened', { skip: !chromium }, async t => {
  const { page } = await render(t, []);
  const background = page.locator('.ri-background-trigger');
  await page.waitForFunction(() => localStorage.getItem('renovel.video-notifications.v1') !== null);
  await page.evaluate(() => {
    window.fixture.videoCounts = { activeCount: 2, results: [] };
    window.fixture.refreshVideo();
  });
  await background.locator('.ri-background-count').waitFor();
  assert.equal(await background.locator('.ri-background-count').innerText(), '2');
  await page.evaluate(() => {
    window.fixture.videoCounts = { activeCount: 1, results: [{ id: 'finished-video', revision: 200 }] };
    window.fixture.refreshVideo();
  });
  await background.locator('.ri-background-new').waitFor();
  assert.equal(await background.locator('.ri-background-new').innerText(), '1');
  await openPanel(page);
  assert.equal(await background.locator('.ri-background-new').count(), 1);
  const videoTab = page.getByRole('tab', { name: '视频任务', exact: true });
  assert.equal(await videoTab.locator('.ri-background-new').evaluate(badge => badge.offsetParent === badge.parentElement), true);
  await videoTab.click();
  await background.locator('.ri-background-new').waitFor({ state: 'detached' });
  assert.equal(await background.locator('.ri-background-count').innerText(), '1');
});

test('media tabs preserve image selection and refresh video progress with a link to project records', { skip: !chromium }, async t => {
  const { page } = await render(t, [job('image-one')]);
  await page.evaluate(() => window.fixture.videoJobs = [{
    id: 'video-one', projectId: 'project-video', projectName: '视频项目', status: 'waiting_slot',
    chapterTitle: '第一章', categoryName: '开场', mode: 'i2v', durationSeconds: 12, updatedAt: 100, error: null,
  }]);
  await openPanel(page);
  const panel = page.getByRole('dialog', { name: '媒体任务', exact: true });
  const image = panel.getByRole('tab', { name: '图片任务', exact: true });
  const video = panel.getByRole('tab', { name: '视频任务', exact: true });
  assert.equal(await image.getAttribute('aria-selected'), 'true');
  assert.equal(await page.evaluate(() => window.fixture.calls.some(call => call.path.startsWith('/api/video-jobs?page='))), false);
  await row(page, 'image-one').getByRole('checkbox').check();
  await image.focus();
  await page.keyboard.press('ArrowRight');
  const jobRow = panel.locator('[data-video-job-id="video-one"]');
  await jobRow.getByText('等待包月名额').waitFor();
  assert.equal(await video.getAttribute('aria-selected'), 'true');
  assert.match(await jobRow.innerText(), /第一章.*图生视频.*12 秒/);
  assert.equal(await panel.getByRole('button', { name: '清空全部通知', exact: true }).isDisabled(), true);
  await page.evaluate(() => window.fixture.videoJobs[0].status = 'downloading');
  await jobRow.getByText('保存成片').waitFor({ timeout: 8000 });
  await image.click();
  assert.equal(await row(page, 'image-one').getByRole('checkbox').isChecked(), true);
  await video.click();
  await panel.getByRole('button', { name: '查看所属项目视频' }).click();
  assert.deepEqual(await page.evaluate(() => window.fixture.opened), [{ projectId: 'project-video', view: 'workspace', initialRecordKind: 'video' }]);
  await panel.waitFor({ state: 'detached' });
});

test('video notification cleanup supports selected, failed and all while leaving an active row', { skip: !chromium }, async t => {
  const { page } = await render(t, [job('image-one')]);
  await page.evaluate(() => window.fixture.videoJobs = [
    ['working', 'generating_frame', false], ['failed', 'paused', true],
    ['selected', 'succeeded', true], ['last', 'succeeded', true],
  ].map(([id, status, clearable]) => ({ id, status, clearable, revision: 3, projectId: 'project-video',
    projectName: '视频项目 ' + id, updatedAt: 100 })));
  await openPanel(page);
  await page.getByRole('tab', { name: '视频任务', exact: true }).click();
  const video = id => page.locator('[data-video-job-id="' + id + '"]');
  await video('working').waitFor();
  assert.equal(await video('working').getByRole('checkbox').isDisabled(), true);
  await button(page, '选择当前页').click();
  assert.equal(await button(page, '删除已选（3）').isEnabled(), true);
  await button(page, '取消选择').click();
  await video('selected').getByRole('checkbox').check();
  await button(page, '删除已选（1）').click();
  await confirmClear(page);
  await video('selected').waitFor({ state: 'detached' });
  await video('failed').waitFor();
  await button(page, '清空失败事件').click();
  await confirmClear(page);
  await video('failed').waitFor({ state: 'detached' });
  await video('last').waitFor();
  await button(page, '清空全部通知').click();
  await confirmClear(page);
  await video('last').waitFor({ state: 'detached' });
  await video('working').waitFor();
  assert.equal(await button(page, '清空全部通知').isDisabled(), true);
  const requests = await page.evaluate(() => window.fixture.calls.filter(call => call.path === '/api/video-jobs/cleanup').map(call => call.body));
  assert.deepEqual(requests, [{ scope: 'selected', jobs: [{ id: 'selected', revision: 3 }] }, { scope: 'failed' }, { scope: 'all' }]);
});

test('320px, landscape and reduced keyboard viewport retain scrollable cleanup and confirmation in all three themes', { skip: !chromium }, async t => {
  const longName = '办公室项目与非常长的章节说明'.repeat(10);
  const { page } = await render(t, [job('unknown', 'unknown', { projectName: longName, error: '可恢复的网络提示'.repeat(30) }), job('active', 'running')]);
  await openPanel(page);
  for (const mode of ['light', 'dark', 'custom']) {
    await page.evaluate(value => window.fixture.setTheme(value), mode);
    for (const viewport of [{ width: 320, height: 740 }, { width: 844, height: 390 }, { width: 320, height: 280 }]) {
      await page.setViewportSize(viewport);
      // CDP resizing resolves before resize/visualViewport listeners and the
      // resulting React commit. Wait for that state, not for the assertions to
      // become true; an incorrect panel layout still fails below.
      await page.waitForFunction(({ width, height }) => {
        const mask = document.querySelector('.ri-background-mask');
        return innerWidth === width && innerHeight === height &&
          Number.parseFloat(mask?.style.width) === width && Number.parseFloat(mask?.style.height) === height;
      }, viewport);
      const bounds = await page.locator('.ri-background-panel').evaluate(panel => {
        const rect = panel.getBoundingClientRect();
        const list = panel.querySelector('.ri-background-list');
        return { inside: rect.left >= 0 && rect.right <= innerWidth + 1 && rect.top >= 0 && rect.bottom <= innerHeight + 1, overflow: panel.scrollWidth > panel.clientWidth + 1 || list.scrollWidth > list.clientWidth + 1, listHeight: list.clientHeight, tokenColor: getComputedStyle(panel).color === getComputedStyle(document.body).color, minimumButtons: [...panel.querySelectorAll('button')].every(button => button.getBoundingClientRect().height >= 44), diagnostics: { rect: rect.toJSON(), viewport: { width: innerWidth, height: innerHeight }, maskStyle: panel.parentElement.getAttribute('style') } };
      });
      assert.equal(bounds.inside, true, `${mode} ${viewport.width}x${viewport.height}: panel stays in viewport ${JSON.stringify(bounds.diagnostics)}`);
      assert.equal(bounds.overflow, false, `${mode}: no horizontal overflow`);
      assert.ok(bounds.listHeight > 44, `${mode}: list remains scrollable`);
      assert.equal(bounds.tokenColor, true, `${mode}: semantic text colors`);
      assert.equal(bounds.minimumButtons, true, `${mode}: minimum touch height`);
      const captureDirectory = process.env.RENOVEL_NOTIFICATION_TEST_SCREENSHOTS;
      if (captureDirectory && viewport.width === 320 && viewport.height === 740) {
        await mkdir(captureDirectory, { recursive: true });
        await page.screenshot({ path: join(captureDirectory, `isolated-react-${mode}-320-list.png`) });
      }
      await button(page, '清空失败事件').click();
      const confirmation = await page.getByRole('alertdialog').evaluate(panel => {
        const body = panel.querySelector('.ri-background-confirm');
        const footer = panel.querySelector('footer').getBoundingClientRect();
        return { overflow: panel.scrollWidth > panel.clientWidth + 1 || body.scrollWidth > body.clientWidth + 1, bodyHeight: body.clientHeight, footerVisible: footer.bottom <= innerHeight + 1 && footer.top >= 0 };
      });
      assert.equal(confirmation.overflow, false);
      assert.ok(confirmation.bodyHeight > 0);
      assert.equal(confirmation.footerVisible, true);
      if (captureDirectory && viewport.width === 320 && viewport.height === 740) await page.screenshot({ path: join(captureDirectory, `isolated-react-${mode}-320-confirm.png`) });
      await button(page, '取消').click();
    }
  }
  assert.equal(await noticeStorage(page), null);
});
