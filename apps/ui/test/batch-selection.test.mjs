import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";

async function load(file) {
  const result = await build({ entryPoints: [new URL(`../src/illustrations/${file}.ts`, import.meta.url).pathname.replace(/^\/(\w:)/, "$1")], bundle: true, format: "esm", platform: "node", write: false });
  return import(`data:text/javascript;base64,${Buffer.from(result.outputFiles[0].text).toString("base64")}`);
}
const selection = await load("batch-selection"), dimensions = await load("batch-dimensions");
const row = (id, chapter, categoryId, extra = {}) => ({ scene: { id, categoryId, chapterOrder: chapter.charCodeAt(0) - 97, source: { chapterId: chapter }, reviewRequired: false }, locked: false, hasAsset: false, textToImageSelectable: true, imageToImageSelectable: true, eligibleCharacterIds: ["actor"], ...extra });
const rules = (count = 2, priorityIds = ["dialogue", "conflict"]) => ({ count, maxTotal: 10, requiredCharacterIds: [], priorityIds, templateId: "summary", skipIllustratedChapters: false });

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
  for (const maxTotal of [0, -1, 1.5, NaN, Infinity, Number.MAX_SAFE_INTEGER + 1]) {
    assert.throws(() => selection.selectRandomScenes([], "text_to_image", { ...rules(), maxTotal }), /本次最多生成图片数/);
  }
});

test("total limit follows chapter order, preserves priority sampling and partially fills the final chapter", () => {
  const rows = [row("c1", "c", "dialogue"), row("b1", "b", "other"), row("a1", "a", "dialogue"),
    row("b2", "b", "conflict"), row("a2", "a", "dialogue"), row("b3", "b", "conflict"), row("a3", "a", "other")];
  const settings = { ...rules(), maxTotal: 3 };
  const result = selection.selectRandomScenes(rows, "text_to_image", settings, () => 0.999);
  assert.deepEqual([...result.ids], ["a2", "a1", "b3"]);
  assert.deepEqual(result.summary, { chapters: 2, scenes: 3, insufficient: 0, skipped: 0, illustrated: 0 });
  assert.deepEqual(result.summary, selection.selectionSummary(rows, "text_to_image", settings));
  assert.deepEqual(rows.map(r => r.scene.id), ["c1", "b1", "a1", "b2", "a2", "b3", "a3"]);
  for (const maxTotal of [1, 2, 4, 10]) {
    const chosen = selection.selectRandomScenes(rows, "text_to_image", { ...settings, maxTotal }, () => 0);
    assert.equal(chosen.ids.size, Math.min(maxTotal, 5));
    assert.equal(chosen.summary.scenes, chosen.ids.size);
    assert.equal(chosen.summary.chapters, maxTotal <= 2 ? 1 : maxTotal <= 4 ? 2 : 3);
  }
});

test("total budget skips unavailable and illustrated chapters without consuming slots or double-counting scenes", () => {
  const rows = [row("a1", "a", "dialogue", { hasAsset: true }), row("a2", "a", "dialogue"),
    row("b1", "b", "dialogue", { eligibleCharacterIds: [] }), row("c1", "c", "other"),
    row("d1", "d", "dialogue"), row("d2", "d", "conflict"), row("e1", "e", "dialogue")];
  const settings = { ...rules(), maxTotal: 3, skipIllustratedChapters: true };
  const result = selection.selectRandomScenes([...rows, rows[3]], "image_to_image", settings, () => 0);
  assert.deepEqual([...result.ids], ["c1", "d1", "d2"]);
  assert.deepEqual(result.summary, { chapters: 2, scenes: 3, insufficient: 1, skipped: 1, illustrated: 1 });
  assert.deepEqual(result.summary, selection.selectionSummary(rows, "image_to_image", settings));
  const text = selection.selectRandomScenes(rows, "text_to_image", settings, () => 0);
  assert.deepEqual([...text.ids], ["b1", "c1", "d1"]);
  assert.equal(text.summary.insufficient, 2);
});

test("preference reconciliation follows stable category IDs and resets only priorities on template change", () => {
  const catalog = { templateId: "summary", categories: [{ id: "dialogue", name: "改名后的对话" }] };
  assert.deepEqual(selection.reconcileRandomRules(rules(), catalog).rules, rules(2, ["dialogue"]));
  assert.deepEqual(selection.reconcileRandomRules({ ...rules(), maxTotal: 7, requiredCharacterIds: ["actor"] }, { ...catalog, templateId: "new" }).rules, { count: 2, maxTotal: 7, requiredCharacterIds: ["actor"], priorityIds: [], templateId: "new", skipIllustratedChapters: false });
  assert.equal(selection.reconcileRandomRules(rules(1, ["dialogue"]), catalog).notice, "");
});

