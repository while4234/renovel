import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";

async function load(file) {
  const result = await build({ entryPoints: [new URL(`../src/illustrations/${file}.ts`, import.meta.url).pathname.replace(/^\/(\w:)/, "$1")], bundle: true, format: "esm", platform: "node", write: false });
  return import(`data:text/javascript;base64,${Buffer.from(result.outputFiles[0].text).toString("base64")}`);
}
const selection = await load("batch-selection"), dimensions = await load("batch-dimensions");
const row = (id, chapter, categoryId, extra = {}) => ({ scene: { id, categoryId, source: { chapterId: chapter }, reviewRequired: false }, locked: false, hasAsset: false, textToImageSelectable: true, imageToImageSelectable: true, eligibleCharacterIds: ["actor"], ...extra });
const rules = (count = 2, priorityIds = ["dialogue", "conflict"]) => ({ count, priorityIds, templateId: "summary", skipIllustratedChapters: false });

test("chapter quotas fill priorities first, sample without replacement, and include chapters beyond pagination", () => {
  const rows = [row("a1", "a", "dialogue"), row("a2", "a", "dialogue"), row("a3", "a", "dialogue"), row("a4", "a", "conflict"),
    row("b1", "b", "dialogue"), row("b2", "b", "conflict"), row("b3", "b", "conflict"), row("c1", "c", "other"), row("c2", "c", undefined),
    row("d1", "d", "other"), row("e1", "e", "other", { eligibleCharacterIds: [] }), row("f1", "f", "other"), row("g1", "g", "other")];
  const result = selection.selectRandomScenes(rows, "image_to_image", rules(), () => 0);
  assert.deepEqual([...result.ids], ["a1", "a2", "b1", "b2", "c1", "c2", "d1", "f1", "g1"]);
  assert.deepEqual(result.summary, { chapters: 6, scenes: 9, insufficient: 3, skipped: 1, illustrated: 0 });
  const last = selection.selectRandomScenes(rows.slice(0, 4), "text_to_image", rules(1), () => 0.999);
  assert.deepEqual([...last.ids], ["a3"]);
  assert.equal(selection.selectRandomScenes([...rows, rows[0]], "image_to_image", rules(), () => 0).ids.size, result.ids.size);
});

test("filters every unavailable scene and skips a chapter only when no eligible scene remains", () => {
  const rows = [row("locked", "a", "dialogue", { locked: true }), row("asset", "a", "dialogue", { hasAsset: true }),
    row("review", "a", "dialogue", { scene: { id: "review", source: { chapterId: "a" }, reviewRequired: true } }),
    row("missing", "a", "dialogue", { eligibleCharacterIds: [], imageToImageSelectable: false }), row("valid", "a", "other")];
  assert.deepEqual([...selection.selectRandomScenes(rows, "image_to_image", rules(99), () => 0).ids], ["valid"]);
  assert.deepEqual([...selection.selectRandomScenes(rows, "text_to_image", rules(99, []), () => 0).ids], ["missing", "valid"]);
});

test("count validation rejects fractional, empty, nonpositive and unsafe counts", () => {
  for (const value of ["", "0", "-1", "1.2", "1e2", "no", "9007199254740992"]) assert.equal(selection.parseSceneCount(value), null);
  assert.equal(selection.parseSceneCount(" 2 "), 2);
  assert.equal(selection.parseSceneCount("100000"), 100000);
  assert.throws(() => selection.selectRandomScenes([], "text_to_image", rules(0)));
});

test("preference reconciliation follows stable category IDs and resets only priorities on template change", () => {
  const catalog = { templateId: "summary", categories: [{ id: "dialogue", name: "改名后的对话" }] };
  assert.deepEqual(selection.reconcileRandomRules(rules(), catalog).rules, rules(2, ["dialogue"]));
  assert.deepEqual(selection.reconcileRandomRules(rules(), { ...catalog, templateId: "new" }).rules, { count: 2, priorityIds: [], templateId: "new", skipIllustratedChapters: false });
  assert.equal(selection.reconcileRandomRules(rules(1, ["dialogue"]), catalog).notice, "");
});

