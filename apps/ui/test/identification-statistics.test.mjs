import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import vm from "node:vm";
import { build } from "esbuild";
import { identificationStatistics } from "../public/workbench/identification-statistics.js";

let bridgeModule;
async function categoryBridge({ native = false, localCategories = [], failTemplate = false, chapter } = {}) {
  bridgeModule ??= build({ entryPoints: [fileURLToPath(new URL('../src/workbench-bridge.ts', import.meta.url))], bundle: true, format: 'esm', platform: 'node', write: false })
    .then(output => import(`data:text/javascript;base64,${Buffer.from(output.outputFiles[0].text).toString('base64')}`));
  const { createWorkbenchBridge } = await bridgeModule;
  const calls = [];
  const state = { name: '人物对话', summaryTemplateId: 'summary' };
  const bridge = createWorkbenchBridge({
    requestJson: async (url, init = {}) => {
      calls.push(url);
      assert.ok(!init.method || init.method === 'GET', 'label resolution must never mutate settings or restart tasks');
      if (chapter && (url.endsWith(`/workspace?chapterId=${chapter.id}`) || url.endsWith('/workspace?view=index'))) {
        return { snapshot: {}, source: { hash: 'source-v1' }, split: { revision: 1 }, chapters: [chapter] };
      }
      if (url.endsWith(native ? '/workspace?summaryOnly=true' : '/workspace?view=index')) return { snapshot: { templateId: 'rewrite', configJson: JSON.stringify({ summaryTemplateId: 'old-summary' }) }, chapters: [{ sceneCategoryCounts: [{ categoryId: 'cat_dialogue', count: 118 }, { categoryId: 'cat_unknown', count: 1 }] }] };
      if (url.endsWith('/settings')) return { settings: { baseJson: JSON.stringify({ summaryTemplateId: state.summaryTemplateId, rewriteTemplateId: 'rewrite' }), strategyJson: JSON.stringify({ summaryTemplateDocument: { name: '项目识别副本', identification: { categories: localCategories } }, rewriteTemplateDocument: { identification: { categories: [{ id: 'cat_dialogue', name: '错误的改写分类' }] } } }) } };
      if (url === `/api/templates/${state.summaryTemplateId}/document`) {
        if (failTemplate) throw new Error('分类模板暂时不可用');
        return { document: { identification: { categories: [{ id: 'cat_dialogue', name: state.name }] } } };
      }
      throw new Error(`Unexpected request ${url}`);
    },
    authFetch: async () => { throw new Error('No binary request expected'); },
    iframe: () => null,
  });
  return { bridge, calls, state };
}

test('Web statistics resolve empty project catalogues from the bound summary template on each open', async () => {
  const { bridge, calls, state } = await categoryBridge();
  const source = await readFile(new URL('../public/workbench/assets/Progress-DLX7DR-T.js', import.meta.url), 'utf8');
  const body = source.slice(source.indexOf('function Lr('), source.indexOf('function ut('));
  const context = vm.createContext({ console, K: value => ({ value }), S: get => ({ get value() { return get(); } }), Z: (command, args) => bridge.invoke(command, args) });
  vm.runInContext(body + ';globalThis.loader=Lr("fixture")', context);
  for (const name of ['人物对话', '更新后的分类']) {
    state.name = name;
    state.summaryTemplateId = name === '人物对话' ? 'summary' : 'new-summary';
    await context.loader.loadCategoryConfig();
    assert.deepEqual(identificationStatistics([{ needsRewrite: true, sceneCategoryCounts: [{ categoryId: 'cat_dialogue', count: 118 }] }], context.loader.getCategoryName), { total: 118, categories: { [name]: 118 } });
    assert.deepEqual(identificationStatistics([{ needsRewrite: true, sceneCategoryCounts: [{ categoryId: 'cat_dialogue', count: 118 }, { categoryId: 'cat_unknown', count: 1 }] }], context.loader.getCategoryName), { total: 119, categories: { [name]: 118, 未匹配分类: 1 } });
  }
  assert.equal(calls.filter(url => url.endsWith('/settings')).length, 2);
  assert.ok(calls.includes('/api/templates/new-summary/document'));
  assert.ok(calls.every(url => !url.includes('summaryOnly') && !url.includes('old-summary') && !url.includes('/rewrite/')));
});

