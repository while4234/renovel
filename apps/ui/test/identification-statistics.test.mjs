import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import vm from "node:vm";
import { identificationStatistics } from "../public/workbench/identification-statistics.js";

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
