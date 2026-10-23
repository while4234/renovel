import { normalizeFocus, type SkinFocus } from "./model.ts";

export interface ImageDimensions {
  width: number;
  height: number;
}

export interface CropTarget extends ImageDimensions {
  name: "desktop" | "mobile" | "custom";
}

export interface CropRect {
  sx: number;
  sy: number;
  sw: number;
  sh: number;
}

export type SupportedImageMime = "image/png" | "image/jpeg" | "image/webp";
export type ExifOrientation = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;

export interface InspectedImage extends ImageDimensions {
  encodedWidth: number;
  encodedHeight: number;
  mime: SupportedImageMime;
  orientation: ExifOrientation;
}

export interface DecodedImage {
  source: CanvasImageSource;
  width: number;
  height: number;
  close(): void;
}

type RenderingCanvas = HTMLCanvasElement | OffscreenCanvas;
type RenderingContext = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

export const DESKTOP_CROP: CropTarget = { name: "desktop", width: 1600, height: 900 };
export const MOBILE_CROP: CropTarget = { name: "mobile", width: 900, height: 1600 };

export const MAX_INPUT_BYTES = 10 * 1024 * 1024;
export const MAX_DECODED_PIXELS = 40_000_000;
export const MAX_ORIGINAL_EDGE = 2048;

const PNG_SIGNATURE = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a] as const;

export function calculateCoverCrop(
  source: ImageDimensions,
  target: ImageDimensions,
  focus?: Partial<SkinFocus>,
): CropRect {
  validateDimensions(source, "源图片");
  validateDimensions(target, "目标图片");
  const normalizedFocus = normalizeFocus(focus);
  const sourceRatio = source.width / source.height;
  const targetRatio = target.width / target.height;
  const baseWidth = sourceRatio > targetRatio ? source.height * targetRatio : source.width;
  const baseHeight = sourceRatio > targetRatio ? source.height : source.width / targetRatio;
  const sw = Math.min(source.width, baseWidth / normalizedFocus.scale);
  const sh = Math.min(source.height, baseHeight / normalizedFocus.scale);
  const maxX = source.width - sw;
  const maxY = source.height - sh;
  const sx = clamp(normalizedFocus.x * source.width - sw / 2, 0, maxX);
  const sy = clamp(normalizedFocus.y * source.height - sh / 2, 0, maxY);
  return { sx, sy, sw, sh };
}

export function calculateContainSize(source: ImageDimensions, maxEdge = MAX_ORIGINAL_EDGE): ImageDimensions {
  validateDimensions(source, "源图片");
  if (!Number.isFinite(maxEdge) || maxEdge < 1) throw new Error("缩略图尺寸无效");
  const scale = Math.min(1, maxEdge / Math.max(source.width, source.height));
  return {
    width: Math.max(1, Math.round(source.width * scale)),
    height: Math.max(1, Math.round(source.height * scale)),
  };
}

export function validateImageFile(file: File): void {
  if (!file || typeof file.arrayBuffer !== "function") throw new Error("请选择图片文件");
  if (!isSupportedMime(file.type)) throw new Error("仅支持 PNG、JPEG 或 WebP 图片");
  if (file.size < 1) throw new Error("图片文件为空");
  if (file.size > MAX_INPUT_BYTES) throw new Error("图片大小不能超过 10 MiB");
}

export async function inspectImageFile(file: File): Promise<InspectedImage> {
  validateImageFile(file);
  return inspectImageBytes(new Uint8Array(await file.arrayBuffer()), file.type);
}

export function inspectImageBytes(bytes: Uint8Array, declaredMime: string): InspectedImage {
  const actualMime = sniffImageMime(bytes);
  if (!actualMime || actualMime !== declaredMime) {
    throw new Error("图片内容与文件类型不匹配");
  }

  let encoded: ImageDimensions;
  let orientation: ExifOrientation = 1;
  try {
    if (actualMime === "image/png") encoded = parsePngDimensions(bytes);
    else if (actualMime === "image/webp") encoded = parseWebpDimensions(bytes);
    else {
      const jpeg = parseJpegMetadata(bytes);
      encoded = jpeg.dimensions;
      orientation = jpeg.orientation;
    }
  } catch (error) {
    throw new Error("图片文件已损坏或格式不受支持", { cause: error });
  }

  validateDecodedDimensions(encoded.width, encoded.height);
  const swapsAxes = orientation >= 5;
  return {
    mime: actualMime,
    orientation,
    encodedWidth: encoded.width,
    encodedHeight: encoded.height,
    width: swapsAxes ? encoded.height : encoded.width,
    height: swapsAxes ? encoded.width : encoded.height,
  };
}

