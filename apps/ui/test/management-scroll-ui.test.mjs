import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import test from 'node:test';

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || 'playwright')); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }
const sizes = [[768,1024],[960,640],[1024,768],[1280,800],[1440,900],[1916,880],[320,740],[390,844],[402,874],[440,956],[844,390],[320,280]];

async function fixture(t, route = 'prompt-management') {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage();
  await page.route('http://management.test/**', async request => {
    const path = new URL(request.request().url()).pathname;
    if (path === '/') return request.fulfill({ contentType: 'text/html', body: `<html><body style="margin:0"><iframe name="workbench" style="border:0;width:100vw;height:100dvh" src="/workbench/index.html#/${route}"></iframe></body></html>` });
    const contentType = path.endsWith('.css') ? 'text/css' : path.endsWith('.js') ? 'text/javascript' : 'text/html';
    try { await request.fulfill({ contentType, body: await readFile(new URL('../public' + path, import.meta.url)) }); }
    catch { await request.fulfill({ status: 404, body: '' }); }
  });
  await page.addInitScript(() => {
    if (window.parent !== window) return;
    const categories = Array.from({ length: 21 }, (_, i) => ({ id: 'scene_' + i, name: '场景分类 ' + (i + 1), conditions: '办公室与日常生活。' }));
    const templates = Array.from({ length: 16 }, (_, i) => ({ id: 'template-' + i, name: '布局验证模板 ' + (i + 1), revision: 1, breakthroughTemplate: '中性的系统提示词。', breakthroughTemplateAfter: '结尾说明。', identifyTemplate: JSON.stringify({ categories }), rewriteTemplate: JSON.stringify({ commonPrompt: '保持叙事连贯。', categoryPrompts: Object.fromEntries(categories.map(c => [c.id, '场景规则。'])) }) }));
    const models = Array.from({ length: 19 }, (_, index) => ({
      id: index === 0 ? 'model-one' : `model-${index}`,
      name: index === 0
        ? '一个很长的中文模型名称用于桌面布局验证与可读性检查'
        : index % 2 === 0
          ? `桌面宽屏长名称模型 ${index + 1} / Custom OpenAI Compatible`
          : `model-${index + 1}-with-a-long-provider-specific-name`,
      provider: index % 3 === 0 ? 'custom' : 'openai',
      model: `test-model-${index + 1}`,
      baseUrl: 'http://localhost/v1',
      temperature: .5,
      maxTokens: 4096,
      timeout: 60,
    }));
    window.fixture = { templates, mutations: [], defaults: { summaryTemplateId: 'template-0', rewriteTemplateId: 'template-0' } };
    window.__RENOVEL_WORKBENCH__ = { invoke: async (command, args = {}) => {
      let data = {};
      if (command === 'list_prompt_templates') data = { templates };
      if (command === 'get_prompt_template') data = { template: templates.find(t => t.id === args.id) };
      if (command === 'list_ai_models') data = { models };
      if (command === 'get_config') data = { config: { ai: { defaultModelId: 'model-one' }, general: {} } };
      if (command === 'get_global_defaults') data = window.fixture.defaults;
      if (command === 'save_global_defaults') { window.fixture.mutations.push(command); Object.assign(window.fixture.defaults, args.defaults); data = window.fixture.defaults; }
      if (command === 'update_prompt_template') { window.fixture.mutations.push(command); const template = templates.find(t => t.id === args.id); Object.assign(template, args.data); data = { template }; }
      return { success: true, data };
    } };
  });
  await page.goto('http://management.test/');
  const frame = page.frame({ name: 'workbench' });
  await frame.locator('.renovel-default-settings summary').waitFor();
  if (route === 'prompt-management') await frame.locator('.tpl-item').first().click();
  return { page, frame };
}

async function reachable(locator, context) {
  await locator.scrollIntoViewIfNeeded();
  const result = await locator.evaluate(el => {
    const r = el.getBoundingClientRect();
    const x = r.left + r.width / 2, y = Math.max(0, r.top) + Math.min(r.height, innerHeight - Math.max(0, r.top)) / 2;
    const hit = document.elementFromPoint(x, y);
    return { width: r.width, height: r.height, left: r.left, right: r.right, viewport: innerWidth, hit: el === hit || el.contains(hit) };
  });
  assert.ok(result.width > 40 && result.height > 20 && result.hit, `${context}: reachable ${JSON.stringify(result)}`);
  assert.ok(result.left >= -1 && result.right <= result.viewport + 1, `${context}: horizontal bounds`);
  return result;
}

