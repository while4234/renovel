import { DAY_TOKENS, NIGHT_TOKENS, type SkinTone, type SkinTokens } from "./model.ts";

export interface RgbColor {
  r: number;
  g: number;
  b: number;
}

export interface PaletteColor extends RgbColor {
  count: number;
  score: number;
}

export interface GeneratedSkinPalette {
  tone: SkinTone;
  colors: PaletteColor[];
  tokens: SkinTokens;
}

const BUCKET_SIZE = 24;
const MIN_ALPHA = 32;
const BLACK: RgbColor = { r: 17, g: 18, b: 20 };
const WHITE: RgbColor = { r: 255, g: 255, b: 255 };

export function extractPalette(
  pixels: ArrayLike<number>,
  maxColors = 6,
): PaletteColor[] {
  if (pixels.length % 4 !== 0) {
    throw new Error("图片像素数据必须使用 RGBA 格式");
  }

  const buckets = new Map<number, { r: number; g: number; b: number; count: number }>();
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

  const colors = [...buckets.values()]
    .map(({ r, g, b, count }) => {
      const color = { r: r / count, g: g / count, b: b / count };
      const { s, l } = rgbToHsl(color);
      const saturationWeight = 0.65 + s * 0.85;
      const midToneWeight = 0.55 + (1 - Math.abs(l - 0.5) * 1.35);
      return { ...color, count, score: count * saturationWeight * midToneWeight };
    })
    .sort((left, right) => comparePaletteColors(left, right));

  const selected: PaletteColor[] = [];
  for (const color of colors) {
    if (selected.every((existing) => colorDistance(existing, color) >= 0.12)) {
      selected.push(color);
    }
    if (selected.length >= Math.max(1, maxColors)) break;
  }

  return selected.length > 0 ? selected : [{ r: 128, g: 128, b: 128, count: 1, score: 1 }];
}

export function generateSkinPalette(palette: PaletteColor[]): GeneratedSkinPalette {
  const colors = palette.length > 0 ? palette : extractPalette(new Uint8Array([128, 128, 128, 255]));
  const average = weightedAverage(colors);
  const tone: SkinTone = weightedLuminance(colors) < 0.46 ? "dark" : "light";
  const accent = chooseAccent(colors, average);
  const tokens = createSemanticTokens(accent, average, tone);
  return { tone, colors, tokens };
}

export function createSemanticTokens(
  accent: RgbColor,
  average: RgbColor,
  tone: SkinTone,
): SkinTokens {
  const background = tone === "dark"
    ? rgbToHex(mix(average, { r: 5, g: 7, b: 12 }, 0.86))
    : rgbToHex(mix(average, { r: 248, g: 250, b: 253 }, 0.94));
  const surface = tone === "dark"
    ? rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.075))
    : rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.7));
  const surfaceMuted = tone === "dark"
    ? rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.14))
    : rgbToHex(mix(hexToRgb(background), { r: 20, g: 35, b: 60 }, 0.06));
  const surfaceElevated = tone === "dark"
    ? rgbToHex(mix(hexToRgb(surface), { r: 255, g: 255, b: 255 }, 0.08))
    : "#ffffff";
  const textSurfaces = [background, surface, surfaceMuted, surfaceElevated].map(hexToRgb);
  const text = rgbToHex(ensureContrastAcross(
    hexToRgb(tone === "dark" ? NIGHT_TOKENS.text : DAY_TOKENS.text),
    textSurfaces,
    4.5,
  ));
  const textSecondary = rgbToHex(ensureContrastAcross(
    hexToRgb(tone === "dark" ? NIGHT_TOKENS.textSecondary : DAY_TOKENS.textSecondary),
    textSurfaces,
    4.5,
  ));
  const textTertiary = tone === "dark" ? "#9299a5" : "#718096";
  const border = tone === "dark"
    ? rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.17))
    : rgbToHex(mix(hexToRgb(background), { r: 50, g: 70, b: 110 }, 0.2));
  const borderStrong = tone === "dark"
    ? rgbToHex(mix(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.28))
    : rgbToHex(mix(hexToRgb(background), { r: 50, g: 70, b: 110 }, 0.34));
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
    backgroundOpacity: 0.14,
  };
}

export function relativeLuminance(color: RgbColor): number {
  const channels = [color.r, color.g, color.b].map((channel) => {
    const value = clamp01(channel / 255);
    return value <= 0.03928 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4;
  });
  return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
}

export function contrastRatio(first: RgbColor, second: RgbColor): number {
  const lighter = Math.max(relativeLuminance(first), relativeLuminance(second));
  const darker = Math.min(relativeLuminance(first), relativeLuminance(second));
  return (lighter + 0.05) / (darker + 0.05);
}

export function rgbToHex(color: RgbColor): string {
  return `#${[color.r, color.g, color.b]
    .map((channel) => Math.round(clamp(channel, 0, 255)).toString(16).padStart(2, "0"))
    .join("")}`;
}