test('Web statistics preserve project-local category names and both command aliases', async () => {
  const { bridge, calls } = await categoryBridge({ localCategories: [{ id: 'cat_dialogue', name: '项目自定义分类' }] });
  for (const command of ['get_category_config', 'get_project_category_config']) {
    const response = await bridge.invoke(command, { projectId: 'fixture' });
    assert.equal(response.success, true);
    assert.equal(response.data.categories[0].name, '项目自定义分类');
  }
  assert.ok(calls.every(url => !url.startsWith('/api/templates/')));
});

test('Web classification failures remain errors rather than fabricated labels', async () => {
  const { bridge } = await categoryBridge({ failTemplate: true });
  const response = await bridge.invoke('get_category_config', { projectId: 'fixture' });
  assert.equal(response.success, false);
  assert.match(response.error.message, /分类模板暂时不可用/);
});

test('native classification retains the existing project-document behavior', async () => {
  const previousWindow = globalThis.window;
  globalThis.window = { __TAURI_INTERNALS__: {} };
  try {
    const { bridge, calls } = await categoryBridge({ native: true });
    const response = await bridge.invoke('get_category_config', { projectId: 'fixture' });
    assert.equal(response.success, true);
    assert.deepEqual(response.data.categories, []);
    assert.ok(calls.some(url => url.endsWith('/workspace?summaryOnly=true')));
    assert.ok(calls.every(url => !url.startsWith('/api/templates/')));
  } finally {
    globalThis.window = previousWindow;
  }
});

function completedChapter() {
  return {
    id: 'chapter-2', text: '原文内容', needsRewrite: true,
    currentRewrite: { id: 'rewrite-1', resultHash: 'result-v1', text: '已完成的改写内容', status: 'succeeded' },
    summary: { summaryStatus: 'succeeded', identificationStatus: 'succeeded' },
    rewriteReason: {
      categoryMap: { cat_history: '历史分类名称' },
      scenes: [
        { source: { categoryId: 'cat_dialogue', evidence: '原文证据' }, categoryName: 'cat_dialogue', startByte: 0, endByte: 6 },
        { category_id: 'cat_unknown', category_name: 'cat_unknown' },
        { categoryId: 'cat_history' },
        { categoryId: 'cat_dialogue', categoryName: '已保存的具体名称' },
      ],
    },
    sceneCategoryCounts: [{ categoryId: 'cat_dialogue', count: 2 }],
  };
}

test('Web completed rewrite details resolve ID-only scene labels before caching, without changing products', async () => {
  const chapter = completedChapter();
  const before = structuredClone(chapter);
  const { bridge, calls, state } = await categoryBridge({ chapter });
  const response = await bridge.invoke('get_chapter', { projectId: 'fixture', id: chapter.id });
  assert.equal(response.success, true, JSON.stringify(response));
  const detail = response.data;
  assert.deepEqual(detail.rewriteReason.markers.map(marker => marker.categoryName), ['人物对话', '未匹配分类', '历史分类名称', '已保存的具体名称']);
  assert.equal(detail.originalContent, chapter.text);
  assert.equal(detail.rewrittenContent, chapter.currentRewrite.text);
  assert.equal(detail.rewriteReason.markers[0].categoryId, 'cat_dialogue');
  assert.equal(detail.rewriteReason.markers[0].startByte, 0);
  assert.equal(detail.rewriteReason.markers[0].endByte, 6);
  assert.deepEqual(chapter, before, 'display projection must not mutate persisted scenes or content');
  assert.equal(calls.filter(url => url.endsWith('/settings')).length, 1);
  assert.equal(calls.filter(url => url.includes('/workspace')).length, 1, 'detail should fetch only its chapter');
  const directory = await bridge.invoke('list_chapters', { projectId: 'fixture' });
  assert.deepEqual(directory.data.chapters[0].rewriteReason.markers, detail.rewriteReason.markers, 'directory polling retains hydrated display labels');
  state.name = '更新后的具体分类';
  const reopened = await bridge.invoke('get_chapter_context', { projectId: 'fixture', chapterId: chapter.id });
  assert.equal(reopened.data.rewriteReason.markers[0].categoryName, state.name, 'reopening revalidates the bound template');
});

