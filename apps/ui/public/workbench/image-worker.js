/* Generated from packages/skin/src/image-worker.ts. Edit the shared sources. */

// packages/skin/src/model.ts
var NIGHT_TOKENS = {
  background: "#111214",
  surface: "#1b1d20",
  surfaceMuted: "#24272b",
  surfaceElevated: "#2b2e33",
  text: "#f5f7fa",
  textSecondary: "#c6cbd3",
  textTertiary: "#9299a5",
  border: "#343941",
  borderStrong: "#4b5360",
  accent: "#7167ff",
  accentHover: "#8c84ff",
  accentContrast: "#ffffff",
  success: "#32c979",
  warning: "#f5b942",
  danger: "#ff6464",
  backgroundOverlay: "#07080b",
  backgroundOpacity: 0.14
};
var DAY_TOKENS = {
  background: "#f5f7fb",
  surface: "#ffffff",
  surfaceMuted: "#edf1f7",
  surfaceElevated: "#ffffff",
  text: "#172033",
  textSecondary: "#4f5b70",
  textTertiary: "#5e6c80",
  border: "#d9e0eb",
  borderStrong: "#b7c1d2",
  accent: "#2563eb",
  accentHover: "#1d4ed8",
  accentContrast: "#ffffff",
  success: "#16804c",
  warning: "#a46200",
  danger: "#c03535",
  backgroundOverlay: "#ffffff",
  backgroundOpacity: 0.1
};
function normalizeFocus(focus) {
  return {
    x: clamp(focus?.x ?? 0.5, 0, 1),
    y: clamp(focus?.y ?? 0.5, 0, 1),
    scale: clamp(focus?.scale ?? 1, 1, 4)
  };
}
function clamp(value, minimum, maximum) {
  return Math.min(maximum, Math.max(minimum, Number.isFinite(value) ? value : minimum));
}