export async function decodeImageFile(file: File, inspected?: InspectedImage): Promise<DecodedImage> {
  const metadata = inspected ?? await inspectImageFile(file);
  try {
    if (typeof globalThis.createImageBitmap === "function") {
      const bitmap = await globalThis.createImageBitmap(file, { imageOrientation: "from-image" });
      validateDecodedDimensions(bitmap.width, bitmap.height);
      return decodedBitmap(bitmap, metadata.width, metadata.height);
    }

    if (typeof document === "undefined") throw new Error("当前环境没有可用的图片解码器");
    const objectUrl = URL.createObjectURL(file);
    try {
      const image = await loadHtmlImage(objectUrl);
      validateDecodedDimensions(image.naturalWidth, image.naturalHeight);
      if (image.naturalWidth !== metadata.width || image.naturalHeight !== metadata.height) {
        throw new Error("浏览器未能正确解析图片方向");
      }
      return {
        source: image,
        width: image.naturalWidth,
        height: image.naturalHeight,
        close: () => URL.revokeObjectURL(objectUrl),
      };
    } catch (error) {
      URL.revokeObjectURL(objectUrl);
      throw error;
    }
  } catch (error) {
    throw new Error("图片解码失败或文件已损坏", { cause: error });
  }
}

export async function renderImageCrop(
  source: CanvasImageSource,
  sourceDimensions: ImageDimensions,
  target: CropTarget,
  focus?: Partial<SkinFocus>,
): Promise<Blob> {
  const canvas = createRenderingCanvas(target.width, target.height);
  const context = get2dContext(canvas);
  const crop = calculateCoverCrop(sourceDimensions, target, focus);
  configureHighQualityScaling(context);
  context.drawImage(source, crop.sx, crop.sy, crop.sw, crop.sh, 0, 0, target.width, target.height);
  return canvasToBlob(canvas);
}

export async function renderOriginalPreview(
  source: CanvasImageSource,
  sourceDimensions: ImageDimensions,
  maxEdge = MAX_ORIGINAL_EDGE,
): Promise<Blob> {
  const target = calculateContainSize(sourceDimensions, maxEdge);
  const canvas = createRenderingCanvas(target.width, target.height);
  const context = get2dContext(canvas);
  configureHighQualityScaling(context);
  context.drawImage(source, 0, 0, target.width, target.height);
  return canvasToBlob(canvas);
}

export function sampleImagePixels(
  source: CanvasImageSource,
  sourceDimensions: ImageDimensions,
  maxEdge = 144,
): Uint8ClampedArray {
  const target = calculateContainSize(sourceDimensions, maxEdge);
  const canvas = createRenderingCanvas(target.width, target.height);
  const context = get2dContext(canvas, { willReadFrequently: true });
  configureHighQualityScaling(context);
  context.drawImage(source, 0, 0, target.width, target.height);
  return context.getImageData(0, 0, target.width, target.height).data;
}

export function validateDecodedDimensions(width: number, height: number): void {
  if (!Number.isInteger(width) || !Number.isInteger(height) || width < 1 || height < 1) {
    throw new Error("无法读取图片尺寸");
  }
  if (width * height > MAX_DECODED_PIXELS) {
    throw new Error("图片像素数量不能超过 4000 万");
  }
}

export function sniffImageMime(bytes: Uint8Array): SupportedImageMime | null {
  if (PNG_SIGNATURE.every((value, index) => bytes[index] === value)) return "image/png";
  if (bytes[0] === 0xff && bytes[1] === 0xd8) return "image/jpeg";
  if (ascii(bytes, 0, 4) === "RIFF" && ascii(bytes, 8, 4) === "WEBP") return "image/webp";
  return null;
}

