import assert from 'node:assert/strict';
import { mkdir, readFile } from 'node:fs/promises';
import { join } from 'node:path';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

// Real React, localStorage, focus and layout in isolated Chrome. The read-only
// overview API is a local fixture; these tests are not installed-app acceptance.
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
import {IMAGE_JOBS_CHANGED_EVENT} from './apps/ui/src/illustrations/background-job-state';
import {JOB_DISMISSALS_STORAGE_KEY} from './apps/ui/src/illustrations/background-job-dismissals';
import {applySelection} from './packages/skin/src/apply';
import {NIGHT_TOKENS} from './packages/skin/src/model';
const state={calls:[],opened:[],lastRevision:-1,lastJobs:[],failStorage:false,writes:0};
const nativeSetItem=Storage.prototype.setItem;
Storage.prototype.setItem=function(key,value){
 if(key===JOB_DISMISSALS_STORAGE_KEY){state.writes++;if(state.failStorage)throw new DOMException('Fixture quota failure','QuotaExceededError');}
 return nativeSetItem.call(this,key,value);
};
const client={request:async(method,path)=>{
 state.calls.push({method,path});
 if(method!=='GET'||path!=='/api/illustration-jobs')throw Error('Unexpected fixture mutation');
 const response=await fetch('/fixture-jobs');
 const data=await response.json();
 state.lastJobs=data.jobs;state.lastRevision=data.revision;
 return {jobs:data.jobs};
}};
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
  let currentJobs = structuredClone(jobs), revision = 0;
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  t.after(async () => {
    try {
      assert.deepEqual(errors, [], 'no React/browser errors');
      const calls = await page.evaluate(() => window.fixture.calls);
      assert.ok(calls.length);
      assert.ok(calls.every(call => call.method === 'GET' && call.path === '/api/illustration-jobs'), 'cleanup never calls a mutation API');
    } finally { await browser.close(); }
  });
  await page.route(origin + '/**', async route => {
    const pathname = new URL(route.request().url()).pathname;
    if (pathname === '/fixture-jobs') return route.fulfill({ json: { jobs: currentJobs, revision } });
    if (pathname === '/fixture.js') return route.fulfill({ contentType: 'text/javascript', body: bundle.outputFiles[0].text });
    if (pathname === '/fixture.css') return route.fulfill({ contentType: 'text/css', body: css });
    return route.fulfill({ contentType: 'text/html', body: '<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="/fixture.css"><style>body{margin:0;font-family:Arial,sans-serif;background:var(--bg-base);color:var(--text-primary)}.sidebar-container{width:48px}.menu-items{display:flex;flex-direction:column}#outside{position:absolute;right:0;bottom:0}</style></head><body><nav class="sidebar-container"><div class="menu-items"></div></nav><button id="outside">外部内容</button><div id="app"></div><script src="/fixture.js"></script></body></html>' });
  });
  await page.goto(origin);
  await page.waitForFunction(() => window.fixture?.lastRevision === 0);
  await page.locator('.ri-background-trigger').waitFor();
  const update = async next => {
    currentJobs = structuredClone(next); revision++;
    await page.evaluate(() => window.fixture.refresh());
    await page.waitForFunction(value => window.fixture.lastRevision === value, revision);
    await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  };
  return { page, update };
}

test('single dismissal is explicit, cancel is read-only, and successful storage survives reload without unread', { skip: !chromium }, async t => {
  const { page } = await render(t, [job('one'), job('two')]);
  await openPanel(page);
  await row(page, 'one').getByRole('button', { name: '删除通知', exact: true }).click();
  assert.match(await page.getByRole('alertdialog').innerText(), /图片资产、项目生成历史和任务追溯会保留/);
  assert.equal(await noticeStorage(page), null);
  await button(page, '取消').click();
  assert.equal(await row(page, 'one').count(), 1);
  assert.equal(await noticeStorage(page), null);
  await row(page, 'one').getByRole('button', { name: '删除通知', exact: true }).click();
  await confirmClear(page);
  await row(page, 'one').waitFor({ state: 'detached' });
  assert.equal(await row(page, 'two').count(), 1);
  assert.deepEqual(await page.evaluate(() => window.fixture.lastJobs.map(item => item.id)), ['one', 'two'], 'source history is untouched');
  const saved = JSON.parse(await noticeStorage(page));
  assert.equal(saved.events.length, 1);
  await page.reload();
  await page.waitForFunction(() => window.fixture?.lastRevision === 0);
  assert.equal(await page.locator('.ri-background-new').count(), 0);
  await openPanel(page);
  assert.equal(await row(page, 'one').count(), 0);
  assert.equal(await row(page, 'two').count(), 1);
});

test('selection survives pagination, select-current-page only adds eligible rows, and deselect does not dismiss', { skip: !chromium }, async t => {
  const jobs = [job('active', 'running'), ...Array.from({ length: 12 }, (_, i) => job(String(i + 1).padStart(2, '0')))];
  const { page } = await render(t, jobs);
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
  assert.equal(JSON.parse(await noticeStorage(page)).events.length, 2);
  await button(page, '上一页').click();
  assert.equal(await row(page, '01').count(), 0);
  assert.equal(await row(page, '10').count(), 0);
  assert.equal(await row(page, 'active').count(), 1);
});