export function hexToRgb(value: string): RgbColor {
  const normalized = value.replace(/^#/, "");
  if (!/^[0-9a-f]{6}$/i.test(normalized)) throw new Error(`无效颜色值：${value}`);
  return {
    r: Number.parseInt(normalized.slice(0, 2), 16),
    g: Number.parseInt(normalized.slice(2, 4), 16),
    b: Number.parseInt(normalized.slice(4, 6), 16),
  };
}

function bucketKey(r: number, g: number, b: number): number {
  return ((Math.floor(r / BUCKET_SIZE) & 0xff) << 16)
    | ((Math.floor(g / BUCKET_SIZE) & 0xff) << 8)
    | (Math.floor(b / BUCKET_SIZE) & 0xff);
}

function colorDistance(first: RgbColor, second: RgbColor): number {
  return Math.sqrt(
    ((first.r - second.r) / 255) ** 2
      + ((first.g - second.g) / 255) ** 2
      + ((first.b - second.b) / 255) ** 2,
  );
}

function weightedAverage(colors: PaletteColor[]): RgbColor {
  const total = colors.reduce((sum, color) => sum + color.count, 0) || 1;
  return colors.reduce(
    (result, color) => ({
      r: result.r + color.r * color.count / total,
      g: result.g + color.g * color.count / total,
      b: result.b + color.b * color.count / total,
    }),
    { r: 0, g: 0, b: 0 },
  );
}

function weightedLuminance(colors: PaletteColor[]): number {
  const total = colors.reduce((sum, color) => sum + color.count, 0) || 1;
  return colors.reduce((sum, color) => sum + relativeLuminance(color) * color.count / total, 0);
}

function chooseAccent(colors: PaletteColor[], fallback: RgbColor): RgbColor {
  return colors
    .slice()
    .sort((left, right) => {
      const saturationDelta = rgbToHsl(right).s - rgbToHsl(left).s;
      return saturationDelta || comparePaletteColors(left, right);
    })[0] ?? fallback;
}

function ensureContrastAcross(color: RgbColor, backgrounds: RgbColor[], minimum: number): RgbColor {
  const quantizedColor = quantizeRgb(color);
  if (backgrounds.every((background) => contrastRatio(quantizedColor, background) >= minimum)) return quantizedColor;
  const { h, s, l } = rgbToHsl(quantizedColor);
  const candidates = [BLACK, WHITE];
  for (let step = 0; step <= 50; step += 1) candidates.push(hslToRgb({ h, s, l: step / 50 }));
  return candidates
    .map(quantizeRgb)
    .filter((candidate) => backgrounds.every((background) => contrastRatio(candidate, background) >= minimum))
    .sort((left, right) => Math.abs(rgbToHsl(left).l - l) - Math.abs(rgbToHsl(right).l - l))[0]
    ?? (minimumContrast(WHITE, backgrounds) >= minimumContrast(BLACK, backgrounds) ? WHITE : BLACK);
}

function quantizeRgb(color: RgbColor): RgbColor {
  return {
    r: Math.round(clamp(color.r, 0, 255)),
    g: Math.round(clamp(color.g, 0, 255)),
    b: Math.round(clamp(color.b, 0, 255)),
  };
}

function minimumContrast(color: RgbColor, backgrounds: RgbColor[]): number {
  return Math.min(...backgrounds.map((background) => contrastRatio(color, background)));
}

function comparePaletteColors(left: PaletteColor, right: PaletteColor): number {
  return right.score - left.score
    || right.count - left.count
    || left.r - right.r
    || left.g - right.g
    || left.b - right.b;
}

function adjustLightness(color: RgbColor, delta: number): RgbColor {
  const hsl = rgbToHsl(color);
  return hslToRgb({ ...hsl, l: clamp01(hsl.l + delta) });
}

function mix(first: RgbColor, second: RgbColor, amount: number): RgbColor {
  const weight = clamp01(amount);
  return {
    r: first.r * (1 - weight) + second.r * weight,
    g: first.g * (1 - weight) + second.g * weight,
    b: first.b * (1 - weight) + second.b * weight,
  };
}

function rgbToHsl(color: RgbColor): { h: number; s: number; l: number } {
  const r = clamp01(color.r / 255);
  const g = clamp01(color.g / 255);
  const b = clamp01(color.b / 255);
  const max = Math.max(r, g, b);
  const min = Math.min(r, g, b);
  const delta = max - min;
  let h = 0;
  if (delta !== 0) {
    if (max === r) h = ((g - b) / delta) % 6;
    else if (max === g) h = (b - r) / delta + 2;
    else h = (r - g) / delta + 4;
    h /= 6;
    if (h < 0) h += 1;
  }
  const l = (max + min) / 2;
  const s = delta === 0 ? 0 : delta / (1 - Math.abs(2 * l - 1));
  return { h, s, l };
}

function hslToRgb(value: { h: number; s: number; l: number }): RgbColor {
  const { h, s, l } = value;
  const chroma = (1 - Math.abs(2 * l - 1)) * s;
  const section = ((h % 1) + 1) % 1 * 6;
  const x = chroma * (1 - Math.abs((section % 2) - 1));
  const match = l - chroma / 2;
  const [r, g, b] = section < 1
    ? [chroma, x, 0]
    : section < 2
      ? [x, chroma, 0]
      : section < 3
        ? [0, chroma, x]
        : section < 4
          ? [0, x, chroma]
          : section < 5
            ? [x, 0, chroma]
            : [chroma, 0, x];
  return { r: (r + match) * 255, g: (g + match) * 255, b: (b + match) * 255 };
}

function clamp(value: number, minimum: number, maximum: number): number {
  return Math.min(maximum, Math.max(minimum, value));
}

function clamp01(value: number): number {
  return clamp(value, 0, 1);
}
