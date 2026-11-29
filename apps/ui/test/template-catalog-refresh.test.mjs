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
const bridgeSource = await readFile(new URL('../public/workbench/bridge.js', import.meta.url), 'utf8');
const legacySource = await readFile(new URL('../public/workbench/assets/PromptRewriteEditor-DSPe_4lF.js', import.meta.url), 'utf8');
const invokeStart = legacySource.indexOf('const invokeLegacy='), invokeEnd = legacySource.indexOf(';import', invokeStart);
assert.ok(invokeStart > 0 && invokeEnd > invokeStart);
const directParentInvoke = legacySource.slice(invokeStart, invokeEnd) + ';window.invokeLegacy = invokeLegacy;';
const bundle = await build({ absWorkingDir: root, entryPoints: ['apps/ui/src/workbench-bridge.ts'], bundle: true, write: false, platform: 'browser', format: 'iife', globalName: 'HostWorkbench' });

async function fixture(t, { holdDefaults = false } = {}) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage();
  const errors = []; page.on('pageerror', error => errors.push(error.message));
  await page.route('**/*', route => route.fulfill({ contentType: 'text/html; charset=utf-8', body: '<iframe name="workbench" srcdoc="<main class=&quot;prompt-management&quot;><h1>提示词模板</h1></main>"></iframe>' }));
  await page.goto('http://127.0.0.1:41739/template-cache-fixture');
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  await page.evaluate(({ holdDefaults }) => {
    const initial = id => ({ id, schemaVersion: 2, revision: 1, name: id === 'one' ? '原模板' : '未保存选择', systemPrompt: '普通办公室场景。', systemPromptAfter: '', summaryPrompt: '总结人物与场景事实。', identification: { categories: [] }, rewriting: { commonPrompt: '', categoryPrompts: {} } });
    const state = window.fixture = {
      docs: new Map(['one', 'two'].map(id => [id, initial(id)])), nextId: 1, requests: [], events: [], failNext: null, holdCatalogs: 0, heldCatalogs: [], heldDefaults: null, skipImport: false,
      defaults: { summaryTemplateId: 'one', rewriteTemplateId: 'one', illustrationPromptTemplateId: 'one', videoPromptTemplateId: 'one' },
    };
    const metadata = doc => ({ id: doc.id, name: doc.name, currentRevision: doc.revision });
    const frame = document.querySelector('iframe');
    // Observe genuine parent events without replacing postMessage, which would change
    // the incumbent sender and make an iframe self-message look like a parent event.
    frame.contentWindow.addEventListener('message', event => {
      if (event.source === window && event.data?.type === 'renovel:workbench:event') state.events.push(event.data);
    });
    window.__RENOVEL_WORKBENCH__ = window.HostWorkbench.createWorkbenchBridge({
      iframe: () => frame,
      requestJson: async (url, init = {}) => {
        const method = init.method || 'GET'; state.requests.push({ url, method });
        if (state.failNext === method + ' ' + url.split('?')[0]) { state.failNext = null; throw Error('Fixture write rejected'); }
        if (url === '/api/global-config') {
          assertRead(method);
          const result = { config: { revision: 1, providerJson: JSON.stringify({ defaults: state.defaults }), credentialRefsJson: '[]' } };
          if (holdDefaults && !state.heldDefaults) return new Promise(resolve => { state.heldDefaults = () => resolve(result); });
          return result;
        }
        if (url === '/api/templates' && method === 'GET') {
          const result = { templates: [...state.docs.values()].map(metadata) };
          if (state.holdCatalogs > 0) { state.holdCatalogs--; return new Promise(resolve => state.heldCatalogs.push(() => resolve(result))); }
          return result;
        }
        if (url === '/api/templates' && method === 'POST') {
          const body = JSON.parse(init.body);
          if (body.content && state.skipImport) return { status: 'skipped', template: metadata(state.docs.get('one')) };
          const id = 'created-' + state.nextId++, doc = { ...(body.document || JSON.parse(body.content)), id, revision: 1 };
          state.docs.set(id, doc); return { status: 'created', template: metadata(doc) };
        }
        const id = decodeURIComponent(url.split('?')[0].split('/')[3] || '');
        if (url.startsWith('/api/templates/') && url.includes('/document')) {
          const existing = state.docs.get(id);
          if (!existing) throw Error('Fixture document missing');
          if (method === 'GET') return { document: structuredClone(existing) };
          if (method === 'PUT') {
            const doc = { ...JSON.parse(init.body).document, id, revision: existing.revision + 1 };
            state.docs.set(id, doc); return { document: structuredClone(doc), template: metadata(doc) };
          }
        }
        if (url.startsWith('/api/templates/') && method === 'DELETE') { state.docs.delete(id); return {}; }
        throw Error('Unexpected request ' + method + ' ' + url);
      },
      authFetch: async () => { throw Error('No provider or external request permitted'); },
    });
    function assertRead(method) { if (method !== 'GET') throw Error('Defaults must not be saved by the test'); }
  }, { holdDefaults });
  const frame = page.frame({ name: 'workbench' });
  await frame.addScriptTag({ content: bridgeSource });
  await frame.addScriptTag({ content: directParentInvoke });
  await frame.locator('.renovel-default-settings summary').click();
  await frame.locator('.renovel-template-default-panel').waitFor();
  if (!holdDefaults) await frame.waitForFunction(() => document.querySelectorAll('[data-template-ready="true"]').length === 4);
  const invoke = (command, args) => frame.evaluate(([command, args]) => window.invokeLegacy(command, args), [command, args]);
  const snapshot = () => frame.evaluate(() => Object.fromEntries(['summary', 'rewrite', 'illustration-prompt', 'video-prompt'].map(role => {
    const select = document.querySelector('.renovel-' + role + '-template');
    return [role, { value: select.value, options: [...select.options].map(option => ({ id: option.value, label: option.textContent, missing: option.dataset.missing === 'true', revision: option.dataset.revision || null })) }];
  })));
  const waitCount = count => frame.waitForFunction(count => [...document.querySelectorAll('.renovel-template-default-panel select')].every(select => [...select.options].filter(option => option.value && option.dataset.missing !== 'true').length === count), count);
  t.after(() => assert.deepEqual(errors, []));
  return { page, frame, invoke, snapshot, waitCount };
}