test('production prompt page scrolls to the last rule with defaults open or closed at every viewport', { skip: !chromium }, async t => {
  const { page, frame } = await fixture(t);
  for (const [width, height] of sizes) {
    t.diagnostic(`prompt viewport ${width}x${height}`);
    await page.setViewportSize({ width, height });
    for (const expanded of [false, true]) {
      const summary = frame.locator('.renovel-default-settings summary');
      if (await summary.evaluate(e => e.parentElement.open) !== expanded) await summary.click();
      if (expanded) await reachable(frame.locator('.renovel-default-save'), `${width} defaults`);
      await frame.locator('.arco-tabs-tab').filter({ hasText: '改写规则' }).click();
      const first = await reachable(frame.locator('.rewrite-section > textarea'), `${width} common rule`);
      assert.ok(first.height >= 220, 'editor must not shrink into the fixed-height remainder');
      await reachable(frame.locator('.scenario-item textarea').last(), `${width} last rule`);
      assert.equal(await frame.locator('.scenario-item').count(), 21);
      await reachable(frame.getByRole('button', { name: '保存全部', exact: true }), `${width} save`);
      await frame.locator('.arco-tabs-tab').filter({ hasText: '系统提示' }).click();
      await frame.locator('.prompt-part-select').selectOption('after');
      await reachable(frame.locator('.prompt-breakthrough-editor textarea'), `${width} system after`);
      await frame.locator('.arco-tabs-tab').filter({ hasText: '场景识别' }).click();
      const lastCategory = frame.locator('.category-item').last();
      if (!await lastCategory.evaluate(e => e.classList.contains('expanded'))) await lastCategory.locator('.item-header').click();
      await reachable(frame.locator('.category-item .field-textarea').last(), `${width} category conditions`);
      assert.equal(await frame.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
    }
  }
});

test('defaults toggle preserves unsaved choices and prompt edits without issuing writes', { skip: !chromium }, async t => {
  const { page, frame } = await fixture(t);
  const summary = frame.locator('.renovel-default-settings summary');
  await summary.click();
  await frame.locator('.renovel-summary-template').selectOption('template-1');
  await summary.click();
  await summary.click();
  assert.equal(await frame.locator('.renovel-summary-template').inputValue(), 'template-1');
  assert.deepEqual(await page.evaluate(() => window.fixture.mutations), []);
  await frame.locator('.renovel-default-save').click();
  await frame.getByText('默认模板已保存', { exact: true }).waitFor();
  assert.equal(await page.evaluate(() => window.fixture.mutations.length), 1);
});

test('model defaults and details plus prompt creation dialog remain reachable in compact windows', { skip: !chromium }, async t => {
  const { page, frame } = await fixture(t, 'model-management');
  await frame.locator('.renovel-default-settings summary').click();
  for (const [width, height] of sizes) {
    await page.setViewportSize({ width, height });
    await reachable(frame.locator('.renovel-default-save'), `${width} model defaults`);
    await reachable(frame.locator('.model-item').first(), `${width} model row`);
    await reachable(frame.locator('.detail-content .info-item').last(), `${width} model detail`);
  }
  await frame.locator('a[href="#/prompt-management"]').click();
  for (const [width, height] of [[320,280],[844,390],[960,640]]) {
    await page.setViewportSize({ width, height });
    await frame.getByRole('button', { name: '新建模板', exact: true }).first().click();
    const bounds = await frame.locator('.mgmt-dialog .arco-modal:visible').evaluate(el => ({ height: el.getBoundingClientRect().height, limit: innerHeight - 16, footerBottom: el.querySelector('.arco-modal-footer').getBoundingClientRect().bottom, viewport: innerHeight }));
    assert.ok(bounds.height <= bounds.limit + 1 && bounds.footerBottom <= bounds.viewport, `${width}: dialog and actions fit the viewport: ${JSON.stringify(bounds)}`);
    await reachable(frame.locator('.mgmt-dialog .arco-input-wrapper'), `${width} dialog input`);
    await reachable(frame.getByRole('button', { name: '立即创建', exact: true }), `${width} dialog action`);
    await frame.getByRole('button', { name: '取消', exact: true }).click();
  }
});

test('desktop model rows keep long names readable beside persistent actions', { skip: !chromium }, async t => {
  const { page, frame } = await fixture(t, 'model-management');
  for (const [width, height] of [[960,640],[1024,768],[1280,800],[1440,900],[1920,1200],[2560,1440],[3440,1440]]) {
    await page.setViewportSize({ width, height });
    const row = frame.locator('.model-item').first();
    const metrics = await row.evaluate(el => {
      const name = el.querySelector('.name');
      const meta = el.querySelector('.item-meta');
      const actions = el.querySelector('.item-actions');
      const rowRect = el.getBoundingClientRect();
      const nameRect = name?.getBoundingClientRect();
      const metaRect = meta?.getBoundingClientRect();
      const actionsRect = actions?.getBoundingClientRect();
      return {
        rowWidth: rowRect.width,
        rowHeight: rowRect.height,
        nameWidth: nameRect?.width ?? 0,
        nameHeight: nameRect?.height ?? 0,
        metaRight: metaRect?.right ?? 0,
        actionsLeft: actionsRect?.left ?? 0,
        actionsWidth: actionsRect?.width ?? 0,
      };
    });
    assert.ok(metrics.nameWidth >= 70, `${width}: model name column is readable: ${JSON.stringify(metrics)}`);
    assert.ok(metrics.nameHeight >= 24, `${width}: long model name wraps instead of collapsing: ${JSON.stringify(metrics)}`);
    assert.ok(metrics.actionsWidth >= 56, `${width}: model actions remain visible: ${JSON.stringify(metrics)}`);
    assert.ok(metrics.metaRight <= metrics.actionsLeft + 1, `${width}: model text and actions do not overlap: ${JSON.stringify(metrics)}`);
    assert.ok(metrics.rowHeight >= 72, `${width}: model row has enough vertical room: ${JSON.stringify(metrics)}`);
    await reachable(row, `${width} first model row`);
    await reachable(frame.locator('.model-item').last(), `${width} last model row`);
    assert.equal(await frame.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
  }
});

test('management transfer controls share the shell edges on Web and Windows layouts', { skip: !chromium }, async t => {
  for (const route of ['model-management', 'prompt-management']) {
    const { page, frame } = await fixture(t, route);
    await frame.locator('.renovel-transfer-panel').waitFor();
    for (const [width, height] of [[960, 640], [1280, 800], [1440, 900], [2560, 1440], [390, 844], [844, 390]]) {
      await page.setViewportSize({ width, height });
      const metrics = await frame.evaluate(() => {
        const root = document.querySelector('.model-management, .prompt-management');
        // ManagementPageShell owns the measure and renders the page component
        // inside its default slot, so the shell is the page's closest parent.
        // Keep the descendant fallback for older cached workbench shells.
        const host = root?.closest('.mgmt-inner') || root?.querySelector('.mgmt-inner');
        const header = host?.querySelector(':scope > .mgmt-header');
        const transfer = host?.querySelector(':scope > .renovel-transfer-panel');
        const defaults = host?.querySelector(':scope > .renovel-default-settings');
        const rect = (element) => {
          const value = element?.getBoundingClientRect();
          return value ? { left: value.left, right: value.right, width: value.width } : null;
        };
        return { header: rect(header), transfer: rect(transfer), defaults: rect(defaults) };
      });
      assert.ok(metrics.header && metrics.transfer && metrics.defaults, `${route} ${width}: management controls mounted`);
      for (const [name, value] of [['transfer', metrics.transfer], ['defaults', metrics.defaults]]) {
        assert.ok(Math.abs(value.left - metrics.header.left) <= 1, `${route} ${width}: ${name} left edge aligns: ${JSON.stringify(metrics)}`);
        assert.ok(Math.abs(value.right - metrics.header.right) <= 1, `${route} ${width}: ${name} right edge aligns: ${JSON.stringify(metrics)}`);
      }
      assert.equal(await frame.evaluate(() => document.documentElement.scrollWidth > innerWidth), false, `${route} ${width}: no horizontal overflow`);
    }
  }
});
