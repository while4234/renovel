import assert from 'node:assert/strict';
import { readFile, mkdir } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import test from 'node:test';
import { build, transform } from 'esbuild';
import vm from 'node:vm';

const root = fileURLToPath(new URL('../../..', import.meta.url));
const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || 'playwright')); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }

test('Web session expiry ignores stale responses after re-login and never gates native requests', async () => {
  const source = await readFile(path.join(root, 'apps/ui/src/App.tsx'), 'utf8');
  const body = source.slice(source.indexOf('let csrfToken:'), source.indexOf('function readTheme'));
  const { code } = await transform(body, { loader: 'ts' });
  let resolve, native = false;
  const events = [];
  const context = vm.createContext({ Headers, ArrayBuffer, Event,
    window: { dispatchEvent: event => events.push(event.type) },
    isNativeRuntime: () => native,
    appFetch: () => new Promise(done => { resolve = done; }),
  });
  vm.runInContext(code, context);
  vm.runInContext('setCsrfToken("old"); pending = authFetch("/api/models")', context);
  vm.runInContext('setCsrfToken("new")', context);
  resolve(new Response('{}', { status: 401 })); await context.pending;
  assert.deepEqual(events, []);
  vm.runInContext('pending = authFetch("/api/models")', context);
  resolve(new Response('{}', { status: 401 })); await context.pending;
  assert.deepEqual(events, ['renovel-session-expired']);
  assert.equal(context.window.__RENOVEL_CSRF_TOKEN__, null);
  native = true;
  vm.runInContext('pending = authFetch("/api/models")', context);
  resolve(new Response('{}', { status: 401 })); await context.pending;
  assert.equal(events.length, 1);
});

let assets;
async function fixture(t, hash = '') {
  assets ??= build({ absWorkingDir: root, entryPoints: ['apps/ui/src/main.tsx'], bundle: true, format: 'esm', outdir: 'fixture', write: false });
  const output = (await assets).outputFiles;
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  page.setDefaultTimeout(10_000);
  const diagnostics = [];
  page.on('pageerror', error => diagnostics.push(error.message));
  page.on('requestfailed', request => diagnostics.push(request.url() + ': ' + request.failure()?.errorText));
  let authorized = true;
  const mutations = [];
  await page.route('**/*', async route => {
    const url = new URL(route.request().url()), pathname = url.pathname;
    if (url.origin !== 'http://parity.test') return route.fulfill({ status: 204 });
    if (pathname.startsWith('/api/')) {
      if (pathname === '/api/auth/status') return route.fulfill({ json: { initialized: true, authenticated: authorized, csrfToken: authorized ? 'fixture-csrf' : null } });
      if (pathname === '/api/auth/session') { authorized = true; return route.fulfill({ json: { initialized: true, authenticated: true, csrfToken: 'renewed-fixture-csrf' } }); }
      if (!authorized) return route.fulfill({ status: 401, json: { error: 'authenticated session required' } });
      if (route.request().method() !== 'GET') mutations.push(pathname);
      const json = pathname === '/api/models' ? { models: [] } : pathname === '/api/templates' ? { templates: [] }
        : pathname === '/api/projects' ? { projects: [] }
        : pathname === '/api/global-config' ? { config: { revision: 1, providerJson: '{}', credentialRefsJson: '[]' } } : {};
      return route.fulfill({ json });
    }
    if (pathname === '/') return route.fulfill({ contentType: 'text/html', body: '<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><link rel="stylesheet" href="/entry.css"></head><body><div id="root"></div><script type="module" src="/entry.js"></script></body></html>' });
    if (pathname.startsWith('/entry.')) return route.fulfill({ contentType: pathname.endsWith('.js') ? 'text/javascript' : 'text/css', body: Buffer.from(output.find(file => file.path.endsWith(path.extname(pathname))).contents) });
    try { return await route.fulfill({ contentType: pathname.endsWith('.js') ? 'text/javascript' : pathname.endsWith('.css') ? 'text/css' : 'text/html', body: await readFile(path.join(root, 'apps/ui/public', pathname)) }); }
    catch { return route.fulfill({ status: 404 }); }
  });
  try { await page.goto('http://parity.test/' + hash, { waitUntil: 'domcontentloaded' }); }
  catch (error) { t.diagnostic(JSON.stringify(diagnostics)); throw error; }
  await page.locator('iframe').waitFor();
  const frame = page.frames().find(value => value !== page.mainFrame());
  try { await frame.locator('.menu-items').waitFor(); }
  catch (error) { t.diagnostic(JSON.stringify({ diagnostics, url: frame.url(), text: (await frame.locator('body').innerText()).slice(0, 1200) })); throw error; }
  return { page, frame, mutations, expire: () => { authorized = false; } };
}