test('clear all retains queued/sent/running, clears unknown only after warning, and reappears when unknown completes', { skip: !chromium }, async t => {
  const jobs = ['queued', 'sent', 'running', 'succeeded', 'failed', 'cancelled', 'unknown', 'abandoned'].map(status => job(status, status));
  const { page, update } = await render(t, jobs);
  await openPanel(page);
  for (const status of ['queued', 'sent', 'running']) assert.equal(await row(page, status).getByRole('button', { name: '删除通知', exact: true }).isDisabled(), true);
  await button(page, '清空全部通知').click();
  assert.match(await page.getByRole('alertdialog').innerText(), /清空 5 条图片任务通知/);
  assert.match(await page.getByRole('alertdialog').innerText(), /清理通知不会停止它；后续状态变化会重新显示/);
  await confirmClear(page);
  assert.deepEqual(await page.locator('article[data-job-id]').evaluateAll(items => items.map(item => item.dataset.jobId)), ['queued', 'running', 'sent']);
  assert.equal(await button(page, '清空全部通知').isDisabled(), true);
  assert.equal(await button(page, '清空失败事件').isDisabled(), true);
  assert.equal(await button(page, '选择当前页').isDisabled(), true);
  await button(page, '关闭图片任务面板').click();
  await page.reload();
  await page.waitForFunction(() => window.fixture?.lastRevision === 0);
  assert.equal(await page.locator('.ri-background-new').count(), 0, 'cleared unknown is quiet after reload');
  await update(jobs.map(item => item.id === 'unknown' ? job('unknown', 'succeeded', { updatedAt: 102 }) : item));
  assert.match(await page.locator('.ri-background-trigger').getAttribute('aria-label'), /1 项新结果/);
  await openPanel(page);
  assert.equal(await row(page, 'unknown').count(), 1);
  assert.match(await row(page, 'unknown').innerText(), /已完成/);
  assert.equal(await row(page, 'failed').count(), 0);
});

test('clear-failed explicitly covers four non-success states and preserves mixed success and active jobs', { skip: !chromium }, async t => {
  const jobs = ['queued', 'sent', 'running', 'succeeded', 'failed', 'cancelled', 'unknown', 'abandoned'].map(status => job(status, status));
  const { page } = await render(t, jobs);
  await openPanel(page);
  await button(page, '清空失败事件').click();
  const text = await page.getByRole('alertdialog').innerText();
  assert.match(text, /清空 4 条失败事件通知/);
  assert.match(text, /生成失败、已取消、结果未知和已放弃追踪/);
  assert.match(text, /不会停止它/);
  await confirmClear(page);
  assert.deepEqual(await page.locator('article[data-job-id]').evaluateAll(items => items.map(item => item.dataset.jobId)), ['queued', 'running', 'sent', 'succeeded']);
  assert.equal(await button(page, '清空失败事件').isDisabled(), true);
  assert.equal(await button(page, '清空全部通知').isEnabled(), true);
  assert.equal(JSON.parse(await noticeStorage(page)).events.length, 4);
});

for (const kind of ['清空全部通知', '清空失败事件']) {
  test(`${kind} freezes exact confirmed events while newer results and arrivals survive`, { skip: !chromium }, async t => {
    const original = [job('failed', 'failed'), job('unknown', 'unknown')];
    const { page, update } = await render(t, original);
    await openPanel(page);
    await button(page, kind).click();
    await update([original[0], job('unknown', 'succeeded', { updatedAt: 102 }), job('new-failed', 'failed')]);
    assert.match(await page.getByRole('alertdialog').locator('h2').innerText(), /2 条/);
    assert.match(await page.locator('.ri-background-trigger').getAttribute('aria-label'), /2 项新结果/);
    await confirmClear(page);
    assert.equal(await row(page, 'failed').count(), 0);
    assert.equal(await row(page, 'unknown').count(), 1);
    assert.equal(await row(page, 'new-failed').count(), 1);
    assert.equal(JSON.parse(await noticeStorage(page)).events.length, 1);
  });
}

test('localStorage failure keeps notifications visible with Chinese feedback, and cancelled retry does not hide after reload', { skip: !chromium }, async t => {
  const { page } = await render(t, [job('one', 'failed')]);
  await openPanel(page);
  await page.evaluate(() => { window.fixture.failStorage = true; });
  await button(page, '清空失败事件').click();
  await confirmClear(page);
  assert.match(await page.getByRole('alert').innerText(), /无法保存本机通知清理记录，通知仍然保留/);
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

test('checkboxes participate in the focus trap, Escape cancels confirmation and a second Escape closes the panel', { skip: !chromium }, async t => {
  const { page } = await render(t, [job('one')]);
  await openPanel(page);
  const checkbox = row(page, 'one').getByRole('checkbox');
  await checkbox.focus();
  await page.keyboard.press('Space');
  assert.equal(await checkbox.isChecked(), true);
  await page.keyboard.press('Tab');
  assert.equal(await row(page, 'one').getByRole('button', { name: '查看所属项目图片', exact: true }).evaluate(item => item === document.activeElement), true);
  const close = button(page, '关闭图片任务面板');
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
  await page.waitForFunction(() => document.activeElement?.getAttribute('aria-label') === '关闭图片任务面板');
  await page.keyboard.press('Escape');
  await page.getByRole('dialog').waitFor({ state: 'detached' });
  await page.waitForFunction(() => document.activeElement?.classList.contains('ri-background-trigger'));
  assert.equal(await page.locator('.ri-background-trigger').evaluate(item => item === document.activeElement), true);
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
