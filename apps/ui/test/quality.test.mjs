import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { countGraphemesNonWhitespace, qualityMetricVersion } from "../../../packages/contracts/src/quality.ts";

test("shared UI metric counts graphemes, punctuation and Unicode whitespace consistently", () => {
  assert.equal(qualityMetricVersion, "GraphemeNonWhitespaceV1");
  for (const [text, expected] of [
    ["汉字，ABC 123\r\n", 9],
    ["Á 👩‍🔬\r\n汉字，123", 8],
    ["\t\r\n　", 0],
    ["👨‍👩‍👧‍👦", 1],
    ["第一章　雨夜", 5],
    ["!?,.;:()[]{}", 12],
    ["\u0085\u2003\u2028\u2029", 0],
    ["\u001c\u001d\u001e\u001f", 0],
    ["\ufeff", 1],
  ]) {
    assert.equal(countGraphemesNonWhitespace(text), expected);
  }
});

test("UI net growth uses the 70 percent quality threshold", () => {
  const original = "原".repeat(1200) + "\r\n".repeat(20);
  assert.equal(countGraphemesNonWhitespace(original), 1200);
  for (const added of [699, 700, 701]) {
    const candidate = original + "增".repeat(added);
    const delta = countGraphemesNonWhitespace(candidate) - countGraphemesNonWhitespace(original);
    assert.equal(delta, added);
    assert.equal(delta < 700, added === 699);
  }
});

test("UI growth handles grapheme boundaries without using bytes or scalar lengths", () => {
  const original = "中，Á👩‍🔬\r\n";
  const candidate = original + "增".repeat(998) + "👨‍👩‍👧‍👦" + "!";
  assert.equal(countGraphemesNonWhitespace(original), 4);
  assert.equal(countGraphemesNonWhitespace(candidate) - countGraphemesNonWhitespace(original), 1000);
  assert.equal(countGraphemesNonWhitespace("Á"), countGraphemesNonWhitespace("Á"));
});

test("legacy workbench bundle uses the shared grapheme metric for quality retry selection", async () => {
  const source = await readFile(new URL("../public/workbench/assets/Progress-DLX7DR-T.js", import.meta.url), "utf8");
  const start = source.indexOf("function ge(c){");
  const end = source.indexOf("const us=", start);
  assert.ok(start >= 0 && end > start);
  const helpers = Function(`${source.slice(start, end)}; return { ge, isQualityTooShort };`)();
  const ge = helpers.ge;
  const original = "原".repeat(1200) + "\r\n".repeat(20);
  const shortCandidate = original + "增".repeat(699);
  const passedCandidate = original + "增".repeat(700);
  assert.equal(ge(original), countGraphemesNonWhitespace(original));
  assert.equal(ge(shortCandidate) - ge(original), 699);
  assert.equal(ge(passedCandidate) - ge(original), 700);
  assert.equal(helpers.isQualityTooShort({ expandWordCount: 1000 }, { rewrittenContent: shortCandidate, wordCount: ge(original) }), true);
  assert.equal(helpers.isQualityTooShort({ expandWordCount: 1000 }, { rewrittenContent: passedCandidate, wordCount: ge(original) }), false);
});

test("quality retry uses persisted status when compact index omits rewrite text", async () => {
  const source = await readFile(new URL("../public/workbench/assets/Progress-DLX7DR-T.js", import.meta.url), "utf8");
  const start = source.indexOf("function ge(c){");
  const end = source.indexOf("const us=", start);
  const helpers = Function(`${source.slice(start, end)}; return { isQualityTooShort };`)();
  assert.equal(helpers.isQualityTooShort({}, { rewrittenContent: "", stageStatus: { 4: { qualityStatus: "too_short" } } }), true);
  assert.equal(helpers.isQualityTooShort({}, { rewrittenContent: "", qualityStatus: "too_short" }), true);
  assert.equal(helpers.isQualityTooShort({}, { rewrittenContent: "", stageStatus: { 4: { qualityStatus: "passed" } } }), false);
});