test('Web config actions and server-managed settings work at desktop and mobile sizes', { skip: !chromium }, async t => {
  const { page, frame } = await fixture(t);
  await frame.locator('a[href="#/model-management"]').click();
  await frame.getByRole('button', { name: '导入配置', exact: true }).waitFor();
  for (const [width, height] of [[1440,900],[390,844],[320,740],[844,390]]) {
    await page.setViewportSize({ width, height });
    for (const name of ['导入配置', '导出配置']) {
      const button = frame.getByRole('button', { name, exact: true });
      await button.scrollIntoViewIfNeeded();
      const bounds = await button.boundingBox();
      assert.ok(bounds && bounds.width > 30 && bounds.x >= 0 && bounds.x + bounds.width <= width + 1, name);
    }
  }
  await frame.getByText('设置', { exact: true }).first().click();
  await frame.getByRole('heading', { name: '应用设置', exact: true }).waitFor();
  assert.equal(await frame.locator('.renovel-app-update').count(), 0);
  assert.match(await frame.locator('.renovel-settings-center').innerText(), /网页由服务端统一更新/);
  if (process.env.RENOVEL_WEB_EVIDENCE_DIR) await mkdir(process.env.RENOVEL_WEB_EVIDENCE_DIR, { recursive: true });
  for (const [width, height] of [[768,1024],[960,640],[1024,768],[1280,800],[1440,900],[320,740],[390,844],[402,874],[440,956],[844,390],[320,280]]) {
    await page.setViewportSize({ width, height });
    await frame.waitForFunction(() => { const rect = document.querySelector('.renovel-settings-center').getBoundingClientRect(); return rect.width > 0 && rect.height > 0 && rect.bottom <= innerHeight + 1 && rect.right <= innerWidth + 1; });
    if (process.env.RENOVEL_WEB_EVIDENCE_DIR) {
      await page.screenshot({ path: path.join(process.env.RENOVEL_WEB_EVIDENCE_DIR, `web-settings-${width}x${height}.png`) });
    }
  }
});

test('Web settings deep link mounts the workbench and settings together', { skip: !chromium }, async t => {
  const { frame } = await fixture(t, '#/settings');
  await frame.getByRole('heading', { name: '应用设置', exact: true }).waitFor();
  assert.equal(await frame.locator('.renovel-app-update').count(), 0);
});

test('Web re-login keeps the mounted workbench and unsaved configuration fields', { skip: !chromium }, async t => {
  const { page, frame, expire } = await fixture(t);
  await frame.locator('a[href="#/model-management"]').click();
  await frame.getByRole('button', { name: '接入新模型', exact: true }).first().click();
  const field = frame.locator('.ri-model-editor input').first();
  await field.fill('未保存的模型配置');
  const initialFrame = frame;
  expire();
  await page.evaluate(() => window.__RENOVEL_WORKBENCH__.invoke('get_global_defaults'));
  await page.getByRole('heading', { name: '登录远端工作台' }).waitFor();
  assert.match(await page.locator('.auth-shell').innerText(), /当前填写的配置已保留/);
  await page.getByLabel('管理口令').fill('fixture-password');
  await page.getByRole('button', { name: '登录', exact: true }).click();
  await page.locator('.auth-shell').waitFor({ state: 'hidden' });
  assert.equal(frame, initialFrame);
  assert.equal(await field.inputValue(), '未保存的模型配置');
});