test('Web chapter detail honors local category maps while native detail keeps its existing projection', async () => {
  const chapter = completedChapter();
  const { bridge, calls } = await categoryBridge({ chapter, localCategories: { cat_dialogue: '项目内的名称' } });
  const web = await bridge.invoke('get_chapter', { projectId: 'fixture', id: chapter.id });
  assert.equal(web.data.rewriteReason.markers[0].categoryName, '项目内的名称');
  assert.ok(calls.every(url => !url.startsWith('/api/templates/')));
  const previousWindow = globalThis.window;
  globalThis.window = { __TAURI_INTERNALS__: {} };
  try {
    const { bridge: nativeBridge } = await categoryBridge({ native: true, chapter });
    const native = await nativeBridge.invoke('get_chapter', { projectId: 'fixture', id: chapter.id });
    assert.equal(native.success, true, JSON.stringify(native));
    assert.equal(native.data.rewriteReason.markers[0].categoryName, 'cat_dialogue');
    assert.equal(native.data.rewrittenContent, chapter.currentRewrite.text);
  } finally { globalThis.window = previousWindow; }
});

test("all compact chapters contribute, regardless of the hydrated page or detail", () => {
  const chapters = Array.from({ length: 117 }, (_, i) => ({
    needsRewrite: true,
    sceneCategoryCounts: [{ categoryId: "dialogue", count: 2 }, { categoryId: "action", count: 1 }],
    rewriteReason: i < 10 ? { markers: [{ categoryName: "不应重复计数" }] } : null,
  }));
  const names = id => ({ dialogue: "对话", action: "行动" })[id];
  assert.deepEqual(identificationStatistics(chapters, names), { total: 351, categories: { 对话: 234, 行动: 117 } });
  chapters[0].sceneCategoryCounts = [{ categoryId: "action", count: 4 }];
  assert.equal(identificationStatistics(chapters, names).total, 352, "retry replaces the old revision");
  chapters[1].needsRewrite = false;
  chapters[2].stageStatus = { 3: { ignored: true } };
  assert.equal(identificationStatistics(chapters, names).total, 346);
  assert.equal(identificationStatistics([]).total, 0, "switching projects clears totals");
});

test("older marker shapes remain readable; explicit empty current counts win", () => {
  const chapter = { needsRewrite: true, rewriteReason: JSON.stringify([{ rewriteSuggestion: JSON.stringify({ markers: [{ categoryName: "对话" }, { categoryName: "对话" }] }) }]) };
  assert.deepEqual(identificationStatistics([chapter]), { total: 2, categories: { 对话: 2 } });
  assert.equal(identificationStatistics([{ ...chapter, sceneCategoryCounts: [] }]).total, 0);
  assert.equal(identificationStatistics([{ needsRewrite: true, rewriteReason: "broken" }]).total, 0);
});

test("compact counts prefer the template label from the identification map", () => {
  const chapter = {
    needsRewrite: true,
    sceneCategoryCounts: [{ category_id: "cat_dialogue", count: 3 }],
    rewriteReason: { category_map: { cat_dialogue: "人物对话" } },
  };
  assert.deepEqual(identificationStatistics([chapter], () => "cat_dialogue"), {
    total: 3,
    categories: { 人物对话: 3 },
  });
});

test("category objects and marker names survive legacy shape variants", () => {
  const chapter = {
    needsRewrite: true,
    sceneCategoryCounts: [{ categoryId: "cat_action", count: 2 }],
    rewriteReason: {
      categories: [{ category_id: "cat_action", label: "动作场景" }],
      scenes: [{ source: { category_id: "cat_action" } }],
    },
  };
  assert.deepEqual(identificationStatistics([chapter], () => "cat_action"), {
    total: 2,
    categories: { 动作场景: 2 },
  });
});

test("the production category loader resolves display names from the bridge document", async () => {
  const source = await readFile(new URL('../public/workbench/assets/Progress-DLX7DR-T.js', import.meta.url), 'utf8');
  const body = source.slice(source.indexOf('function Lr('), source.indexOf('function ut('));
  for (const [wrapped, document] of [
    [false, { categories: [{ id: 'dialogue', name: '人物对话' }] }],
    [true, { identification: { categories: [{ category_id: 'dialogue', label: '人物对话' }] } }],
    [false, { categories: [{ id: 'dialogue' }], categoryMap: { dialogue: '人物对话' } }],
  ]) {
    const context = vm.createContext({ console, K: value => ({value}), S: get => ({get value(){return get();}}), Z: async () => ({success:true,data:wrapped?{categoryConfig:document}:document}) });
    vm.runInContext(body+';globalThis.loader=Lr("fixture")', context);
    await context.loader.loadCategoryConfig();
    assert.equal(context.loader.getCategoryName('dialogue'), '人物对话');
    assert.equal(context.loader.getCategoryName({ category_id: 'dialogue' }), '人物对话');
  }
});
