import assert from "node:assert/strict";
import test from "node:test";
import { calculateCoverCrop } from "../src/crop.ts";
import { contrastRatio, extractPalette, generateSkinPalette, hexToRgb } from "../src/palette.ts";
import { normalizeSelection } from "../src/store.ts";
import { normalizeFocus } from "../src/model.ts";

test("palette extraction is deterministic and skips transparent pixels", () => {
  const pixels = new Uint8Array([
    230, 20, 30, 255,
    230, 20, 30, 255,
    10, 220, 90, 255,
    0, 0, 0, 0,
  ]);
  const first = extractPalette(pixels, 3);
  const second = extractPalette(pixels, 3);
  assert.deepEqual(first, second);
  assert.equal(first.length, 2);
});

test("generated semantic tokens keep readable text and accent", () => {
  const palette = extractPalette(new Uint8Array([
    30, 45, 120, 255,
    30, 45, 120, 255,
    230, 190, 40, 255,
    230, 190, 40, 255,
  ]));
  const generated = generateSkinPalette(palette);
  assert.ok(generated.tokens.background.startsWith("#"));
  assert.ok(contrastRatio(hexToRgb(generated.tokens.text), hexToRgb(generated.tokens.background)) >= 4.5);
  assert.ok(contrastRatio(hexToRgb(generated.tokens.accent), hexToRgb(generated.tokens.surface)) >= 3);
});

test("cover crop preserves target aspect ratio and honors focus", () => {
  const centered = calculateCoverCrop({ width: 1600, height: 900 }, { width: 900, height: 1600 });
  assert.ok(Math.abs(centered.sw / centered.sh - 900 / 1600) < 0.0001);
  const right = calculateCoverCrop({ width: 1600, height: 900 }, { width: 900, height: 1600 }, { x: 1, y: 0.5 });
  assert.equal(right.sx + right.sw, 1600);
});

test("selection and focus normalization guard malformed values", () => {
  assert.deepEqual(normalizeFocus({ x: 3, y: -1, scale: 20 }), { x: 1, y: 0, scale: 4 });
  assert.deepEqual(normalizeSelection({ mode: "custom", customSkinId: "skin-1", updatedAt: 12 }), {
    schemaVersion: 1,
    mode: "custom",
    customSkinId: "skin-1",
    updatedAt: 12,
  });
  assert.equal(normalizeSelection({ mode: "invalid" as never }).mode, "dark");
});