// packages/skin/src/crop.ts
var DESKTOP_CROP = { name: "desktop", width: 1600, height: 900 };
var MOBILE_CROP = { name: "mobile", width: 900, height: 1600 };
var MAX_INPUT_BYTES = 10 * 1024 * 1024;
var MAX_DECODED_PIXELS = 4e7;
var MAX_ORIGINAL_EDGE = 2048;
var PNG_SIGNATURE = [137, 80, 78, 71, 13, 10, 26, 10];
function calculateCoverCrop(source, target, focus) {
  validateDimensions(source, "\u6E90\u56FE\u7247");
  validateDimensions(target, "\u76EE\u6807\u56FE\u7247");
  const normalizedFocus = normalizeFocus(focus);
  const sourceRatio = source.width / source.height;
  const targetRatio = target.width / target.height;
  const baseWidth = sourceRatio > targetRatio ? source.height * targetRatio : source.width;
  const baseHeight = sourceRatio > targetRatio ? source.height : source.width / targetRatio;
  const sw = Math.min(source.width, baseWidth / normalizedFocus.scale);
  const sh = Math.min(source.height, baseHeight / normalizedFocus.scale);
  const maxX = source.width - sw;
  const maxY = source.height - sh;
  const sx = clamp2(normalizedFocus.x * source.width - sw / 2, 0, maxX);
  const sy = clamp2(normalizedFocus.y * source.height - sh / 2, 0, maxY);
  return { sx, sy, sw, sh };
}
function calculateContainSize(source, maxEdge = MAX_ORIGINAL_EDGE) {
  validateDimensions(source, "\u6E90\u56FE\u7247");
  if (!Number.isFinite(maxEdge) || maxEdge < 1) throw new Error("\u7F29\u7565\u56FE\u5C3A\u5BF8\u65E0\u6548");
  const scale = Math.min(1, maxEdge / Math.max(source.width, source.height));
  return {
    width: Math.max(1, Math.round(source.width * scale)),
    height: Math.max(1, Math.round(source.height * scale))
  };
}
function validateImageFile(file) {
  if (!file || typeof file.arrayBuffer !== "function") throw new Error("\u8BF7\u9009\u62E9\u56FE\u7247\u6587\u4EF6");
  if (!isSupportedMime(file.type)) throw new Error("\u4EC5\u652F\u6301 PNG\u3001JPEG \u6216 WebP \u56FE\u7247");
  if (file.size < 1) throw new Error("\u56FE\u7247\u6587\u4EF6\u4E3A\u7A7A");
  if (file.size > MAX_INPUT_BYTES) throw new Error("\u56FE\u7247\u5927\u5C0F\u4E0D\u80FD\u8D85\u8FC7 10 MiB");
}
async function inspectImageFile(file) {
  validateImageFile(file);
  return inspectImageBytes(new Uint8Array(await file.arrayBuffer()), file.type);
}
function inspectImageBytes(bytes, declaredMime) {
  const actualMime = sniffImageMime(bytes);
  if (!actualMime || actualMime !== declaredMime) {
    throw new Error("\u56FE\u7247\u5185\u5BB9\u4E0E\u6587\u4EF6\u7C7B\u578B\u4E0D\u5339\u914D");
  }
  let encoded;
  let orientation = 1;
  try {
    if (actualMime === "image/png") encoded = parsePngDimensions(bytes);
    else if (actualMime === "image/webp") encoded = parseWebpDimensions(bytes);
    else {
      const jpeg = parseJpegMetadata(bytes);
      encoded = jpeg.dimensions;
      orientation = jpeg.orientation;
    }
  } catch (error) {
    throw new Error("\u56FE\u7247\u6587\u4EF6\u5DF2\u635F\u574F\u6216\u683C\u5F0F\u4E0D\u53D7\u652F\u6301", { cause: error });
  }
  validateDecodedDimensions(encoded.width, encoded.height);
  const swapsAxes = orientation >= 5;
  return {
    mime: actualMime,
    orientation,
    encodedWidth: encoded.width,
    encodedHeight: encoded.height,
    width: swapsAxes ? encoded.height : encoded.width,
    height: swapsAxes ? encoded.width : encoded.height
  };
}
async function decodeImageFile(file, inspected) {
  const metadata = inspected ?? await inspectImageFile(file);
  try {
    if (typeof globalThis.createImageBitmap === "function") {
      const bitmap = await globalThis.createImageBitmap(file, { imageOrientation: "from-image" });
      validateDecodedDimensions(bitmap.width, bitmap.height);
      return decodedBitmap(bitmap, metadata.width, metadata.height);
    }
    if (typeof document === "undefined") throw new Error("\u5F53\u524D\u73AF\u5883\u6CA1\u6709\u53EF\u7528\u7684\u56FE\u7247\u89E3\u7801\u5668");
    const objectUrl = URL.createObjectURL(file);
    try {
      const image = await loadHtmlImage(objectUrl);
      validateDecodedDimensions(image.naturalWidth, image.naturalHeight);
      if (image.naturalWidth !== metadata.width || image.naturalHeight !== metadata.height) {
        throw new Error("\u6D4F\u89C8\u5668\u672A\u80FD\u6B63\u786E\u89E3\u6790\u56FE\u7247\u65B9\u5411");
      }
      return {
        source: image,
        width: image.naturalWidth,
        height: image.naturalHeight,
        close: () => URL.revokeObjectURL(objectUrl)
      };
    } catch (error) {
      URL.revokeObjectURL(objectUrl);
      throw error;
    }
  } catch (error) {
    throw new Error("\u56FE\u7247\u89E3\u7801\u5931\u8D25\u6216\u6587\u4EF6\u5DF2\u635F\u574F", { cause: error });
  }
}
async function renderImageCrop(source, sourceDimensions, target, focus) {
  const canvas = createRenderingCanvas(target.width, target.height);
  const context = get2dContext(canvas);
  const crop = calculateCoverCrop(sourceDimensions, target, focus);
  configureHighQualityScaling(context);
  context.drawImage(source, crop.sx, crop.sy, crop.sw, crop.sh, 0, 0, target.width, target.height);
  return canvasToBlob(canvas);
}
async function renderOriginalPreview(source, sourceDimensions, maxEdge = MAX_ORIGINAL_EDGE) {
  const target = calculateContainSize(sourceDimensions, maxEdge);
  const canvas = createRenderingCanvas(target.width, target.height);
  const context = get2dContext(canvas);
  configureHighQualityScaling(context);
  context.drawImage(source, 0, 0, target.width, target.height);
  return canvasToBlob(canvas);
}
function sampleImagePixels(source, sourceDimensions, maxEdge = 144) {
  const target = calculateContainSize(sourceDimensions, maxEdge);
  const canvas = createRenderingCanvas(target.width, target.height);
  const context = get2dContext(canvas, { willReadFrequently: true });
  configureHighQualityScaling(context);
  context.drawImage(source, 0, 0, target.width, target.height);
  return context.getImageData(0, 0, target.width, target.height).data;
}
function validateDecodedDimensions(width, height) {
  if (!Number.isInteger(width) || !Number.isInteger(height) || width < 1 || height < 1) {
    throw new Error("\u65E0\u6CD5\u8BFB\u53D6\u56FE\u7247\u5C3A\u5BF8");
  }
  if (width * height > MAX_DECODED_PIXELS) {
    throw new Error("\u56FE\u7247\u50CF\u7D20\u6570\u91CF\u4E0D\u80FD\u8D85\u8FC7 4000 \u4E07");
  }
}
function sniffImageMime(bytes) {
  if (PNG_SIGNATURE.every((value, index) => bytes[index] === value)) return "image/png";
  if (bytes[0] === 255 && bytes[1] === 216) return "image/jpeg";
  if (ascii(bytes, 0, 4) === "RIFF" && ascii(bytes, 8, 4) === "WEBP") return "image/webp";
  return null;
}
function parsePngDimensions(bytes) {
  if (bytes.length < 33 || ascii(bytes, 12, 4) !== "IHDR" || readUint32(bytes, 8, false) !== 13) {
    throw new Error("PNG \u7F3A\u5C11\u6709\u6548 IHDR");
  }
  return { width: readUint32(bytes, 16, false), height: readUint32(bytes, 20, false) };
}
function parseWebpDimensions(bytes) {
  let offset = 12;
  while (offset + 8 <= bytes.length) {
    const chunkType = ascii(bytes, offset, 4);
    const chunkSize = readUint32(bytes, offset + 4, true);
    const dataOffset = offset + 8;
    if (dataOffset + chunkSize > bytes.length) throw new Error("WebP \u6570\u636E\u5757\u4E0D\u5B8C\u6574");
    if (chunkType === "VP8X") {
      if (chunkSize < 10) throw new Error("WebP VP8X \u6570\u636E\u5757\u65E0\u6548");
      return {
        width: 1 + readUint24(bytes, dataOffset + 4),
        height: 1 + readUint24(bytes, dataOffset + 7)
      };
    }
    if (chunkType === "VP8 ") {
      if (chunkSize < 10 || bytes[dataOffset + 3] !== 157 || bytes[dataOffset + 4] !== 1 || bytes[dataOffset + 5] !== 42) {
        throw new Error("WebP VP8 \u5E27\u5934\u65E0\u6548");
      }
      return {
        width: readUint16(bytes, dataOffset + 6, true) & 16383,
        height: readUint16(bytes, dataOffset + 8, true) & 16383
      };
    }
    if (chunkType === "VP8L") {
      if (chunkSize < 5 || bytes[dataOffset] !== 47) throw new Error("WebP VP8L \u5E27\u5934\u65E0\u6548");
      const b1 = bytes[dataOffset + 1] ?? 0;
      const b2 = bytes[dataOffset + 2] ?? 0;
      const b3 = bytes[dataOffset + 3] ?? 0;
      const b4 = bytes[dataOffset + 4] ?? 0;
      return {
        width: 1 + b1 + ((b2 & 63) << 8),
        height: 1 + ((b2 & 192) >> 6) + (b3 << 2) + ((b4 & 15) << 10)
      };
    }
    offset = dataOffset + chunkSize + chunkSize % 2;
  }
  throw new Error("WebP \u7F3A\u5C11\u56FE\u50CF\u5E27");
}
function parseJpegMetadata(bytes) {
  let offset = 2;
  let dimensions;
  let orientation = 1;
  while (offset < bytes.length) {
    while (bytes[offset] === 255) offset += 1;
    const marker = bytes[offset];
    offset += 1;
    if (marker === void 0 || marker === 217 || marker === 218) break;
    if (marker === 0 || marker === 216 || marker >= 208 && marker <= 215) continue;
    if (offset + 2 > bytes.length) throw new Error("JPEG \u6570\u636E\u6BB5\u4E0D\u5B8C\u6574");
    const segmentLength = readUint16(bytes, offset, false);
    if (segmentLength < 2 || offset + segmentLength > bytes.length) throw new Error("JPEG \u6570\u636E\u6BB5\u957F\u5EA6\u65E0\u6548");
    const segmentStart = offset + 2;
    const segmentEnd = offset + segmentLength;
    if (marker === 225) orientation = parseExifOrientation(bytes, segmentStart, segmentEnd) ?? orientation;
    if (isStartOfFrame(marker)) {
      if (segmentStart + 5 > segmentEnd) throw new Error("JPEG SOF \u6570\u636E\u6BB5\u65E0\u6548");
      dimensions = {
        height: readUint16(bytes, segmentStart + 1, false),
        width: readUint16(bytes, segmentStart + 3, false)
      };
    }
    offset = segmentEnd;
  }
  if (!dimensions) throw new Error("JPEG \u7F3A\u5C11\u5C3A\u5BF8\u4FE1\u606F");
  return { dimensions, orientation };
}
function parseExifOrientation(bytes, start, end) {
  if (end - start < 14 || ascii(bytes, start, 6) !== "Exif\0\0") return void 0;
  const tiff = start + 6;
  const byteOrder = ascii(bytes, tiff, 2);
  const littleEndian = byteOrder === "II";
  if (!littleEndian && byteOrder !== "MM") return void 0;
  if (readUint16(bytes, tiff + 2, littleEndian) !== 42) return void 0;
  const ifdOffset = readUint32(bytes, tiff + 4, littleEndian);
  const directory = tiff + ifdOffset;
  if (directory + 2 > end) return void 0;
  const entryCount = readUint16(bytes, directory, littleEndian);
  for (let index = 0; index < entryCount; index += 1) {
    const entry = directory + 2 + index * 12;
    if (entry + 12 > end) return void 0;
    if (readUint16(bytes, entry, littleEndian) !== 274) continue;
    const type = readUint16(bytes, entry + 2, littleEndian);
    const count = readUint32(bytes, entry + 4, littleEndian);
    if (type !== 3 || count !== 1) return void 0;
    const value = readUint16(bytes, entry + 8, littleEndian);
    return value >= 1 && value <= 8 ? value : void 0;
  }
  return void 0;
}
function isStartOfFrame(marker) {
  return marker >= 192 && marker <= 207 && ![196, 200, 204].includes(marker);
}
function decodedBitmap(bitmap, width, height) {
  if (bitmap.width !== width || bitmap.height !== height) {
    bitmap.close();
    throw new Error("\u56FE\u7247\u89E3\u7801\u540E\u7684\u5C3A\u5BF8\u4E0E\u6587\u4EF6\u5934\u4E0D\u4E00\u81F4");
  }
  return { source: bitmap, width, height, close: () => bitmap.close() };
}
function createRenderingCanvas(width, height) {
  if (typeof OffscreenCanvas !== "undefined") return new OffscreenCanvas(width, height);
  if (typeof document === "undefined") throw new Error("\u5F53\u524D\u73AF\u5883\u6CA1\u6709 Canvas \u80FD\u529B");
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  return canvas;
}
function get2dContext(canvas, options) {
  const context = canvas.getContext("2d", options);
  if (!context) throw new Error("\u6D4F\u89C8\u5668\u4E0D\u652F\u6301 2D Canvas");
  return context;
}
function configureHighQualityScaling(context) {
  context.imageSmoothingEnabled = true;
  context.imageSmoothingQuality = "high";
}
async function canvasToBlob(canvas) {
  if ("convertToBlob" in canvas) {
    return canvas.convertToBlob({ type: "image/webp", quality: 0.86 });
  }
  return new Promise((resolve, reject) => {
    canvas.toBlob(
      (blob) => blob ? resolve(blob) : reject(new Error("\u65E0\u6CD5\u751F\u6210\u56FE\u7247\u9884\u89C8")),
      "image/webp",
      0.86
    );
  });
}
function loadHtmlImage(source) {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error("\u56FE\u7247\u89E3\u7801\u5931\u8D25"));
    image.src = source;
  });
}
function readUint16(bytes, offset, littleEndian) {
  ensureRange(bytes, offset, 2);
  return new DataView(bytes.buffer, bytes.byteOffset + offset, 2).getUint16(0, littleEndian);
}
function readUint24(bytes, offset) {
  ensureRange(bytes, offset, 3);
  return (bytes[offset] ?? 0) | (bytes[offset + 1] ?? 0) << 8 | (bytes[offset + 2] ?? 0) << 16;
}
function readUint32(bytes, offset, littleEndian) {
  ensureRange(bytes, offset, 4);
  return new DataView(bytes.buffer, bytes.byteOffset + offset, 4).getUint32(0, littleEndian);
}
function ensureRange(bytes, offset, length) {
  if (!Number.isInteger(offset) || offset < 0 || offset + length > bytes.length) throw new Error("\u56FE\u7247\u6570\u636E\u4E0D\u5B8C\u6574");
}
function ascii(bytes, offset, length) {
  if (offset < 0 || offset + length > bytes.length) return "";
  let result = "";
  for (let index = offset; index < offset + length; index += 1) result += String.fromCharCode(bytes[index] ?? 0);
  return result;
}
function isSupportedMime(value) {
  return value === "image/png" || value === "image/jpeg" || value === "image/webp";
}
function validateDimensions(value, label) {
  if (!Number.isFinite(value.width) || !Number.isFinite(value.height) || value.width <= 0 || value.height <= 0) {
    throw new Error(`${label}\u5C3A\u5BF8\u65E0\u6548`);
  }
}
function clamp2(value, minimum, maximum) {
  return Math.min(maximum, Math.max(minimum, value));
}

