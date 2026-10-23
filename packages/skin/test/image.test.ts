import assert from "node:assert/strict";
import test from "node:test";
import {
  calculateContainSize,
  calculateCoverCrop,
  decodeImageFile,
  inspectImageBytes,
  MAX_INPUT_BYTES,
  validateImageFile,
} from "../src/crop.ts";
import {
  contrastRatio,
  extractPalette,
  generateSkinPalette,
  hexToRgb,
} from "../src/palette.ts";
import { calculateReadability } from "../src/image-processor.ts";

test("cover crop follows the normalized focal point exactly and clamps at edges", () => {
  assert.deepEqual(
    calculateCoverCrop({ width: 200, height: 100 }, { width: 100, height: 100 }),
    { sx: 50, sy: 0, sw: 100, sh: 100 },
  );
  assert.deepEqual(
    calculateCoverCrop({ width: 200, height: 100 }, { width: 100, height: 100 }, { x: 0, y: 0.5 }),
    { sx: 0, sy: 0, sw: 100, sh: 100 },
  );
  assert.deepEqual(
    calculateCoverCrop({ width: 200, height: 100 }, { width: 100, height: 100 }, { x: 1, y: 0.5 }),
    { sx: 100, sy: 0, sw: 100, sh: 100 },
  );
  assert.deepEqual(
    calculateCoverCrop({ width: 200, height: 100 }, { width: 100, height: 100 }, { x: 0.75, y: 0.5, scale: 2 }),
    { sx: 125, sy: 25, sw: 50, sh: 50 },
  );
});

test("the stored original is constrained without enlarging small images", () => {
  assert.deepEqual(calculateContainSize({ width: 4096, height: 2048 }), { width: 2048, height: 1024 });
  assert.deepEqual(calculateContainSize({ width: 640, height: 480 }), { width: 640, height: 480 });
});

test("image headers validate PNG, WebP, and JPEG EXIF orientation", () => {
  assert.deepEqual(inspectImageBytes(pngHeader(640, 480), "image/png"), {
    mime: "image/png",
    orientation: 1,
    encodedWidth: 640,
    encodedHeight: 480,
    width: 640,
    height: 480,
  });
  assert.deepEqual(inspectImageBytes(webpVp8xHeader(320, 180), "image/webp"), {
    mime: "image/webp",
    orientation: 1,
    encodedWidth: 320,
    encodedHeight: 180,
    width: 320,
    height: 180,
  });
  assert.deepEqual(inspectImageBytes(jpegWithOrientation(1200, 800, 6), "image/jpeg"), {
    mime: "image/jpeg",
    orientation: 6,
    encodedWidth: 1200,
    encodedHeight: 800,
    width: 800,
    height: 1200,
  });
});

test("JPEG decoding delegates EXIF orientation once and validates oriented dimensions", async () => {
  const originalDecoder = globalThis.createImageBitmap;
  let requestedOrientation: string | undefined;
  let closed = false;
  Object.defineProperty(globalThis, "createImageBitmap", {
    configurable: true,
    value: async (_file: File, options: ImageBitmapOptions) => {
      requestedOrientation = options.imageOrientation;
      return { width: 800, height: 1200, close: () => { closed = true; } } as ImageBitmap;
    },
  });
  try {
    const file = new File([jpegWithOrientation(1200, 800, 6)], "portrait.jpg", { type: "image/jpeg" });
    const decoded = await decodeImageFile(file);
    assert.equal(requestedOrientation, "from-image");
    assert.deepEqual({ width: decoded.width, height: decoded.height }, { width: 800, height: 1200 });
    decoded.close();
    assert.equal(closed, true);
  } finally {
    if (originalDecoder) Object.defineProperty(globalThis, "createImageBitmap", { configurable: true, value: originalDecoder });
    else Reflect.deleteProperty(globalThis, "createImageBitmap");
  }
});

test("JPEG decoding rejects a decoder that ignores EXIF axis rotation", async () => {
  const originalDecoder = globalThis.createImageBitmap;
  let closed = false;
  Object.defineProperty(globalThis, "createImageBitmap", {
    configurable: true,
    value: async () => ({ width: 1200, height: 800, close: () => { closed = true; } }) as ImageBitmap,
  });
  try {
    const file = new File([jpegWithOrientation(1200, 800, 8)], "portrait.jpg", { type: "image/jpeg" });
    await assert.rejects(decodeImageFile(file), /图片解码失败/);
    assert.equal(closed, true);
  } finally {
    if (originalDecoder) Object.defineProperty(globalThis, "createImageBitmap", { configurable: true, value: originalDecoder });
    else Reflect.deleteProperty(globalThis, "createImageBitmap");
  }
});

test("image validation rejects spoofed, damaged, oversized, and over-40MP inputs", () => {
  assert.throws(() => inspectImageBytes(pngHeader(1, 1), "image/jpeg"), /文件类型不匹配/);
  assert.throws(() => inspectImageBytes(new Uint8Array([0xff, 0xd8, 0xff, 0xd9]), "image/jpeg"), /已损坏/);
  assert.throws(() => inspectImageBytes(pngHeader(8_000, 5_001), "image/png"), /4000 万/);
  assert.throws(
    () => validateImageFile(new File([new Uint8Array(MAX_INPUT_BYTES + 1)], "large.png", { type: "image/png" })),
    /10 MiB/,
  );
  assert.throws(() => validateImageFile(new File(["x"], "image.gif", { type: "image/gif" })), /仅支持/);
});