function parsePngDimensions(bytes: Uint8Array): ImageDimensions {
  if (bytes.length < 33 || ascii(bytes, 12, 4) !== "IHDR" || readUint32(bytes, 8, false) !== 13) {
    throw new Error("PNG 缺少有效 IHDR");
  }
  return { width: readUint32(bytes, 16, false), height: readUint32(bytes, 20, false) };
}

function parseWebpDimensions(bytes: Uint8Array): ImageDimensions {
  let offset = 12;
  while (offset + 8 <= bytes.length) {
    const chunkType = ascii(bytes, offset, 4);
    const chunkSize = readUint32(bytes, offset + 4, true);
    const dataOffset = offset + 8;
    if (dataOffset + chunkSize > bytes.length) throw new Error("WebP 数据块不完整");

    if (chunkType === "VP8X") {
      if (chunkSize < 10) throw new Error("WebP VP8X 数据块无效");
      return {
        width: 1 + readUint24(bytes, dataOffset + 4),
        height: 1 + readUint24(bytes, dataOffset + 7),
      };
    }
    if (chunkType === "VP8 ") {
      if (chunkSize < 10 || bytes[dataOffset + 3] !== 0x9d || bytes[dataOffset + 4] !== 0x01 || bytes[dataOffset + 5] !== 0x2a) {
        throw new Error("WebP VP8 帧头无效");
      }
      return {
        width: readUint16(bytes, dataOffset + 6, true) & 0x3fff,
        height: readUint16(bytes, dataOffset + 8, true) & 0x3fff,
      };
    }
    if (chunkType === "VP8L") {
      if (chunkSize < 5 || bytes[dataOffset] !== 0x2f) throw new Error("WebP VP8L 帧头无效");
      const b1 = bytes[dataOffset + 1] ?? 0;
      const b2 = bytes[dataOffset + 2] ?? 0;
      const b3 = bytes[dataOffset + 3] ?? 0;
      const b4 = bytes[dataOffset + 4] ?? 0;
      return {
        width: 1 + b1 + ((b2 & 0x3f) << 8),
        height: 1 + ((b2 & 0xc0) >> 6) + (b3 << 2) + ((b4 & 0x0f) << 10),
      };
    }
    offset = dataOffset + chunkSize + (chunkSize % 2);
  }
  throw new Error("WebP 缺少图像帧");
}

function parseJpegMetadata(bytes: Uint8Array): { dimensions: ImageDimensions; orientation: ExifOrientation } {
  let offset = 2;
  let dimensions: ImageDimensions | undefined;
  let orientation: ExifOrientation = 1;

  while (offset < bytes.length) {
    while (bytes[offset] === 0xff) offset += 1;
    const marker = bytes[offset];
    offset += 1;
    if (marker === undefined || marker === 0xd9 || marker === 0xda) break;
    if (marker === 0x00 || marker === 0xd8 || (marker >= 0xd0 && marker <= 0xd7)) continue;
    if (offset + 2 > bytes.length) throw new Error("JPEG 数据段不完整");
    const segmentLength = readUint16(bytes, offset, false);
    if (segmentLength < 2 || offset + segmentLength > bytes.length) throw new Error("JPEG 数据段长度无效");
    const segmentStart = offset + 2;
    const segmentEnd = offset + segmentLength;

    if (marker === 0xe1) orientation = parseExifOrientation(bytes, segmentStart, segmentEnd) ?? orientation;
    if (isStartOfFrame(marker)) {
      if (segmentStart + 5 > segmentEnd) throw new Error("JPEG SOF 数据段无效");
      dimensions = {
        height: readUint16(bytes, segmentStart + 1, false),
        width: readUint16(bytes, segmentStart + 3, false),
      };
    }
    offset = segmentEnd;
  }

  if (!dimensions) throw new Error("JPEG 缺少尺寸信息");
  return { dimensions, orientation };
}