test('direct legacy parent create/update/import refreshes mounted defaults and preserves unsaved selections', { skip: !chromium }, async t => {
  const f = await fixture(t);
  for (const role of ['summary', 'rewrite', 'illustration-prompt', 'video-prompt']) await f.frame.locator('.renovel-' + role + '-template').selectOption('two');
  const created = await f.invoke('create_prompt_template', { data: { name: '新独立系统模板' } });
  assert.equal(created.success, true);
  await f.waitCount(3);
  assert.ok(Object.values(await f.snapshot()).every(value => value.value === 'two'));
  const updated = await f.invoke('update_prompt_template', { id: 'two', data: { name: '重命名后的模板' } });
  assert.equal(updated.success, true);
  await f.frame.waitForFunction(() => document.querySelector('.renovel-summary-template option:checked').textContent === '重命名后的模板');
  assert.ok(Object.values(await f.snapshot()).every(value => value.options.find(option => option.id === 'two').revision === '2'));
  const filePath = await f.page.evaluate(() => window.__RENOVEL_WORKBENCH__.registerFile('fixture.json', new TextEncoder().encode(JSON.stringify({ schemaVersion: 2, name: '导入的模板', systemPrompt: '正常办公室场景。', identification: { categories: [] }, rewriting: { commonPrompt: '', categoryPrompts: {} } }))));
  assert.equal((await f.invoke('import_prompt_template', { filePath })).success, true);
  await f.waitCount(4);
  assert.ok(Object.values(await f.snapshot()).every(value => value.value === 'two'));
  assert.deepEqual(await f.page.evaluate(() => window.fixture.events.map(event => event.event)), ['template-catalog-changed', 'template-catalog-changed', 'template-catalog-changed']);
});

test('deleted selected templates remain explicit missing bindings during refresh and after route remount', { skip: !chromium }, async t => {
  const f = await fixture(t);
  assert.equal((await f.invoke('delete_prompt_template', { id: 'one' })).success, true);
  await f.waitCount(1);
  for (const value of Object.values(await f.snapshot())) {
    assert.equal(value.value, 'one');
    assert.deepEqual(value.options.find(option => option.id === 'one'), { id: 'one', label: '已删除的模板，请重新选择', missing: true, revision: null });
  }
  await f.frame.evaluate(() => { document.querySelector('.prompt-management').innerHTML = '<h1>提示词模板</h1>'; location.hash = '#/prompt-management-remounted'; });
  await f.frame.waitForFunction(() => document.querySelectorAll('[data-template-ready="true"]').length === 4);
  assert.ok(Object.values(await f.snapshot()).every(value => value.value === 'one' && value.options.some(option => option.id === 'one' && option.missing)));
});

