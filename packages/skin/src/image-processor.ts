import {
  decodeImageFile,
  DESKTOP_CROP,
  inspectImageFile,
  MOBILE_CROP,
  renderImageCrop,
  renderOriginalPreview,
  sampleImagePixels,
  validateImageFile,
  type InspectedImage,
} from "./crop.ts";
import { normalizeFocus, type SkinFocus, type SkinTokens, type SkinTone } from "./model.ts";
import { contrastRatio, extractPalette, generateSkinPalette, hexToRgb } from "./palette.ts";

export interface SkinReadability {
  text: number;
  secondary: number;
  accent: number;
  passed: boolean;
}

export interface SkinPreview {
  tokens: SkinTokens;
  tone: SkinTone;
  focus: SkinFocus;
  readability: SkinReadability;
  desktop: Blob;
  mobile: Blob;
}

export interface ProcessedSkinImage extends SkinPreview {
  original: Blob;
  source: {
    mime: string;
    byteLength: number;
    width: number;
    height: number;
  };
}

export type SkinImageProcessor = (
  file: File,
  focus?: Partial<SkinFocus>,
) => Promise<ProcessedSkinImage>;

export interface SkinImageWorkerRequest {
  id: number;
  file: File;
  focus: SkinFocus;
}

export type SkinImageWorkerResponse =
  | { id: number; ok: true; result: ProcessedSkinImage }
  | { id: number; ok: false; error: string };

const IMAGE_WORKER_PATH = "/workbench/image-worker.js?v=20261023k";
const WORKER_TIMEOUT_MS = 45_000;
let nextWorkerRequestId = 1;

export async function previewSkin(file: File, focus?: Partial<SkinFocus>): Promise<SkinPreview> {
  const processed = await processSkinImage(file, focus);
  return {
    tokens: processed.tokens,
    tone: processed.tone,
    focus: processed.focus,
    readability: processed.readability,
    desktop: processed.desktop,
    mobile: processed.mobile,
  };
}

export async function processSkinImage(
  file: File,
  focus?: Partial<SkinFocus>,
): Promise<ProcessedSkinImage> {
  validateImageFile(file);
  const metadata = await inspectImageFile(file);
  const normalizedFocus = normalizeFocus(focus);
  if (canUseImageWorker()) {
    try {
      return await processInWorker(file, normalizedFocus);
    } catch {
      // A blocked worker URL or unsupported codec must not disable image creation.
    }
  }
  return processSkinImageOnCurrentThread(file, normalizedFocus, metadata);
}

export async function processSkinImageOnCurrentThread(
  file: File,
  focus?: Partial<SkinFocus>,
  inspected?: InspectedImage,
): Promise<ProcessedSkinImage> {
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
      renderImageCrop(decoded.source, dimensions, MOBILE_CROP, normalizedFocus),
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
        height: metadata.height,
      },
    };
  } finally {
    decoded.close();
  }
}

export function calculateReadability(tokens: SkinTokens): SkinReadability {
  const surface = hexToRgb(tokens.surface);
  const text = contrastRatio(hexToRgb(tokens.text), surface);
  const secondary = contrastRatio(hexToRgb(tokens.textSecondary), surface);
  const accent = contrastRatio(hexToRgb(tokens.accentContrast), hexToRgb(tokens.accent));
  return { text, secondary, accent, passed: text >= 4.5 && secondary >= 4.5 && accent >= 4.5 };
}

function canUseImageWorker(): boolean {
  return typeof Worker !== "undefined"
    && typeof OffscreenCanvas !== "undefined"
    && typeof globalThis.createImageBitmap === "function"
    && typeof location !== "undefined";
}

function processInWorker(file: File, focus: SkinFocus): Promise<ProcessedSkinImage> {
  const id = nextWorkerRequestId;
  nextWorkerRequestId += 1;
  const configuredUrl = (globalThis as typeof globalThis & {
    __RENOVEL_SKIN_IMAGE_WORKER_URL__?: string;
  }).__RENOVEL_SKIN_IMAGE_WORKER_URL__;
  const workerUrl = new URL(configuredUrl ?? IMAGE_WORKER_PATH, location.href);
  const worker = new Worker(workerUrl, { type: "module", name: "renovel-skin-image" });

  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      worker.terminate();
      reject(new Error("图片处理 Worker 超时"));
    }, WORKER_TIMEOUT_MS);

    const finish = (): void => {
      clearTimeout(timeout);
      worker.terminate();
    };
    worker.onerror = () => {
      finish();
      reject(new Error("无法启动图片处理 Worker"));
    };
    worker.onmessage = (event: MessageEvent<SkinImageWorkerResponse>) => {
      if (event.data.id !== id) return;
      finish();
      if (event.data.ok) resolve(event.data.result);
      else reject(new Error(event.data.error));
    };
    worker.postMessage({ id, file, focus } satisfies SkinImageWorkerRequest);
  });
}