test("preferences remain project scoped and fall back to session storage", t => {
  const values = new Map();
  globalThis.localStorage = { getItem: key => values.get(key) ?? null, setItem: (key, value) => values.set(key, value) };
  t.after(() => { delete globalThis.localStorage; });
  selection.saveRandomRules("one", rules());
  assert.deepEqual(selection.loadRandomRules("one"), rules());
  assert.deepEqual(selection.loadRandomRules("two"), { count: 1, maxTotal: 10, requiredCharacterIds: [], priorityIds: [], templateId: null, skipIllustratedChapters: false });
  values.set("renovel.illustrations.random-selection.v1.legacy", JSON.stringify({ count: 2, priorityIds: [], templateId: "summary" }));
  assert.equal(selection.loadRandomRules("legacy").skipIllustratedChapters, false);
  assert.equal(selection.loadRandomRules("legacy").maxTotal, 10);
  assert.deepEqual(selection.loadRandomRules("legacy").requiredCharacterIds, []);
  for (const maxTotal of [null, 0, -1, 1.5, "5", Number.MAX_SAFE_INTEGER + 1]) {
    values.set("renovel.illustrations.random-selection.v1.invalid", JSON.stringify({ ...rules(), maxTotal }));
    assert.equal(selection.loadRandomRules("invalid").maxTotal, 10);
  }
  selection.saveRandomRules("one", { ...rules(), maxTotal: 5, requiredCharacterIds: ["one", "two", "three"], skipIllustratedChapters: true });
  assert.equal(selection.loadRandomRules("one").skipIllustratedChapters, true);
  assert.equal(selection.loadRandomRules("one").maxTotal, 5);
  assert.deepEqual(selection.loadRandomRules("one").requiredCharacterIds, ["one", "two", "three"]);
  globalThis.localStorage = { getItem() { throw new Error("blocked"); }, setItem() { throw new Error("blocked"); } };
  selection.saveRandomRules("restricted", { ...rules(3), maxTotal: 4 });
  assert.deepEqual(selection.loadRandomRules("restricted"), { ...rules(3), maxTotal: 4 });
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
    assert.deepEqual(result.summary, selection.selectionSummary(rows, mode, { ...rules(), skipIllustratedChapters: true }));
  }
});

test("required characters must coexist in each scene across nonconsecutive chapters, with no fallback", () => {
  const rows = Array.from({ length: 12 }, (_, index) => {
    const chapter = String.fromCharCode(97 + index);
    const base = row(`scene${index}`, chapter, index % 3 ? "other" : "dialogue");
    return { ...base, scene: { ...base.scene, candidateCharacterIds: ["one", ...(index % 2 && index < 10 ? ["two"] : [])] } };
  });
  const settings = { ...rules(1), maxTotal: 5, requiredCharacterIds: ["one", "two"] };
  for (const mode of ["text_to_image", "image_to_image"]) {
    const result = selection.selectRandomScenes(rows, mode, settings, () => 0.5);
    assert.deepEqual([...result.ids], ["scene1", "scene3", "scene5", "scene7", "scene9"]);
    assert.equal(result.summary.chapters, 5);
    assert.deepEqual(result.summary, selection.selectionSummary(rows, mode, settings));
    assert.equal(selection.selectRandomScenes(rows, mode, { ...settings, maxTotal: 10 }).ids.size, 5);
    assert.equal(selection.selectRandomScenes(rows, mode, { ...settings, requiredCharacterIds: ["one", "two", "missing"] }).ids.size, 0);
  }
  const sameChapter = rows.slice(0, 2).map((r, index) => ({ ...r, scene: { ...r.scene, source: { chapterId: "a" }, candidateCharacterIds: [index ? "two" : "one"] } }));
  assert.equal(selection.selectRandomScenes(sameChapter, "text_to_image", settings).ids.size, 0, "chapter-wide co-occurrence is not scene co-occurrence");
});

test("required characters have no fixed count limit, and probability ranking is independent of input order", () => {
  const characters = Array.from({ length: 30 }, (_, index) => ({ id: `actor${index}`, name: `人物${index}`, appearanceProbability: index / 30, firstChapterOrder: index }));
  const sorted = selection.sortRequiredCharacters(characters);
  assert.deepEqual(sorted.map(c => c.id), characters.map(c => c.id).reverse());
  assert.equal(characters[0].id, "actor0");
  const ties = [{ ...characters[0], appearanceProbability: 1, firstChapterOrder: 3 }, { ...characters[1], appearanceProbability: 1, firstChapterOrder: 1 }];
  assert.equal(selection.sortRequiredCharacters(ties)[0].id, "actor1");
  const settings = { ...rules(), requiredCharacterIds: characters.map(c => c.id) };
  const base = row("group", "a", "dialogue");
  assert.equal(selection.selectRandomScenes([{ ...base, scene: { ...base.scene, candidateCharacterIds: settings.requiredCharacterIds } }], "text_to_image", settings).ids.size, 1);
  assert.equal(selection.selectRandomScenes([{ ...base, scene: { ...base.scene, candidateCharacterIds: settings.requiredCharacterIds.slice(1) } }], "text_to_image", settings).ids.size, 0);
  assert.deepEqual(selection.missingRequiredCharacters(settings, characters), []);
  assert.deepEqual(selection.missingRequiredCharacters(settings, characters.slice(1)), ["actor0"]);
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