test("preferences remain project scoped and fall back to session storage", t => {
  const values = new Map();
  globalThis.localStorage = { getItem: key => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) };
  t.after(() => { delete globalThis.localStorage; });
  selection.saveRandomRules("one", rules());
  assert.deepEqual(selection.loadRandomRules("one"), rules());
  assert.deepEqual(selection.loadRandomRules("two"), { count: 1, priorityIds: [], templateId: null, skipIllustratedChapters: false });
  values.set("renovel.illustrations.random-selection.v1.legacy", JSON.stringify({ count: 2, priorityIds: [], templateId: "summary" }));
  assert.equal(selection.loadRandomRules("legacy").skipIllustratedChapters, false);
  selection.saveRandomRules("one", { ...rules(), skipIllustratedChapters: true });
  assert.equal(selection.loadRandomRules("one").skipIllustratedChapters, true);
  globalThis.localStorage = { getItem() { throw new Error("blocked"); }, setItem() { throw new Error("blocked"); } };
  selection.saveRandomRules("restricted", rules(3));
  assert.deepEqual(selection.loadRandomRules("restricted"), rules(3));
});

test("optional chapter exclusion checks every scene before filtering eligibility and keeps statistics separate", () => {
  const rows = [row("asset", "a", "dialogue", { hasAsset: true, locked: true, eligibleCharacterIds: [] }), row("valid", "a", "dialogue"),
    row("asset2", "b", "other", { hasAsset: true }), row("only", "c", "other"), row("missing", "d", "other", { eligibleCharacterIds: [] })];
  assert.deepEqual([...selection.selectRandomScenes(rows, "image_to_image", rules(), () => 0).ids], ["valid", "only"]);
  for (const mode of ["text_to_image", "image_to_image"]) {
    const result = selection.selectRandomScenes(rows, mode, { ...rules(), skipIllustratedChapters: true }, () => 0);
    assert.equal(result.ids.has("valid"), false);
    assert.equal(result.ids.has("only"), true);
    assert.equal(result.summary.illustrated, 2);
    assert.deepEqual(result.summary, selection.selectionSummary(rows, mode, 2, true));
  }
});

test("participants retain valid manual choices and recover an empty selection from primary portraits", () => {
  const rows = [row("a", "chapter", "dialogue", { eligibleCharacterIds: ["one", "two"] }), row("b", "chapter", "dialogue")];
  assert.deepEqual(selection.sceneParticipants(rows, new Set(["a", "b"]), { a: ["two", "gone"], b: ["gone"] }), { a: ["two"], b: ["actor"] });
});

test("batch dimensions prefer native portrait across resolution tiers, while retaining explicit choices", () => {
  const caps = { sizes: [{ ratio: "1:1", size: "1024x1024" }, { ratio: "2:3", size: "1365x2048" }, { ratio: "3:4", size: "768x1024" }], resolution: { options: [{ value: "2K", sizes: ["1365x2048"] }, { value: "1K", sizes: ["1024x1024", "768x1024"] }] } };
  assert.deepEqual(dimensions.chooseBatchDimensions(caps), { ratio: "2:3", size: "1365x2048", resolution: "2K", notice: "" });
  assert.equal(dimensions.chooseBatchDimensions(caps, { ratio: "1:1", size: "1024x1024" }).size, "1024x1024");
  assert.equal(dimensions.chooseBatchDimensions(caps, { ratio: "2:3", size: "880x1328" }).size, "1365x2048");
  assert.equal(dimensions.chooseBatchDimensions({ sizes: caps.sizes.filter(size => size.ratio !== "2:3") }).size, "768x1024");
  assert.match(dimensions.chooseBatchDimensions({ sizes: caps.sizes.slice(0, 1) }).notice, /不支持 2:3/);
  assert.equal(dimensions.chooseBatchDimensions({ sizes: [] }), undefined);
});