// packages/skin/src/palette.ts
var BUCKET_SIZE = 24;
var MIN_ALPHA = 32;
var BLACK = { r: 17, g: 18, b: 20 };
var WHITE = { r: 255, g: 255, b: 255 };
function extractPalette(pixels, maxColors = 6) {
  if (pixels.length % 4 !== 0) {
    throw new Error("\u56FE\u7247\u50CF\u7D20\u6570\u636E\u5FC5\u987B\u4F7F\u7528 RGBA \u683C\u5F0F");
  }
  const buckets = /* @__PURE__ */ new Map();
  for (let offset = 0; offset < pixels.length; offset += 4) {
    const alpha = pixels[offset + 3] ?? 255;
    if (alpha < MIN_ALPHA) continue;
    const r = pixels[offset] ?? 0;
    const g = pixels[offset + 1] ?? 0;
    const b = pixels[offset + 2] ?? 0;
    const key = bucketKey(r, g, b);
    const existing = buckets.get(key);
    if (existing) {
      existing.r += r;
      existing.g += g;
      existing.b += b;
      existing.count += 1;
    } else {
      buckets.set(key, { r, g, b, count: 1 });
    }
  }
  const colors = [...buckets.values()].map(({ r, g, b, count }) => {
    const color = { r: r / count, g: g / count, b: b / count };
    const { s, l } = rgbToHsl(color);
    const saturationWeight = 0.65 + s * 0.85;
    const midToneWeight = 0.55 + (1 - Math.abs(l - 0.5) * 1.35);
    return { ...color, count, score: count * saturationWeight * midToneWeight };
  }).sort((left, right) => comparePaletteColors(left, right));
  const selected = [];
  for (const color of colors) {
    if (selected.every((existing) => colorDistance(existing, color) >= 0.12)) {
      selected.push(color);
    }
    if (selected.length >= Math.max(1, maxColors)) break;
  }
  return selected.length > 0 ? selected : [{ r: 128, g: 128, b: 128, count: 1, score: 1 }];
}
function generateSkinPalette(palette) {
  const colors = palette.length > 0 ? palette : extractPalette(new Uint8Array([128, 128, 128, 255]));
  const average = weightedAverage(colors);
  const tone = weightedLuminance(colors) < 0.46 ? "dark" : "light";
  const accent = chooseAccent(colors, average);
  const tokens = createSemanticTokens(accent, average, tone);
  return { tone, colors, tokens };
}
function createSemanticTokens(accent, average, tone) {
  const background = tone === "dark" ? rgbToHex(mix(average, { r: 5, g: 7, b: 12 }, 0.86)) : rgbToHex(mix(average, { r: 248, g: 250, b: 253 }, 0.94));
  const surface = tone === "dark" ? rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.075)) : rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.7));
  const surfaceMuted = tone === "dark" ? rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.14)) : rgbToHex(mix(hexToRgb(background), { r: 20, g: 35, b: 60 }, 0.06));
  const surfaceElevated = tone === "dark" ? rgbToHex(mix(hexToRgb(surface), { r: 255, g: 255, b: 255 }, 0.08)) : "#ffffff";
  const textSurfaces = [background, surface, surfaceMuted, surfaceElevated].map(hexToRgb);
  const text = rgbToHex(ensureContrastAcross(
    hexToRgb(tone === "dark" ? NIGHT_TOKENS.text : DAY_TOKENS.text),
    textSurfaces,
    4.5
  ));
  const textSecondary = rgbToHex(ensureContrastAcross(
    hexToRgb(tone === "dark" ? NIGHT_TOKENS.textSecondary : DAY_TOKENS.textSecondary),
    textSurfaces,
    4.5
  ));
  const textTertiary = tone === "dark" ? "#9299a5" : "#718096";
  const border = tone === "dark" ? rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.17)) : rgbToHex(mix(hexToRgb(background), { r: 50, g: 70, b: 110 }, 0.2));
  const borderStrong = tone === "dark" ? rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.28)) : rgbToHex(mix(hexToRgb(background), { r: 50, g: 70, b: 110 }, 0.34));
  const accentColor = ensureContrastAcross(accent, [hexToRgb(surface)], 3);
  const hoverCandidate = adjustLightness(accentColor, tone === "dark" ? 0.12 : -0.12);
  const accentHoverColor = ensureContrastAcross(hoverCandidate, [hexToRgb(surface)], 3);
  const accentContrastColor = tone === "dark" ? BLACK : WHITE;
  const buttonBackgrounds = [accentContrastColor, hexToRgb(surface)];
  const safeAccentColor = ensureContrastAcross(accentColor, buttonBackgrounds, 4.5);
  const safeAccentHoverColor = ensureContrastAcross(accentHoverColor, buttonBackgrounds, 4.5);
  return {
    background,
    surface,
    surfaceMuted,
    surfaceElevated,
    text,
    textSecondary,
    textTertiary,
    border,
    borderStrong,
    accent: rgbToHex(safeAccentColor),
    accentHover: rgbToHex(safeAccentHoverColor),
    accentContrast: rgbToHex(accentContrastColor),
    success: tone === "dark" ? "#32c979" : "#16804c",
    warning: tone === "dark" ? "#f5b942" : "#a46200",
    danger: tone === "dark" ? "#ff6464" : "#c03535",
    backgroundOverlay: tone === "dark" ? "#07080b" : "#ffffff",
    backgroundOpacity: 0.14
  };
}
function relativeLuminance(color) {
  const channels = [color.r, color.g, color.b].map((channel) => {
    const value = clamp01(channel / 255);
    return value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
}
function contrastRatio(first, second) {
  const lighter = Math.max(relativeLuminance(first), relativeLuminance(second));
  const darker = Math.min(relativeLuminance(first), relativeLuminance(second));
  return (lighter + 0.05) / (darker + 0.05);
}
function rgbToHex(color) {
  return `#${[color.r, color.g, color.b].map((channel) => Math.round(clamp3(channel, 0, 255)).toString(16).padStart(2, "0")).join("")}`;
}
function hexToRgb(value) {
  const normalized = value.replace(/^#/, "");
  if (!/^[0-9a-f]{6}$/i.test(normalized)) throw new Error(`\u65E0\u6548\u989C\u8272\u503C\uFF1A${value}`);
  return {
    r: Number.parseInt(normalized.slice(0, 2), 16),
    g: Number.parseInt(normalized.slice(2, 4), 16),
    b: Number.parseInt(normalized.slice(4, 6), 16)
  };
}
function bucketKey(r, g, b) {
  return (Math.floor(r / BUCKET_SIZE) & 255) << 16 | (Math.floor(g / BUCKET_SIZE) & 255) << 8 | Math.floor(b / BUCKET_SIZE) & 255;
}
function colorDistance(first, second) {
  return Math.sqrt(
    ((first.r - second.r) / 255) ** 2 + ((first.g - second.g) / 255) ** 2 + ((first.b - second.b) / 255) ** 2
  );
}
function weightedAverage(colors) {
  const total = colors.reduce((sum, color) => sum + color.count, 0) || 1;
  return colors.reduce(
    (result, color) => ({
      r: result.r + color.r * color.count / total,
      g: result.g + color.g * color.count / total,
      b: result.b + color.b * color.count / total
    }),
    { r: 0, g: 0, b: 0 }
  );
}
function weightedLuminance(colors) {
  const total = colors.reduce((sum, color) => sum + color.count, 0) || 1;
  return colors.reduce((sum, color) => sum + relativeLuminance(color) * color.count / total, 0);
}
function chooseAccent(colors, fallback) {
  return colors.slice().sort((left, right) => {
    const saturationDelta = rgbToHsl(right).s - rgbToHsl(left).s;
    return saturationDelta || comparePaletteColors(left, right);
  })[0] ?? fallback;
}
function ensureContrastAcross(color, backgrounds, minimum) {
  const quantizedColor = quantizeRgb(color);
  if (backgrounds.every((background) => contrastRatio(quantizedColor, background) >= minimum)) return quantizedColor;
  const { h, s, l } = rgbToHsl(quantizedColor);
  const candidates = [BLACK, WHITE];
  for (let step = 0; step <= 50; step += 1) candidates.push(hslToRgb({ h, s, l: step / 50 }));
  return candidates.map(quantizeRgb).filter((candidate) => backgrounds.every((background) => contrastRatio(candidate, background) >= minimum)).sort((left, right) => Math.abs(rgbToHsl(left).l - l) - Math.abs(rgbToHsl(right).l - l))[0] ?? (minimumContrast(WHITE, backgrounds) >= minimumContrast(BLACK, backgrounds) ? WHITE : BLACK);
}
function quantizeRgb(color) {
  return {
    r: Math.round(clamp3(color.r, 0, 255)),
    g: Math.round(clamp3(color.g, 0, 255)),
    b: Math.round(clamp3(color.b, 0, 255))
  };
}
function minimumContrast(color, backgrounds) {
  return Math.min(...backgrounds.map((background) => contrastRatio(color, background)));
}
function comparePaletteColors(left, right) {
  return right.score - left.score || right.count - left.count || left.r - right.r || left.g - right.g || left.b - right.b;
}
function adjustLightness(color, delta) {
  const hsl = rgbToHsl(color);
  return hslToRgb({ ...hsl, l: clamp01(hsl.l + delta) });
}
function mix(first, second, amount) {
  const weight = clamp01(amount);
  return {
    r: first.r * (1 - weight) + second.r * weight,
    g: first.g * (1 - weight) + second.g * weight,
    b: first.b * (1 - weight) + second.b * weight
  };
}
function rgbToHsl(color) {
  const r = clamp01(color.r / 255);
  const g = clamp01(color.g / 255);
  const b = clamp01(color.b / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const delta = max - min;
  let h = 0;
  if (delta !== 0) {
    if (max === r) h = (g - b) / delta % 6;
    else if (max === g) h = (b - r) / delta + 2;
    else h = (r - g) / delta + 4;
    h /= 6;
    if (h < 0) h += 1;
  }
  const l = (max + min) / 2;
  const s = delta === 0 ? 0 : delta / (1 - Math.abs(2 * l - 1));
  return { h, s, l };
}
function hslToRgb(value) {
  const { h, s, l } = value;
  const chroma = (1 - Math.abs(2 * l - 1)) * s;
  const section = (h % 1 + 1) % 1 * 6;
  const x = chroma * (1 - Math.abs(section % 2 - 1));
  const match = l - chroma / 2;
  const [r, g, b] = section < 1 ? [chroma, x, 0] : section < 2 ? [x, chroma, 0] : section < 3 ? [0, chroma, x] : section < 4 ? [0, x, chroma] : section < 5 ? [x, 0, chroma] : [chroma, 0, x];
  return { r: (r + match) * 255, g: (g + match) * 255, b: (b + match) * 255 };
}
function clamp3(value, minimum, maximum) {
  return Math.min(maximum, Math.max(minimum, value));
}
function clamp01(value) {
  return clamp3(value, 0, 1);
}

// packages/skin/src/image-processor.ts
async function processSkinImageOnCurrentThread(file, focus, inspected) {
  const metadata = inspected ?? await inspectImageFile(file);
  const normalizedFocus = normalizeFocus(focus);
  const decoded = await decodeImageFile(file, metadata);
  try {
    const dimensions = { width: decoded.width, height: decoded.height };
    const generated = generateSkinPalette(extractPalette(sampleImagePixels(decoded.source, dimensions)));
    const readability = calculateReadability(generated.tokens);
    const [original, desktop, mobile] = await Promise.all([
      renderOriginalPreview(decoded.source, dimensions),
      renderImageCrop(decoded.source, dimensions, DESKTOP_CROP, normalizedFocus),
      renderImageCrop(decoded.source, dimensions, MOBILE_CROP, normalizedFocus)
    ]);
    return {
      tokens: generated.tokens,
      tone: generated.tone,
      focus: normalizedFocus,
      readability,
      original,
      desktop,
      mobile,
      source: {
        mime: metadata.mime,
        byteLength: file.size,
        width: metadata.width,
        height: metadata.height
      }
    };
  } finally {
    decoded.close();
  }
}
function calculateReadability(tokens) {
  const surface = hexToRgb(tokens.surface);
  const text = contrastRatio(hexToRgb(tokens.text), surface);
  const secondary = contrastRatio(hexToRgb(tokens.textSecondary), surface);
  const accent = contrastRatio(hexToRgb(tokens.accentContrast), hexToRgb(tokens.accent));
  return { text, secondary, accent, passed: text >= 4.5 && secondary >= 4.5 && accent >= 4.5 };
}

// packages/skin/src/image-worker.ts
var workerScope = globalThis;
workerScope.onmessage = (event) => {
  const { id, file, focus } = event.data;
  void processSkinImageOnCurrentThread(file, focus).then((result) => workerScope.postMessage({ id, ok: true, result })).catch((error) => workerScope.postMessage({
    id,
    ok: false,
    error: error instanceof Error ? error.message : "\u56FE\u7247\u5904\u7406\u5931\u8D25"
  }));
};
