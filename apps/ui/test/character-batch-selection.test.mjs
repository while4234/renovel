import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import { fileURLToPath } from "node:url";

const bundle = await build({ entryPoints: [fileURLToPath(new URL("../src/illustrations/character-batch-selection.ts", import.meta.url))], bundle: true, format: "esm", platform: "node", write: false });
const selection = await import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`);
const row = (id, styles = [], count = 1, total = 2) => ({ character: { id, name: id, appearanceChapters: count, summarizedChapters: total }, portraits: styles.map((style, index) => ({ id: `${id}-${index}`, originStyleGroup: style })), activeStyleIds: [] });

test("skipping is per character/style, independent of selection, primary, size or model", () => {
  const rows = [row("甲", ["photorealistic"]), row("乙", ["photorealistic", "japanese_game_cg"]), row("丙", [null])];
  const selected = new Set(["甲", "乙", "丙"]), styles = ["photorealistic", "japanese_game_cg"];
  assert.deepEqual(selection.characterBatchSummary(rows, selected, "text_to_image", styles, true), { characters: 3, total: 6, skipped: 3, skippedCharacters: 1, pending: 3 });
  assert.deepEqual(selection.pendingCharacterStyles(rows[0], styles, true), ["japanese_game_cg"]);
  assert.equal(selection.characterBatchSummary(rows, selected, "text_to_image", styles, false).pending, 6);
  assert.equal(selection.characterBatchSummary(rows, selected, "image_to_image", styles, true).pending, 3);
  assert.equal(selected.size, 3);
  assert.equal(selection.characterBatchSummary(rows, selected, "text_to_image", [], true).skippedCharacters, 0);
});

test("threshold handles exact fractions, endpoints, invalid input and all pages", () => {
  for (const value of ["", "-1", "100.01", "1.234", "NaN", "1e2", "20%", "Infinity"]) assert.equal(selection.parseAppearanceThreshold(value), null, value);
  assert.equal(selection.parseAppearanceThreshold(" 20.12 "), 2012);
  assert.equal(selection.parseAppearanceThreshold("0"), 0);
  assert.equal(selection.parseAppearanceThreshold("100.00"), 10000);
  const rows = Array.from({ length: 21 }, (_, index) => row(`${index}`, [], index + 1, 100));
  assert.deepEqual([...selection.selectByAppearance(rows, 2000, () => true)], ["19", "20"]);
  assert.equal(selection.selectByAppearance([row("fraction", [], 1, 3)], 3334, () => true).size, 0);
  assert.equal(selection.selectByAppearance([row("fraction", [], 1, 3)], 3333, () => true).size, 1);
  assert.equal(selection.selectByAppearance([row("zero", [], 0, 0)], 0, () => true).size, 0);
  assert.equal(selection.selectByAppearance(rows, 0, r => r.character.id !== "0").size, 20);
});

test("reference selection preserves explicit versions and never guesses without a primary", () => {
  const a = row("a", [null, "photorealistic"]), b = row("b", ["japanese_anime"]);
  a.character.primaryPortraitAssetId = "a-0";
  assert.deepEqual(selection.reconcileCharacterReferences([a, b], {}), { a: "a-0", b: "" });
  assert.deepEqual(selection.reconcileCharacterReferences([a, b], { a: "a-1", b: "deleted" }), { a: "a-1", b: "" });
  assert.match(selection.characterUnavailableReason(row("none"), "image_to_image", [], false), /没有可用/);
  a.activeStyleIds = ["photorealistic"];
  assert.match(selection.characterUnavailableReason(a, "text_to_image", ["photorealistic"], false), /进行中/);
  assert.equal(selection.characterUnavailableReason(a, "text_to_image", ["photorealistic"], true), "");
});