test('late pre-mutation catalog responses cannot overwrite newer templates or the pending refresh', { skip: !chromium }, async t => {
  const f = await fixture(t);
  await f.page.evaluate(() => { window.fixture.holdCatalogs = 1; });
  await f.invoke('create_prompt_template', { data: { name: '第一个新模板' } });
  await f.page.waitForFunction(() => window.fixture.heldCatalogs.length === 1);
  await f.invoke('create_prompt_template', { data: { name: '第二个新模板' } });
  await f.waitCount(4);
  await f.page.evaluate(() => window.fixture.heldCatalogs.shift()());
  await f.frame.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.ok(Object.values(await f.snapshot()).every(value => value.options.filter(option => option.id).length === 4));
});

test('initial defaults resolving after a catalog mutation use the latest catalog without duplicate options', { skip: !chromium }, async t => {
  const f = await fixture(t, { holdDefaults: true });
  await f.page.waitForFunction(() => window.fixture.heldDefaults !== null);
  await f.invoke('create_prompt_template', { data: { name: '首次加载期间新建' } });
  await f.page.waitForFunction(() => window.fixture.requests.filter(row => row.url === '/api/templates' && row.method === 'GET').length === 2);
  await f.page.evaluate(() => window.fixture.heldDefaults());
  await f.waitCount(3);
  assert.ok(Object.values(await f.snapshot()).every(value => value.value === 'one'));
});

test('a selection changed during a pending refresh is preserved when an older read finishes first', { skip: !chromium }, async t => {
  const f = await fixture(t);
  await f.page.evaluate(() => { window.fixture.holdCatalogs = 2; });
  await f.invoke('create_prompt_template', { data: { name: '挂起请求一' } });
  await f.page.waitForFunction(() => window.fixture.heldCatalogs.length === 1);
  await f.invoke('create_prompt_template', { data: { name: '挂起请求二' } });
  await f.page.waitForFunction(() => window.fixture.heldCatalogs.length === 2);
  for (const role of ['summary', 'rewrite', 'illustration-prompt', 'video-prompt']) await f.frame.locator('.renovel-' + role + '-template').selectOption('two');
  await f.page.evaluate(() => window.fixture.heldCatalogs.shift()());
  await f.frame.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.ok(Object.values(await f.snapshot()).every(value => value.value === 'two' && value.options.filter(option => option.id).length === 2));
  await f.page.evaluate(() => window.fixture.heldCatalogs.shift()());
  await f.waitCount(4);
  assert.ok(Object.values(await f.snapshot()).every(value => value.value === 'two'));
  assert.equal(await f.page.evaluate(() => window.fixture.requests.filter(row => row.url === '/api/templates' && row.method === 'GET').length), 3);
});

test('the normal iframe invoke path gets the same single host success event and ignores non-parent messages', { skip: !chromium }, async t => {
  const f = await fixture(t);
  await f.frame.evaluate(() => window.postMessage({ type: 'renovel:workbench:event', event: 'template-catalog-changed' }, '*'));
  await f.frame.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert.equal(await f.page.evaluate(() => window.fixture.requests.filter(row => row.url === '/api/templates' && row.method === 'GET').length), 1);
  const response = await f.frame.evaluate(() => window.__RENOVEL_WORKBENCH_IPC__.invoke('create_prompt_template', { data: { name: '普通桥接路径' } }));
  assert.equal(response.success, true);
  await f.waitCount(3);
  assert.equal(await f.page.evaluate(() => window.fixture.events.filter(event => event.event === 'template-catalog-changed').length), 1);
});

test('failed and skipped mutations do not emit success invalidation or discard existing selections', { skip: !chromium }, async t => {
  const f = await fixture(t);
  const before = await f.snapshot();
  const filePath = await f.page.evaluate(() => window.__RENOVEL_WORKBENCH__.registerFile('fixture.json', new TextEncoder().encode(JSON.stringify({ schemaVersion: 2, name: '导入的模板' }))));
  for (const [command, args, fail] of [
    ['create_prompt_template', { data: { name: '失败的新建' } }, 'POST /api/templates'],
    ['update_prompt_template', { id: 'one', data: { name: '失败的更新' } }, 'PUT /api/templates/one/document'],
    ['delete_prompt_template', { id: 'one' }, 'DELETE /api/templates/one'],
    ['import_prompt_template', { filePath }, 'POST /api/templates'],
  ]) {
    await f.page.evaluate(fail => { window.fixture.failNext = fail; }, fail);
    assert.equal((await f.invoke(command, args)).success, false);
  }
  await f.page.evaluate(() => { window.fixture.skipImport = true; });
  assert.equal((await f.invoke('import_prompt_template', { filePath })).success, false);
  assert.deepEqual(await f.snapshot(), before);
  assert.deepEqual(await f.page.evaluate(() => window.fixture.events), []);
  assert.equal(await f.page.evaluate(() => window.fixture.requests.filter(row => row.url === '/api/templates' && row.method === 'GET').length), 1);
});