test("palette output is deterministic across pixel order and ignores transparent colors", () => {
  const first = new Uint8Array([
    255, 0, 0, 255,
    0, 0, 255, 255,
    0, 255, 0, 0,
  ]);
  const reordered = new Uint8Array([
    0, 255, 0, 0,
    0, 0, 255, 255,
    255, 0, 0, 255,
  ]);
  assert.deepEqual(extractPalette(first), extractPalette(reordered));
  assert.deepEqual(extractPalette(new Uint8Array([255, 255, 255, 0])), [
    { r: 128, g: 128, b: 128, count: 1, score: 1 },
  ]);
});

test("black and white pixels determine tone by perceptual luminance", () => {
  const palette = extractPalette(new Uint8Array([
    0, 0, 0, 255,
    255, 255, 255, 255,
    255, 0, 255, 0,
  ]));
  assert.equal(generateSkinPalette(palette).tone, "light");
});

test("generated text and button colors meet contrast targets on actual surfaces", () => {
  const samples = [
    [8, 12, 18, 255, 25, 40, 90, 255, 160, 40, 210, 255],
    [250, 249, 245, 255, 240, 190, 60, 255, 60, 180, 150, 255],
    [128, 128, 128, 255, 128, 128, 128, 255, 128, 128, 128, 255],
  ];
  for (const sample of samples) {
    const { tokens } = generateSkinPalette(extractPalette(new Uint8Array(sample)));
    const surfaces = [tokens.background, tokens.surface, tokens.surfaceMuted, tokens.surfaceElevated];
    for (const surface of surfaces) {
      assert.ok(contrastRatio(hexToRgb(tokens.text), hexToRgb(surface)) >= 4.5);
      assert.ok(contrastRatio(hexToRgb(tokens.textSecondary), hexToRgb(surface)) >= 4.5);
    }
    assert.ok(contrastRatio(hexToRgb(tokens.accent), hexToRgb(tokens.surface)) >= 4.5);
    assert.ok(contrastRatio(hexToRgb(tokens.accentContrast), hexToRgb(tokens.accent)) >= 4.5);
    assert.ok(contrastRatio(hexToRgb(tokens.accentContrast), hexToRgb(tokens.accentHover)) >= 4.5);
    const readability = calculateReadability(tokens);
    assert.equal(readability.passed, true);
    assert.equal(readability.text, contrastRatio(hexToRgb(tokens.text), hexToRgb(tokens.surface)));
    assert.equal(readability.secondary, contrastRatio(hexToRgb(tokens.textSecondary), hexToRgb(tokens.surface)));
    assert.equal(readability.accent, contrastRatio(hexToRgb(tokens.accentContrast), hexToRgb(tokens.accent)));
  }
});

function pngHeader(width: number, height: number): Uint8Array {
  const bytes = new Uint8Array(33);
  bytes.set([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const view = new DataView(bytes.buffer);
  view.setUint32(8, 13);
  bytes.set([0x49, 0x48, 0x44, 0x52], 12);
  view.setUint32(16, width);
  view.setUint32(20, height);
  return bytes;
}

function webpVp8xHeader(width: number, height: number): Uint8Array {
  const bytes = new Uint8Array(30);
  bytes.set([0x52, 0x49, 0x46, 0x46]);
  const view = new DataView(bytes.buffer);
  view.setUint32(4, 22, true);
  bytes.set([0x57, 0x45, 0x42, 0x50, 0x56, 0x50, 0x38, 0x58], 8);
  view.setUint32(16, 10, true);
  writeUint24(bytes, 24, width - 1);
  writeUint24(bytes, 27, height - 1);
  return bytes;
}

function jpegWithOrientation(width: number, height: number, orientation: number): Uint8Array {
  const bytes = new Uint8Array(59);
  let offset = 0;
  bytes.set([0xff, 0xd8, 0xff, 0xe1, 0x00, 0x22], offset);
  offset += 6;
  bytes.set([0x45, 0x78, 0x69, 0x66, 0x00, 0x00], offset);
  offset += 6;
  bytes.set([0x49, 0x49, 0x2a, 0x00, 0x08, 0x00, 0x00, 0x00], offset);
  offset += 8;
  bytes.set([0x01, 0x00, 0x12, 0x01, 0x03, 0x00, 0x01, 0x00, 0x00, 0x00, orientation, 0x00, 0x00, 0x00], offset);
  offset += 14;
  bytes.set([0x00, 0x00, 0x00, 0x00, 0xff, 0xc0, 0x00, 0x11, 0x08], offset);
  offset += 9;
  const view = new DataView(bytes.buffer);
  view.setUint16(offset, height);
  view.setUint16(offset + 2, width);
  bytes.set([0x03, 0x01, 0x11, 0x00, 0x02, 0x11, 0x00, 0x03, 0x11, 0x00, 0xff, 0xd9], offset + 4);
  return bytes;
}

function writeUint24(bytes: Uint8Array, offset: number, value: number): void {
  bytes[offset] = value & 0xff;
  bytes[offset + 1] = (value >> 8) & 0xff;
  bytes[offset + 2] = (value >> 16) & 0xff;
}