test('Web task observer follows routes, keeps all skin modes readable and releases polling on leave', { skip: !chromium }, async t => {
  const compiled = await build({ absWorkingDir: root, stdin: { resolveDir: root, contents: `
    export { installWebTaskStatus } from './apps/ui/src/web-task-status';
    export { applySelection, installSkinStyles, createBuiltinSkin, createSemanticTokens } from './packages/skin/src/index';
  ` }, bundle: true, format: 'iife', globalName: 'WebTaskStatus', write: false });
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_EXECUTABLE ? { executablePath: process.env.RENOVEL_PLAYWRIGHT_EXECUTABLE } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } });
  await page.route('http://observer.test/**', route => route.fulfill({ contentType: 'text/html', body: route.request().url().endsWith('/frame') ? '<html><head></head><body><div id="route"></div></body></html>' : '<html><body><iframe src="/frame" style="width:100%;height:800px"></iframe></body></html>' }));
  await page.goto('http://observer.test/');
  await page.addScriptTag({ content: compiled.outputFiles[0].text });
  await page.evaluate(() => {
    window.observerReads = 0;
    window.observerFailure = false;
    window.stopObserver = WebTaskStatus.installWebTaskStatus(document.querySelector('iframe'), async () => {
      window.observerReads++;
      if (window.observerFailure) throw new Error('fixture unavailable');
      return { projectId: 'neutral', runStatus: 'running', chapters: [{ id: 'one', summaryStatus: 'succeeded', identificationStatus: 'succeeded', rewriteStatus: 'pending', rewriteScenes: { total: 3, succeeded: 1, running: 0, pending: 0, failed: 2 } }], tasks: [0, 2].map(sceneIndex => ({ chapterId: 'one', chapterTitle: '第一章', stage: 4, status: 'error', kind: 'scene', windowId: `scene-${sceneIndex}`, sceneIndex, sceneCount: 3, message: 'provider fixture failure' })) };
    });
  });
  const frame = page.frames()[1];
  await frame.evaluate(() => {
    history.pushState({}, '', '#/progress/neutral');
    document.getElementById('route').innerHTML = '<div class="workspace-main"><header>项目</header><div class="workspace-content"></div></div>';
  });
  await frame.getByText(/provider fixture failure/).first().waitFor();
  assert.match(await frame.locator('.renovel-web-task-status').innerText(), /总结 1.*识别 1.*改写 0/);
  assert.match(await frame.locator('.renovel-web-task-status').innerText(), /任务仍在运行，等待下一批模型请求/);
  await frame.locator('.renovel-web-task-status summary').click();
  assert.match(await frame.locator('.renovel-web-task-status summary').innerText(), /1 章，2 个改写场景/);
  assert.match(await frame.locator('[data-task-failures]').innerText(), /场景已成功 1\/3，失败 2/);
  assert.match(await frame.locator('[data-task-failures]').innerText(), /场景 3：provider fixture failure/);
  await page.evaluate(() => {
    const target = document.querySelector('iframe').contentWindow;
    target.postMessage({ type: 'renovel:workbench:event', event: 'pipeline-progress', payload: {
      projectId: 'neutral', activeTaskLogs: [{ stage: 4, operation: 'rewrite', chapterId: 'one', chapterTitle: '第一章', taskId: 'scene-1', status: 'running', label: 'AI改写：第一章 场景改写2' }],
    } }, location.origin);
  });
  await frame.getByText(/场景 2 · 进行中/).waitFor();
  await page.evaluate(() => {
    const target = document.querySelector('iframe').contentWindow;
    target.postMessage({ type: 'renovel:workbench:event', event: 'web-command-state', payload: { projectId: 'neutral', key: 'retry-one', pending: true, message: '正在提交重试请求' } }, location.origin);
  });
  await frame.getByRole('status').getByText('正在提交重试请求').waitFor();
  await page.evaluate(() => { window.observerFailure = true; window.dispatchEvent(new Event('focus')); });
  await frame.locator('[data-connection-error]').waitFor();
  assert.match(await frame.locator('[data-task-failures]').innerText(), /provider fixture failure/, 'a failed status read does not clear confirmed task failures');
  for (const [mode, tone] of [['light', 'light'], ['dark', 'dark'], ['system', 'light'], ['system', 'dark'], ['custom', 'light'], ['custom', 'dark'], ['light', 'light']]) {
    await page.emulateMedia({ colorScheme: tone });
    const surfaces = await page.evaluate(({ mode, tone }) => {
      const doc = document.querySelector('iframe').contentDocument;
      const skin = WebTaskStatus.createBuiltinSkin(tone);
      if (mode === 'custom') skin.tokens = WebTaskStatus.createSemanticTokens({ r: 50, g: 130, b: 180 }, { r: 120, g: 150, b: 170 }, tone);
      WebTaskStatus.installSkinStyles(doc, true);
      WebTaskStatus.applySelection(doc, { schemaVersion: 1, mode, customSkinId: mode === 'custom' ? skin.id : null, updatedAt: 1 }, mode === 'custom' ? skin : null);
      const ctx = doc.createElement('canvas').getContext('2d');
      const rgba = color => {
        ctx.clearRect(0, 0, 1, 1); ctx.fillStyle = color; ctx.fillRect(0, 0, 1, 1);
        return [...ctx.getImageData(0, 0, 1, 1).data];
      };
      const luminance = rgb => rgb.slice(0, 3).map(n => n / 255).map(n => n <= 0.04045 ? n / 12.92 : ((n + 0.055) / 1.055) ** 2.4).reduce((sum, n, i) => sum + n * [0.2126, 0.7152, 0.0722][i], 0);
      const contrast = (text, background) => (Math.max(luminance(text), luminance(background)) + 0.05) / (Math.min(luminance(text), luminance(background)) + 0.05);
      return ['.renovel-web-task-status', '.renovel-web-task-status summary', '[data-connection-error]', '[data-command-state]', '[role="status"]'].map(selector => {
        const node = doc.querySelector(selector), style = doc.defaultView.getComputedStyle(node);
        const surface = node.closest('.renovel-web-task-status') ?? node;
        const surfaceStyle = doc.defaultView.getComputedStyle(surface), background = rgba(surfaceStyle.backgroundColor), text = rgba(style.color);
        const alpha = background[3] / 255;
        return { selector, alpha, blur: surfaceStyle.backdropFilter, contrast: Math.min(...[0, 255].map(wallpaper => contrast(text, background.slice(0, 3).map(n => n * alpha + wallpaper * (1 - alpha))))) };
      });
    }, { mode, tone });
    for (const surface of surfaces) {
      assert.ok(surface.contrast >= 4.5, `${mode}/${tone} ${surface.selector} contrast ${surface.contrast.toFixed(2)} must be >= 4.5 against both bright and dark wallpaper`);
      if (mode === 'custom') {
        assert.ok(surface.alpha > 0 && surface.alpha < 1, 'custom skin keeps a translucent surface');
        assert.match(surface.blur, /blur\(/);
      } else {
        assert.equal(surface.alpha, 1, 'day/night surfaces remain opaque after switching from glass');
        assert.equal(surface.blur, 'none');
      }
    }
  }
  await page.evaluate(() => document.querySelector('iframe').contentWindow.postMessage({ type: 'renovel:workbench:event', event: 'web-rewrite-reset', payload: { projectId: 'neutral', chapterIds: ['one'] } }, location.origin));
  await frame.locator('[data-task-failures]').waitFor({ state: 'detached' });
  assert.doesNotMatch(await frame.locator('.renovel-web-task-status').innerText(), /provider fixture failure/, 'an accepted retry clears old errors even if the next poll fails');
  await frame.evaluate(() => { history.pushState({}, '', '#/model-management'); document.getElementById('route').innerHTML = '<div>模型配置</div>'; });
  await frame.locator('.renovel-web-task-status').waitFor({ state: 'detached' });
  const reads = await page.evaluate(() => window.observerReads);
  await page.waitForTimeout(2200);
  assert.equal(await page.evaluate(() => window.observerReads), reads);
  await page.evaluate(() => window.stopObserver());
});