function parseExifOrientation(bytes: Uint8Array, start: number, end: number): ExifOrientation | undefined {
  if (end - start < 14 || ascii(bytes, start, 6) !== "Exif\0\0") return undefined;
  const tiff = start + 6;
  const byteOrder = ascii(bytes, tiff, 2);
  const littleEndian = byteOrder === "II";
  if (!littleEndian && byteOrder !== "MM") return undefined;
  if (readUint16(bytes, tiff + 2, littleEndian) !== 42) return undefined;
  const ifdOffset = readUint32(bytes, tiff + 4, littleEndian);
  const directory = tiff + ifdOffset;
  if (directory + 2 > end) return undefined;
  const entryCount = readUint16(bytes, directory, littleEndian);
  for (let index = 0; index < entryCount; index += 1) {
    const entry = directory + 2 + index * 12;
    if (entry + 12 > end) return undefined;
    if (readUint16(bytes, entry, littleEndian) !== 0x0112) continue;
    const type = readUint16(bytes, entry + 2, littleEndian);
    const count = readUint32(bytes, entry + 4, littleEndian);
    if (type !== 3 || count !== 1) return undefined;
    const value = readUint16(bytes, entry + 8, littleEndian);
    return value >= 1 && value <= 8 ? value as ExifOrientation : undefined;
  }
  return undefined;
}

function isStartOfFrame(marker: number): boolean {
  return marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker);
}

function decodedBitmap(bitmap: ImageBitmap, width: number, height: number): DecodedImage {
  if (bitmap.width !== width || bitmap.height !== height) {
    bitmap.close();
    throw new Error("图片解码后的尺寸与文件头不一致");
  }
  return { source: bitmap, width, height, close: () => bitmap.close() };
}

function createRenderingCanvas(width: number, height: number): RenderingCanvas {
  if (typeof OffscreenCanvas !== "undefined") return new OffscreenCanvas(width, height);
  if (typeof document === "undefined") throw new Error("当前环境没有 Canvas 能力");
  const canvas = document.createElement("canvas");
  canvas.width = width;
  canvas.height = height;
  return canvas;
}

function get2dContext(canvas: RenderingCanvas, options?: CanvasRenderingContext2DSettings): RenderingContext {
  const context = canvas.getContext("2d", options) as RenderingContext | null;
  if (!context) throw new Error("浏览器不支持 2D Canvas");
  return context;
}

function configureHighQualityScaling(context: RenderingContext): void {
  context.imageSmoothingEnabled = true;
  context.imageSmoothingQuality = "high";
}

async function canvasToBlob(canvas: RenderingCanvas): Promise<Blob> {
  if ("convertToBlob" in canvas) {
    return canvas.convertToBlob({ type: "image/webp", quality: 0.86 });
  }
  return new Promise<Blob>((resolve, reject) => {
    canvas.toBlob(
      (blob: Blob | null) => (blob ? resolve(blob) : reject(new Error("无法生成图片预览"))),
      "image/webp",
      0.86,
    );
  });
}

function loadHtmlImage(source: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error("图片解码失败"));
    image.src = source;
  });
}

function readUint16(bytes: Uint8Array, offset: number, littleEndian: boolean): number {
  ensureRange(bytes, offset, 2);
  return new DataView(bytes.buffer, bytes.byteOffset + offset, 2).getUint16(0, littleEndian);
}

function readUint24(bytes: Uint8Array, offset: number): number {
  ensureRange(bytes, offset, 3);
  return (bytes[offset] ?? 0) | ((bytes[offset + 1] ?? 0) << 8) | ((bytes[offset + 2] ?? 0) << 16);
}

function readUint32(bytes: Uint8Array, offset: number, littleEndian: boolean): number {
  ensureRange(bytes, offset, 4);
  return new DataView(bytes.buffer, bytes.byteOffset + offset, 4).getUint32(0, littleEndian);
}

function ensureRange(bytes: Uint8Array, offset: number, length: number): void {
  if (!Number.isInteger(offset) || offset < 0 || offset + length > bytes.length) throw new Error("图片数据不完整");
}

function ascii(bytes: Uint8Array, offset: number, length: number): string {
  if (offset < 0 || offset + length > bytes.length) return "";
  let result = "";
  for (let index = offset; index < offset + length; index += 1) result += String.fromCharCode(bytes[index] ?? 0);
  return result;
}

function isSupportedMime(value: string): value is SupportedImageMime {
  return value === "image/png" || value === "image/jpeg" || value === "image/webp";
}

function validateDimensions(value: ImageDimensions, label: string): void {
  if (!Number.isFinite(value.width) || !Number.isFinite(value.height) || value.width <= 0 || value.height <= 0) {
    throw new Error(`${label}尺寸无效`);
  }
}

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.min(maximum, Math.max(minimum, value));
}
