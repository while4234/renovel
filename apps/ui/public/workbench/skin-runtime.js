/* Generated from packages/skin/src/legacy-entry.ts. Edit the shared sources. */
"use strict";
(() => {
  // packages/skin/src/model.ts
  var SKIN_SCHEMA_VERSION = 1;
  var SKIN_DATABASE_NAME = "renovel-skins-v1";
  var SKIN_SELECTION_KEY = "renovel.skin.selection.v1";
  var SKIN_TOKEN_SNAPSHOT_KEY = "renovel.skin.tokens.v1";
  var BUILTIN_SKIN_IDS = {
    dark: "builtin-dark",
    light: "builtin-light"
  };
  var DEFAULT_SKIN_SELECTION = {
    schemaVersion: SKIN_SCHEMA_VERSION,
    mode: "dark",
    customSkinId: null,
    updatedAt: 0
  };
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
  function createBuiltinSkin(id) {
    const now = 0;
    const tokens = id === "dark" ? NIGHT_TOKENS : DAY_TOKENS;
    return {
      id: BUILTIN_SKIN_IDS[id],
      schemaVersion: SKIN_SCHEMA_VERSION,
      name: id === "dark" ? "\u591C\u95F4\u6A21\u5F0F" : "\u65E5\u95F4\u6A21\u5F0F",
      description: "RENovel \u5185\u7F6E\u6A21\u5F0F",
      builtin: true,
      createdAt: now,
      updatedAt: now,
      tone: id,
      focus: { x: 0.5, y: 0.5, scale: 1 },
      source: { mime: "", byteLength: 0, width: 0, height: 0, sha256: "" },
      tokens,
      assets: { originalKey: "", desktopKey: "", mobileKey: "" }
    };
  }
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

  // packages/skin/src/apply.ts
  function applySelection(targetDocument, selection, skin = null, backgroundUrl) {
    const resolved = resolveTokens(selection, skin, targetDocument.defaultView);
    const root = targetDocument.documentElement;
    const body = targetDocument.body;
    const glass = selection.mode === "custom";
    setTokenProperties(root, resolved.tokens, resolved.tone, glass);
    root.dataset.renovelThemeMode = selection.mode;
    root.dataset.renovelSkinId = skin?.id ?? "";
    root.dataset.renovelSkinTone = resolved.tone;
    root.dataset.renovelSkinReady = "true";
    root.dataset.theme = resolved.tone;
    root.classList.toggle("dark", resolved.tone === "dark");
    root.style.setProperty("--renovel-skin-image", backgroundUrl ? `url(${quoteCssUrl(backgroundUrl)})` : "none");
    root.style.setProperty("--renovel-skin-background-opacity", String(resolved.tokens.backgroundOpacity));
    root.style.colorScheme = resolved.tone;
    if (body) {
      body.setAttribute("arco-theme", resolved.tone);
      body.dataset.renovelThemeMode = selection.mode;
      setTokenProperties(body, resolved.tokens, resolved.tone, glass);
    }
    return { selection, tokens: resolved.tokens, tone: resolved.tone };
  }
  function resolveTokens(selection, skin, view = typeof window === "undefined" ? null : window) {
    if (selection.mode === "custom" && skin) return { tokens: skin.tokens, tone: skin.tone };
    if (selection.mode === "light") return { tokens: DAY_TOKENS, tone: "light" };
    if (selection.mode === "system") {
      const dark = view?.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true;
      return dark ? { tokens: NIGHT_TOKENS, tone: "dark" } : { tokens: DAY_TOKENS, tone: "light" };
    }
    return { tokens: NIGHT_TOKENS, tone: "dark" };
  }
  function setTokenProperties(root, tokens, tone = inferTone(tokens), glass = false) {
    const light = tone === "light";
    const panel = glass ? rgba(tokens.surface, 0.58) : tokens.surface;
    const mutedPanel = glass ? rgba(tokens.surfaceMuted, 0.5) : tokens.surfaceMuted;
    const raisedPanel = glass ? rgba(tokens.surfaceElevated, 0.54) : tokens.surfaceElevated;
    const pageBackground = glass ? rgba(tokens.background, 0.28) : tokens.background;
    const hover = light ? mix(tokens.background, tokens.text, 0.055) : mix(tokens.surface, "#ffffff", 0.08);
    const active = light ? mix(tokens.background, tokens.text, 0.1) : mix(tokens.surface, "#ffffff", 0.14);
    const input = glass ? rgba(light ? tokens.surface : tokens.background, 0.58) : light ? tokens.surface : mix(tokens.background, "#000000", 0.18);
    const sidebar = glass ? panel : light ? mix(tokens.background, tokens.surface, 0.5) : tokens.background;
    const overlayHover = rgba(light ? tokens.text : "#ffffff", light ? 0.055 : 0.04);
    const overlayActive = rgba(light ? tokens.text : "#ffffff", light ? 0.085 : 0.06);
    const overlaySelected = rgba(light ? tokens.accent : "#ffffff", light ? 0.13 : 0.08);
    const colorBgOverlay = rgba(light ? tokens.text : "#000000", glass ? 0.2 : light ? 0.24 : 0.6);
    const mask = rgba(light ? tokens.text : "#000000", glass ? 0.28 : light ? 0.42 : 0.6);
    const shadow = light ? "23,32,51" : "0,0,0";
    const shadowAlpha = light ? [0.08, 0.12, 0.18, 0.22] : [0.3, 0.4, 0.5, 0.6];
    const values = {
      "--color-background": pageBackground,
      "--color-surface": panel,
      "--color-surface-muted": mutedPanel,
      "--color-surface-elevated": raisedPanel,
      "--color-text": tokens.text,
      "--color-text-secondary": tokens.textSecondary,
      "--color-text-tertiary": tokens.textTertiary,
      "--color-border": tokens.border,
      "--color-border-strong": tokens.borderStrong,
      "--color-accent": tokens.accent,
      "--color-accent-hover": tokens.accentHover,
      "--color-accent-contrast": tokens.accentContrast,
      "--color-success": tokens.success,
      "--color-warning": tokens.warning,
      "--color-danger": tokens.danger,
      "--color-background-overlay": tokens.backgroundOverlay,
      "--color-success-surface": rgba(tokens.success, 0.13),
      "--color-warning-surface": rgba(tokens.warning, 0.13),
      "--color-danger-surface": rgba(tokens.danger, 0.13),
      "--focus-ring": `0 0 0 3px ${rgba(tokens.accent, 0.3)}`,
      "--shadow-card": `0 2px 12px rgba(${shadow}, ${shadowAlpha[0]})`,
      "--shadow-modal": `0 20px 60px rgba(${shadow}, ${shadowAlpha[2]})`,
      "--bg-base": tokens.background,
      "--surface-0": panel,
      "--surface-1": mutedPanel,
      "--surface-2": raisedPanel,
      "--surface-3": raisedPanel,
      "--surface-4": raisedPanel,
      "--text-primary": tokens.text,
      "--text-secondary": tokens.textSecondary,
      "--text-tertiary": tokens.textTertiary,
      "--border-subtle": tokens.border,
      "--border-default": tokens.border,
      "--border-strong": tokens.borderStrong,
      "--border-focus": tokens.accent,
      "--accent-primary": tokens.accent,
      "--accent-hover": tokens.accentHover,
      "--accent-contrast": tokens.accentContrast,
      "--border-color": tokens.border,
      "--overlay-hover": mutedPanel,
      "--overlay-active": raisedPanel,
      // Recovered Workbench aliases.  The generated CSS declares these dark
      // values on :root, so they must be explicitly replaced for every mode.
      "--bg-surface": panel,
      "--bg-elevated": raisedPanel,
      "--bg-hover": glass ? rgba(hover, 0.5) : hover,
      "--bg-active": glass ? rgba(active, 0.5) : active,
      "--bg-input": input,
      "--bg-app": pageBackground,
      "--bg-sidebar": sidebar,
      "--bg-card": panel,
      "--color-bg-primary": pageBackground,
      "--color-bg-secondary": panel,
      "--color-bg-sidebar": sidebar,
      "--color-bg-hover": glass ? rgba(hover, 0.5) : hover,
      "--color-bg-active": glass ? rgba(active, 0.5) : active,
      "--color-bg-overlay": colorBgOverlay,
      "--color-border-light": tokens.border,
      "--color-border-dark": tokens.borderStrong,
      "--text-muted": tokens.textTertiary,
      "--text-disabled": light ? mix(tokens.background, tokens.text, 0.42) : mix(tokens.background, tokens.text, 0.42),
      "--color-text-primary": tokens.text,
      "--color-text-disabled": light ? mix(tokens.background, tokens.text, 0.42) : mix(tokens.background, tokens.text, 0.42),
      "--color-text-inverse": tokens.surface,
      "--accent": tokens.accent,
      "--accent-active": tokens.accentHover,
      "--accent-muted": rgba(tokens.accent, light ? 0.14 : 0.15),
      "--color-primary": tokens.accent,
      "--color-primary-hover": tokens.accentHover,
      "--color-primary-active": tokens.accentHover,
      "--color-primary-light": rgba(tokens.accent, light ? 0.14 : 0.15),
      "--color-primary-dark": tokens.accentHover,
      "--color-success-light": rgba(tokens.success, light ? 0.12 : 0.15),
      "--color-success-dark": tokens.success,
      "--color-warning-light": rgba(tokens.warning, light ? 0.14 : 0.15),
      "--color-warning-dark": tokens.warning,
      "--color-error": tokens.danger,
      "--color-error-light": rgba(tokens.danger, light ? 0.12 : 0.15),
      "--color-error-dark": tokens.danger,
      "--color-info": tokens.accent,
      "--color-info-light": rgba(tokens.accent, light ? 0.12 : 0.15),
      "--color-info-dark": tokens.accentHover,
      "--danger": tokens.danger,
      "--success": tokens.success,
      "--warning": tokens.warning,
      "--overlay-selected": overlaySelected,
      "--gradient-primary": `linear-gradient(135deg, ${raisedPanel} 0%, ${mutedPanel} 100%)`,
      "--gradient-hero": `linear-gradient(135deg, ${panel} 0%, ${raisedPanel} 100%)`,
      "--gradient-subtle": `linear-gradient(180deg, ${rgba(light ? "#ffffff" : "#ffffff", light ? 0.32 : 0.02)} 0%, transparent 100%)`,
      "--color-bg-1": panel,
      "--color-bg-2": mutedPanel,
      "--color-bg-3": raisedPanel,
      "--color-bg-4": raisedPanel,
      "--color-bg-5": raisedPanel,
      "--color-bg-popup": raisedPanel,
      "--color-bg-white": panel,
      "--color-fill-1": light ? tokens.surfaceMuted : rgba("#ffffff", 0.04),
      "--color-fill-2": light ? hover : rgba("#ffffff", 0.08),
      "--color-fill-3": light ? active : rgba("#ffffff", 0.12),
      "--color-fill-4": light ? tokens.borderStrong : rgba("#ffffff", 0.16),
      "--color-text-1": tokens.text,
      "--color-text-2": tokens.textSecondary,
      "--color-text-3": tokens.textTertiary,
      "--color-text-4": tokens.textTertiary,
      "--color-border-1": tokens.border,
      "--color-border-2": tokens.borderStrong,
      "--color-primary-light-1": rgba(tokens.accent, light ? 0.1 : 0.2),
      "--color-primary-light-2": rgba(tokens.accent, light ? 0.18 : 0.35),
      "--color-primary-light-3": rgba(tokens.accent, light ? 0.3 : 0.5),
      "--color-primary-light-4": rgba(tokens.accent, light ? 0.42 : 0.65),
      "--color-secondary": mutedPanel,
      "--color-secondary-hover": glass ? rgba(hover, 0.5) : hover,
      "--color-secondary-active": glass ? rgba(active, 0.5) : active,
      "--color-secondary-disabled": rgba(tokens.text, light ? 0.04 : 0.08),
      "--color-mask-bg": mask,
      "--color-spin-layer-bg": light ? rgba("#ffffff", 0.72) : rgba("#000000", 0.55),
      "--color-tooltip-bg": raisedPanel,
      "--color-menu-dark-bg": panel,
      "--color-menu-light-bg": panel,
      "--color-menu-dark-hover": overlayHover,
      "--color-white": "#ffffff",
      "--color-black": "#000000",
      "--shadow-sm": `0 1px 2px rgba(${shadow}, ${shadowAlpha[0]})`,
      "--shadow-md": `0 4px 12px rgba(${shadow}, ${shadowAlpha[1]})`,
      "--shadow-lg": `0 8px 24px rgba(${shadow}, ${shadowAlpha[2]})`,
      "--shadow-xl": `0 16px 48px rgba(${shadow}, ${shadowAlpha[3]})`,
      "--shadow-l1": `0 1px 2px rgba(${shadow}, ${shadowAlpha[0]})`,
      "--shadow-l2": `0 4px 12px rgba(${shadow}, ${shadowAlpha[1]})`,
      "--shadow-l3": `0 8px 24px rgba(${shadow}, ${shadowAlpha[2]})`
    };
    for (const [name, value] of Object.entries(values)) root.style.setProperty(name, value);
    for (const [name, color] of Object.entries({ primary: tokens.accent, arcoblue: tokens.accent, success: tokens.success, warning: tokens.warning, danger: tokens.danger })) {
      for (let step = 1; step <= 10; step++) {
        const adjusted = step === 6 ? color : step < 6 ? mix(tokens.surface, color, step / 6) : mix(color, tokens.text, (step - 6) * 0.09);
        root.style.setProperty(`--${name}-${step}`, parseHex(adjusted)?.join(",") ?? "0,0,0");
      }
    }
  }
  function inferTone(tokens) {
    return tokens.background === DAY_TOKENS.background ? "light" : "dark";
  }
  function mix(first, second, amount) {
    const a = parseHex(first);
    const b = parseHex(second);
    if (!a || !b) return first;
    const ratio = Math.max(0, Math.min(1, amount));
    return `#${[0, 1, 2].map((index) => Math.round(a[index] * (1 - ratio) + b[index] * ratio).toString(16).padStart(2, "0")).join("")}`;
  }
  function rgba(hex, alpha) {
    const rgb = parseHex(hex);
    if (!rgb) return hex;
    return `rgba(${rgb.join(",")},${Math.max(0, Math.min(1, alpha))})`;
  }
  function parseHex(hex) {
    const value = hex.trim().replace(/^#/, "");
    if (!/^[0-9a-f]{6}$/i.test(value)) return null;
    return [parseInt(value.slice(0, 2), 16), parseInt(value.slice(2, 4), 16), parseInt(value.slice(4), 16)];
  }
  function quoteCssUrl(value) {
    return `"${value.replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("\n", "")}"`;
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
  function parseExifOrientation(bytes, start2, end) {
    if (end - start2 < 14 || ascii(bytes, start2, 6) !== "Exif\0\0") return void 0;
    const tiff = start2 + 6;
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
    const background = tone === "dark" ? rgbToHex(mix2(average, { r: 5, g: 7, b: 12 }, 0.86)) : rgbToHex(mix2(average, { r: 248, g: 250, b: 253 }, 0.94));
    const surface = tone === "dark" ? rgbToHex(mix2(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.075)) : rgbToHex(mix2(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.7));
    const surfaceMuted = tone === "dark" ? rgbToHex(mix2(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.14)) : rgbToHex(mix2(hexToRgb(background), { r: 20, g: 35, b: 60 }, 0.06));
    const surfaceElevated = tone === "dark" ? rgbToHex(mix2(hexToRgb(surface), { r: 255, g: 255, b: 255 }, 0.08)) : "#ffffff";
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
    const border = tone === "dark" ? rgbToHex(mix2(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.17)) : rgbToHex(mix2(hexToRgb(background), { r: 50, g: 70, b: 110 }, 0.2));
    const borderStrong = tone === "dark" ? rgbToHex(mix2(hexToRgb(background), { r: 255, g: 255, b: 255 }, 0.28)) : rgbToHex(mix2(hexToRgb(background), { r: 50, g: 70, b: 110 }, 0.34));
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
  function mix2(first, second, amount) {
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
  var IMAGE_WORKER_PATH = "/workbench/image-worker.js?v=20261023l";
  var WORKER_TIMEOUT_MS = 45e3;
  var nextWorkerRequestId = 1;
  async function previewSkin(file, focus) {
    const processed = await processSkinImage(file, focus);
    return {
      tokens: processed.tokens,
      tone: processed.tone,
      focus: processed.focus,
      readability: processed.readability,
      desktop: processed.desktop,
      mobile: processed.mobile
    };
  }
  async function processSkinImage(file, focus) {
    validateImageFile(file);
    const metadata = await inspectImageFile(file);
    const normalizedFocus = normalizeFocus(focus);
    if (canUseImageWorker()) {
      try {
        return await processInWorker(file, normalizedFocus);
      } catch {
      }
    }
    return processSkinImageOnCurrentThread(file, normalizedFocus, metadata);
  }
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
  function canUseImageWorker() {
    return typeof Worker !== "undefined" && typeof OffscreenCanvas !== "undefined" && typeof globalThis.createImageBitmap === "function" && typeof location !== "undefined";
  }
  function processInWorker(file, focus) {
    const id = nextWorkerRequestId;
    nextWorkerRequestId += 1;
    const configuredUrl = globalThis.__RENOVEL_SKIN_IMAGE_WORKER_URL__;
    const workerUrl = new URL(configuredUrl ?? IMAGE_WORKER_PATH, location.href);
    const worker = new Worker(workerUrl, { type: "module", name: "renovel-skin-image" });
    return new Promise((resolve, reject) => {
      const timeout = setTimeout(() => {
        worker.terminate();
        reject(new Error("\u56FE\u7247\u5904\u7406 Worker \u8D85\u65F6"));
      }, WORKER_TIMEOUT_MS);
      const finish = () => {
        clearTimeout(timeout);
        worker.terminate();
      };
      worker.onerror = () => {
        finish();
        reject(new Error("\u65E0\u6CD5\u542F\u52A8\u56FE\u7247\u5904\u7406 Worker"));
      };
      worker.onmessage = (event) => {
        if (event.data.id !== id) return;
        finish();
        if (event.data.ok) resolve(event.data.result);
        else reject(new Error(event.data.error));
      };
      worker.postMessage({ id, file, focus });
    });
  }

  // packages/skin/src/store.ts
  var DATABASE_VERSION = 1;
  var SKINS_STORE = "skins";
  var ASSETS_STORE = "assets";
  var SKIN_CHANGE_EVENT = "renovel-skin-change";
  var BUILTIN_SKINS = [createBuiltinSkin("dark"), createBuiltinSkin("light")];
  var SkinStoreError = class extends Error {
    constructor(message, options) {
      super(message, options);
      this.name = "SkinStoreError";
    }
  };
  function createSkinRepository(options = {}) {
    const resolved = resolveOptions(options);
    return resolved.indexedDbFactory ? new IndexedDbSkinRepository(resolved) : new MemorySkinRepository(resolved);
  }
  var IndexedDbSkinRepository = class {
    options;
    databasePromise;
    constructor(options = {}) {
      this.options = resolveOptions(options);
      if (!this.options.indexedDbFactory) throw new SkinStoreError("\u5F53\u524D\u73AF\u5883\u4E0D\u652F\u6301 IndexedDB");
    }
    async getSelection() {
      const saved = readSelectionFromStorage(this.options.storage, this.options.now);
      if (saved.mode !== "custom" || !saved.customSkinId) {
        persistTokenSnapshot(this.options.storage, null);
        return saved;
      }
      const custom = await this.getSkin(saved.customSkinId);
      if (custom) {
        persistTokenSnapshot(this.options.storage, custom);
        return saved;
      }
      const fallback = defaultSelection(this.options.now());
      persistSelection(fallback, this.options.storage);
      persistTokenSnapshot(this.options.storage, null);
      return fallback;
    }
    async setSelection(selection) {
      const normalized = normalizeSelection(selection, this.options.now);
      let skin = null;
      if (normalized.mode === "custom") {
        if (!normalized.customSkinId) throw new SkinStoreError("\u627E\u4E0D\u5230\u8981\u5E94\u7528\u7684\u81EA\u5B9A\u4E49\u76AE\u80A4");
        skin = await this.getSkin(normalized.customSkinId);
        if (!skin || skin.builtin) throw new SkinStoreError("\u627E\u4E0D\u5230\u8981\u5E94\u7528\u7684\u81EA\u5B9A\u4E49\u76AE\u80A4");
      }
      persistSelection(normalized, this.options.storage);
      publishSkinChange({ selection: normalized, skin }, this.options);
    }
    async listSkins() {
      const database = await this.openDatabase();
      const customSkins = await requestToPromise(
        database.transaction(SKINS_STORE).objectStore(SKINS_STORE).getAll(),
        "\u8BFB\u53D6\u76AE\u80A4\u5217\u8868\u5931\u8D25"
      );
      return [...BUILTIN_SKINS, ...customSkins.sort(compareSkins)];
    }
    async getSkin(id) {
      const builtin = BUILTIN_SKINS.find((skin2) => skin2.id === id);
      if (builtin) return builtin;
      const database = await this.openDatabase();
      const skin = await requestToPromise(
        database.transaction(SKINS_STORE).objectStore(SKINS_STORE).get(id),
        "\u8BFB\u53D6\u76AE\u80A4\u5931\u8D25"
      );
      return skin ?? null;
    }
    async createSkin(file, options = {}) {
      validateImageFile(file);
      const processed = await this.options.imageProcessor(file, options.focus);
      const record = await createSkinRecord(file, options, processed, this.options);
      await this.writeSkin(record, imageAssets(record, processed));
      if (options.applyAfterCreate) {
        await this.setSelection(customSelection(record.id, this.options.now()));
      } else {
        await this.publishCurrentChange();
      }
      return record;
    }
    async updateSkin(id, patch) {
      const existing = await this.getSkin(id);
      if (!existing) throw new SkinStoreError("\u627E\u4E0D\u5230\u81EA\u5B9A\u4E49\u76AE\u80A4");
      if (existing.builtin) throw new SkinStoreError("\u5185\u7F6E\u76AE\u80A4\u4E0D\u80FD\u4FEE\u6539");
      const updated = {
        ...existing,
        name: patch.name === void 0 ? existing.name : sanitizeSkinName(patch.name, existing.name),
        description: patch.description === void 0 ? existing.description : sanitizeSkinDescription(patch.description),
        tokens: patch.tokens ?? existing.tokens,
        focus: normalizeFocus({ ...existing.focus, ...patch.focus }),
        updatedAt: this.options.now()
      };
      const assets = [];
      if (patch.focus) {
        const original = await this.readAsset(id, "original");
        const processed = await this.options.imageProcessor(asImageFile(original, `${id}.webp`), updated.focus);
        assets.push(
          { key: updated.assets.desktopKey, skinId: id, target: "desktop", blob: processed.desktop },
          { key: updated.assets.mobileKey, skinId: id, target: "mobile", blob: processed.mobile }
        );
      }
      await this.writeSkin(updated, assets);
      await this.publishCurrentChange();
      return updated;
    }
    async deleteSkin(id) {
      if (isBuiltinSkin(id)) throw new SkinStoreError("\u5185\u7F6E\u76AE\u80A4\u4E0D\u80FD\u5220\u9664");
      const existing = await this.getSkin(id);
      if (!existing) throw new SkinStoreError("\u627E\u4E0D\u5230\u81EA\u5B9A\u4E49\u76AE\u80A4");
      const database = await this.openDatabase();
      await transactionDone(database, [SKINS_STORE, ASSETS_STORE], "readwrite", (transaction) => {
        transaction.objectStore(SKINS_STORE).delete(id);
        const assets = transaction.objectStore(ASSETS_STORE);
        for (const target of ["original", "desktop", "mobile"]) assets.delete(assetKey(id, target));
      });
      const selection = readSelectionFromStorage(this.options.storage, this.options.now);
      if (selection.mode === "custom" && selection.customSkinId === id) {
        await this.setSelection(defaultSelection(this.options.now()));
      } else {
        await this.publishCurrentChange();
      }
    }
    async readAsset(id, target) {
      if (isBuiltinSkin(id)) throw new SkinStoreError("\u5185\u7F6E\u76AE\u80A4\u6CA1\u6709\u56FE\u7247\u8D44\u6E90");
      const database = await this.openDatabase();
      const asset = await requestToPromise(
        database.transaction(ASSETS_STORE).objectStore(ASSETS_STORE).get(assetKey(id, target)),
        "\u8BFB\u53D6\u76AE\u80A4\u8D44\u6E90\u5931\u8D25"
      );
      if (!asset?.blob || typeof asset.blob.arrayBuffer !== "function") throw new SkinStoreError("\u627E\u4E0D\u5230\u76AE\u80A4\u8D44\u6E90");
      return asset.blob;
    }
    close() {
      void this.databasePromise?.then((database) => database.close()).catch(() => void 0);
      this.databasePromise = void 0;
    }
    async publishCurrentChange() {
      const selection = await this.getSelection();
      const skin = selection.mode === "custom" && selection.customSkinId ? await this.getSkin(selection.customSkinId) : null;
      publishSkinChange({ selection, skin }, this.options);
    }
    async writeSkin(record, assets) {
      const database = await this.openDatabase();
      await transactionDone(database, [SKINS_STORE, ASSETS_STORE], "readwrite", (transaction) => {
        transaction.objectStore(SKINS_STORE).put(record);
        const assetStore = transaction.objectStore(ASSETS_STORE);
        for (const asset of assets) assetStore.put(asset);
      });
    }
    openDatabase() {
      if (this.databasePromise) return this.databasePromise;
      const factory = this.options.indexedDbFactory;
      if (!factory) return Promise.reject(new SkinStoreError("\u5F53\u524D\u73AF\u5883\u4E0D\u652F\u6301 IndexedDB"));
      this.databasePromise = new Promise((resolve, reject) => {
        const request = factory.open(this.options.databaseName, DATABASE_VERSION);
        request.onerror = () => {
          this.databasePromise = void 0;
          reject(storeFailure("\u65E0\u6CD5\u6253\u5F00\u76AE\u80A4\u5B58\u50A8", request.error));
        };
        request.onblocked = () => {
          this.databasePromise = void 0;
          reject(new SkinStoreError("\u76AE\u80A4\u5B58\u50A8\u6B63\u5728\u88AB\u5176\u4ED6\u9875\u9762\u5347\u7EA7\uFF0C\u8BF7\u5173\u95ED\u5176\u4ED6\u9875\u9762\u540E\u91CD\u8BD5"));
        };
        request.onupgradeneeded = () => {
          const database = request.result;
          if (!database.objectStoreNames.contains(SKINS_STORE)) database.createObjectStore(SKINS_STORE, { keyPath: "id" });
          if (!database.objectStoreNames.contains(ASSETS_STORE)) database.createObjectStore(ASSETS_STORE, { keyPath: "key" });
        };
        request.onsuccess = () => {
          request.result.onversionchange = () => request.result.close();
          resolve(request.result);
        };
      });
      return this.databasePromise;
    }
  };
  var MemorySkinRepository = class {
    options;
    skins = /* @__PURE__ */ new Map();
    assets = /* @__PURE__ */ new Map();
    selection;
    constructor(options = {}) {
      this.options = resolveOptions({ ...options, indexedDbFactory: null });
      this.selection = readSelectionFromStorage(this.options.storage, this.options.now);
    }
    async getSelection() {
      if (this.selection.mode === "custom" && this.selection.customSkinId) {
        const custom = this.skins.get(this.selection.customSkinId);
        if (custom) {
          persistTokenSnapshot(this.options.storage, custom);
          return this.selection;
        }
        this.selection = defaultSelection(this.options.now());
        persistSelection(this.selection, this.options.storage);
      }
      persistTokenSnapshot(this.options.storage, null);
      return this.selection;
    }
    async setSelection(selection) {
      const normalized = normalizeSelection(selection, this.options.now);
      const skin = normalized.mode === "custom" && normalized.customSkinId ? this.skins.get(normalized.customSkinId) ?? null : null;
      if (normalized.mode === "custom" && !skin) throw new SkinStoreError("\u627E\u4E0D\u5230\u8981\u5E94\u7528\u7684\u81EA\u5B9A\u4E49\u76AE\u80A4");
      this.selection = normalized;
      persistSelection(normalized, this.options.storage);
      publishSkinChange({ selection: normalized, skin }, this.options);
    }
    async listSkins() {
      return [...BUILTIN_SKINS, ...[...this.skins.values()].sort(compareSkins)];
    }
    async getSkin(id) {
      return BUILTIN_SKINS.find((skin) => skin.id === id) ?? this.skins.get(id) ?? null;
    }
    async createSkin(file, options = {}) {
      validateImageFile(file);
      const processed = await this.options.imageProcessor(file, options.focus);
      const record = await createSkinRecord(file, options, processed, this.options);
      this.skins.set(record.id, record);
      for (const asset of imageAssets(record, processed)) this.assets.set(asset.key, asset.blob);
      if (options.applyAfterCreate) await this.setSelection(customSelection(record.id, this.options.now()));
      else this.publishCurrentChange();
      return record;
    }
    async updateSkin(id, patch) {
      const existing = this.skins.get(id);
      if (!existing) throw new SkinStoreError("\u627E\u4E0D\u5230\u81EA\u5B9A\u4E49\u76AE\u80A4");
      const updated = {
        ...existing,
        name: patch.name === void 0 ? existing.name : sanitizeSkinName(patch.name, existing.name),
        description: patch.description === void 0 ? existing.description : sanitizeSkinDescription(patch.description),
        tokens: patch.tokens ?? existing.tokens,
        focus: normalizeFocus({ ...existing.focus, ...patch.focus }),
        updatedAt: this.options.now()
      };
      if (patch.focus) {
        const original = await this.readAsset(id, "original");
        const processed = await this.options.imageProcessor(asImageFile(original, `${id}.webp`), updated.focus);
        this.assets.set(updated.assets.desktopKey, processed.desktop);
        this.assets.set(updated.assets.mobileKey, processed.mobile);
      }
      this.skins.set(id, updated);
      this.publishCurrentChange();
      return updated;
    }
    async deleteSkin(id) {
      if (isBuiltinSkin(id)) throw new SkinStoreError("\u5185\u7F6E\u76AE\u80A4\u4E0D\u80FD\u5220\u9664");
      if (!this.skins.delete(id)) throw new SkinStoreError("\u627E\u4E0D\u5230\u81EA\u5B9A\u4E49\u76AE\u80A4");
      for (const target of ["original", "desktop", "mobile"]) this.assets.delete(assetKey(id, target));
      if (this.selection.mode === "custom" && this.selection.customSkinId === id) {
        await this.setSelection(defaultSelection(this.options.now()));
      } else {
        this.publishCurrentChange();
      }
    }
    async readAsset(id, target) {
      const asset = this.assets.get(assetKey(id, target));
      if (!asset) throw new SkinStoreError("\u627E\u4E0D\u5230\u76AE\u80A4\u8D44\u6E90");
      return asset;
    }
    publishCurrentChange() {
      const skin = this.selection.mode === "custom" && this.selection.customSkinId ? this.skins.get(this.selection.customSkinId) ?? null : null;
      publishSkinChange({ selection: this.selection, skin }, this.options);
    }
  };
  function normalizeSelection(value, now = Date.now) {
    let mode = isSkinMode(value?.mode) ? value.mode : DEFAULT_SKIN_SELECTION.mode;
    const customSkinId = typeof value?.customSkinId === "string" && value.customSkinId.trim() ? value.customSkinId : null;
    if (mode === "custom" && !customSkinId) mode = DEFAULT_SKIN_SELECTION.mode;
    return {
      schemaVersion: SKIN_SCHEMA_VERSION,
      mode,
      customSkinId: mode === "custom" ? customSkinId : null,
      updatedAt: Number.isFinite(value?.updatedAt) ? Number(value?.updatedAt) : now()
    };
  }
  function readSelectionFromStorage(storage = browserStorage(), now = Date.now) {
    if (!storage) return { ...DEFAULT_SKIN_SELECTION };
    const current = storage.getItem(SKIN_SELECTION_KEY);
    if (current) {
      try {
        return normalizeSelection(JSON.parse(current), now);
      } catch {
        storage.removeItem(SKIN_SELECTION_KEY);
      }
    }
    const legacy = storage.getItem("renovel-theme");
    const mode = legacy === "light" || legacy === "system" || legacy === "dark" ? legacy : "dark";
    const migrated = normalizeSelection({ mode, customSkinId: null, updatedAt: now() }, now);
    persistSelection(migrated, storage);
    return migrated;
  }
  function resolveOptions(options) {
    return {
      databaseName: options.databaseName ?? SKIN_DATABASE_NAME,
      indexedDbFactory: "indexedDbFactory" in options ? options.indexedDbFactory ?? null : browserIndexedDb(),
      storage: options.storage === void 0 ? browserStorage() : options.storage,
      eventTarget: options.eventTarget === void 0 ? browserEventTarget() : options.eventTarget,
      imageProcessor: options.imageProcessor ?? processSkinImage,
      now: options.now ?? Date.now,
      createId: options.createId ?? createSkinId
    };
  }
  async function createSkinRecord(file, options, processed, dependencies) {
    const id = dependencies.createId();
    const now = dependencies.now();
    return {
      id,
      schemaVersion: SKIN_SCHEMA_VERSION,
      name: sanitizeSkinName(options.name, file.name.replace(/\.[^.]+$/, "")),
      description: sanitizeSkinDescription(options.description),
      createdAt: now,
      updatedAt: now,
      tone: processed.tone,
      focus: processed.focus,
      source: {
        ...processed.source,
        sha256: await digestBlob(processed.original)
      },
      tokens: processed.tokens,
      assets: {
        originalKey: assetKey(id, "original"),
        desktopKey: assetKey(id, "desktop"),
        mobileKey: assetKey(id, "mobile")
      }
    };
  }
  function imageAssets(record, processed) {
    return [
      { key: record.assets.originalKey, skinId: record.id, target: "original", blob: processed.original },
      { key: record.assets.desktopKey, skinId: record.id, target: "desktop", blob: processed.desktop },
      { key: record.assets.mobileKey, skinId: record.id, target: "mobile", blob: processed.mobile }
    ];
  }
  function customSelection(id, updatedAt) {
    return { schemaVersion: SKIN_SCHEMA_VERSION, mode: "custom", customSkinId: id, updatedAt };
  }
  function defaultSelection(updatedAt) {
    return { ...DEFAULT_SKIN_SELECTION, updatedAt };
  }
  function persistSelection(selection, storage) {
    if (!storage) return selection;
    try {
      storage.setItem(SKIN_SELECTION_KEY, JSON.stringify(selection));
      return selection;
    } catch (error) {
      throw storeFailure("\u65E0\u6CD5\u4FDD\u5B58\u76AE\u80A4\u9009\u62E9", error);
    }
  }
  function persistTokenSnapshot(storage, skin) {
    if (!storage) return;
    try {
      if (!skin) {
        storage.removeItem(SKIN_TOKEN_SNAPSHOT_KEY);
        return;
      }
      const snapshot = { tokens: skin.tokens, tone: skin.tone, skinId: skin.id };
      storage.setItem(SKIN_TOKEN_SNAPSHOT_KEY, JSON.stringify(snapshot));
    } catch {
      try {
        storage.removeItem(SKIN_TOKEN_SNAPSHOT_KEY);
      } catch {
      }
    }
  }
  function publishSkinChange(detail, options) {
    persistTokenSnapshot(options.storage, detail.skin);
    const target = options.eventTarget;
    if (!target) return;
    target.dispatchEvent(createDetailEvent(SKIN_CHANGE_EVENT, detail));
    if (!isWindow(target)) return;
    const message = { type: SKIN_CHANGE_EVENT, detail };
    const origin = target.location.origin;
    const recipients = /* @__PURE__ */ new Set();
    if (target.parent && target.parent !== target) recipients.add(target.parent);
    for (let index = 0; index < target.frames.length; index += 1) {
      const frame = target.frames[index];
      if (frame) recipients.add(frame);
    }
    for (const recipient of recipients) {
      try {
        recipient.postMessage(message, origin);
      } catch {
      }
    }
  }
  function createDetailEvent(type, detail) {
    if (typeof CustomEvent === "function") return new CustomEvent(type, { detail });
    const event = new Event(type);
    event.detail = detail;
    return event;
  }
  function isWindow(target) {
    return typeof Window !== "undefined" && target instanceof Window;
  }
  function isSkinMode(value) {
    return value === "dark" || value === "light" || value === "custom" || value === "system";
  }
  function isBuiltinSkin(id) {
    return id === "builtin-dark" || id === "builtin-light";
  }
  function sanitizeSkinName(value, fallback) {
    const name = (value ?? fallback).replace(/[\u0000-\u001f<>:"/\\|?*]/g, " ").trim().replace(/\s+/g, " ");
    return name.slice(0, 60) || "\u672A\u547D\u540D\u76AE\u80A4";
  }
  function sanitizeSkinDescription(value) {
    return String(value ?? "").replace(/[\u0000-\u001f<>]/g, " ").replace(/\s+/g, " ").trim().slice(0, 120);
  }
  function assetKey(id, target) {
    return `${id}:${target}`;
  }
  function createSkinId() {
    if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") return `skin-${crypto.randomUUID()}`;
    return `skin-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
  }
  async function digestBlob(blob) {
    if (typeof crypto !== "undefined" && crypto.subtle) {
      const digest = await crypto.subtle.digest("SHA-256", await blob.arrayBuffer());
      return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
    }
    return `size-${blob.size}-${blob.type}`;
  }
  function asImageFile(blob, name) {
    if (typeof File === "undefined") throw new SkinStoreError("\u5F53\u524D\u73AF\u5883\u6CA1\u6709 File \u80FD\u529B");
    return new File([blob], name, { type: blob.type || "image/webp" });
  }
  function compareSkins(left, right) {
    return right.updatedAt - left.updatedAt || left.id.localeCompare(right.id);
  }
  function requestToPromise(request, message) {
    return new Promise((resolve, reject) => {
      request.onerror = () => reject(storeFailure(message, request.error));
      request.onsuccess = () => resolve(request.result);
    });
  }
  function transactionDone(database, stores, mode, action) {
    return new Promise((resolve, reject) => {
      const transaction = database.transaction(stores, mode);
      transaction.oncomplete = () => resolve();
      transaction.onerror = () => reject(storeFailure("\u5199\u5165\u76AE\u80A4\u5B58\u50A8\u5931\u8D25", transaction.error));
      transaction.onabort = () => reject(storeFailure("\u5199\u5165\u76AE\u80A4\u5B58\u50A8\u5931\u8D25", transaction.error));
      try {
        action(transaction);
      } catch (error) {
        transaction.abort();
        reject(storeFailure("\u5199\u5165\u76AE\u80A4\u5B58\u50A8\u5931\u8D25", error));
      }
    });
  }
  function storeFailure(message, cause) {
    return isQuotaError(cause) ? new SkinStoreError("\u76AE\u80A4\u5B58\u50A8\u7A7A\u95F4\u4E0D\u8DB3\uFF0C\u8BF7\u5220\u9664\u4E0D\u9700\u8981\u7684\u76AE\u80A4\u540E\u91CD\u8BD5", { cause }) : new SkinStoreError(message, { cause });
  }
  function isQuotaError(error) {
    if (!error || typeof error !== "object") return false;
    const named = error;
    return named.name === "QuotaExceededError" || isQuotaError(named.cause);
  }
  function browserIndexedDb() {
    return typeof indexedDB === "undefined" ? null : indexedDB;
  }
  function browserStorage() {
    try {
      return typeof localStorage === "undefined" ? null : localStorage;
    } catch {
      return null;
    }
  }
  function browserEventTarget() {
    return typeof window === "undefined" ? null : window;
  }

  // packages/skin/src/legacy-theme.ts
  var LEGACY_THEME_CSS = `
html[data-renovel-skin-ready] :is(button.renovel-default-save,button.renovel-transfer-button){display:inline-flex;align-items:center;justify-content:center;gap:6px;min-height:36px;padding:0 14px;border-radius:8px;font:inherit;font-size:13px;cursor:pointer;}
@media(max-width:900px){html[data-renovel-skin-ready] :is(button.renovel-default-save,button.renovel-transfer-button){min-height:44px;}}
html[data-renovel-skin-ready="true"] body,html[data-renovel-skin-ready="true"] #app{background:var(--bg-base)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .mgmt-page:has(.model-management),html[data-renovel-skin-ready="true"] .mgmt-page:has(.prompt-management){background:var(--bg-base)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .mgmt-page:has(.model-management) .mgmt-panel,html[data-renovel-skin-ready="true"] .mgmt-page:has(.prompt-management) .mgmt-panel{background:var(--surface-0)!important;border-color:var(--border-default)!important;box-shadow:var(--shadow-sm)!important;}
html[data-renovel-skin-ready="true"] .model-management .side-tools,html[data-renovel-skin-ready="true"] .prompt-management .side-tools{background:var(--surface-1)!important;border-color:var(--border-default)!important;}
html[data-renovel-skin-ready="true"] .model-management .model-item.active,html[data-renovel-skin-ready="true"] .prompt-management .tpl-item.active{background:var(--overlay-selected)!important;border-color:var(--border-default)!important;box-shadow:none!important;}
html[data-renovel-skin-ready="true"] .model-management .item-icon,html[data-renovel-skin-ready="true"] .model-management .provider-badge,html[data-renovel-skin-ready="true"] .prompt-management .tpl-icon{background:var(--surface-2)!important;border-color:var(--border-default)!important;color:var(--text-secondary)!important;}
html[data-renovel-skin-ready="true"] .model-management .name,html[data-renovel-skin-ready="true"] .model-management .detail-title,html[data-renovel-skin-ready="true"] .model-management .info-value,html[data-renovel-skin-ready="true"] .prompt-management .tpl-name,html[data-renovel-skin-ready="true"] .prompt-management .name-input{color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .model-management .side-sub,html[data-renovel-skin-ready="true"] .model-management .section-header,html[data-renovel-skin-ready="true"] .model-management .info-label,html[data-renovel-skin-ready="true"] .prompt-management .side-sub{color:var(--text-tertiary)!important;}
html[data-renovel-skin-ready="true"] .model-management .detail-toolbar,html[data-renovel-skin-ready="true"] .model-management .detail-content,html[data-renovel-skin-ready="true"] .model-management .info-item,html[data-renovel-skin-ready="true"] .model-management .info-tips{background:var(--surface-0)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .model-management .toolbar-btn,html[data-renovel-skin-ready="true"] .model-management .m-btn,html[data-renovel-skin-ready="true"] .prompt-management .m-btn.primary{background:var(--surface-2)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .model-management .toolbar-btn.primary,html[data-renovel-skin-ready="true"] .model-management .m-btn.primary{background:var(--accent-primary)!important;border-color:var(--accent-primary)!important;color:var(--accent-contrast)!important;}
html[data-renovel-skin-ready="true"] .renovel-transfer-panel .m-btn,html[data-renovel-skin-ready="true"] .model-management .m-btn,html[data-renovel-skin-ready="true"] .prompt-management .m-btn{background:var(--surface-1)!important;border:1px solid var(--border-default)!important;color:var(--text-primary)!important;box-shadow:var(--shadow-sm)!important;}
html[data-renovel-skin-ready="true"] .renovel-transfer-panel .m-btn:hover,html[data-renovel-skin-ready="true"] .model-management .m-btn:hover,html[data-renovel-skin-ready="true"] .prompt-management .m-btn:hover{background:var(--overlay-hover)!important;border-color:var(--accent-primary)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .renovel-transfer-panel .m-btn.primary,html[data-renovel-skin-ready="true"] .model-management .m-btn.primary,html[data-renovel-skin-ready="true"] .prompt-management .m-btn.primary{background:var(--accent-primary)!important;border-color:var(--accent-primary)!important;color:var(--accent-contrast)!important;}
html[data-renovel-skin-ready="true"] body button.renovel-default-save,html[data-renovel-skin-ready="true"] body button.renovel-transfer-button{background:var(--accent-primary)!important;border:1px solid var(--accent-primary)!important;color:var(--accent-contrast)!important;box-shadow:var(--shadow-sm)!important;}
html[data-renovel-skin-ready="true"] body button.renovel-default-save:hover,html[data-renovel-skin-ready="true"] body button.renovel-transfer-button:hover{background:var(--accent-hover)!important;border-color:var(--accent-hover)!important;color:var(--accent-contrast)!important;}
html[data-renovel-skin-ready="true"] body button.renovel-default-save *,html[data-renovel-skin-ready="true"] body button.renovel-transfer-button *{color:var(--accent-contrast)!important;}
html[data-renovel-skin-ready="true"] .model-management .m-btn.danger,html[data-renovel-skin-ready="true"] .prompt-management .m-btn.danger{background:var(--color-error-light)!important;border-color:var(--color-error)!important;color:var(--color-error)!important;}
html[data-renovel-skin-ready="true"] .model-management .arco-input-wrapper,html[data-renovel-skin-ready="true"] .model-management .arco-select-view,html[data-renovel-skin-ready="true"] .model-management .model-dialog .arco-modal-content,html[data-renovel-skin-ready="true"] .prompt-management .arco-input-wrapper,html[data-renovel-skin-ready="true"] .prompt-management .arco-select-view{background:var(--bg-input)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .model-management .arco-input,html[data-renovel-skin-ready="true"] .model-management .arco-select-view-value,html[data-renovel-skin-ready="true"] .prompt-management .arco-input{color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .prompt-management .code-textarea,html[data-renovel-skin-ready="true"] .prompt-management .field-textarea{background:var(--bg-input)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .pipeline-workspace{background:var(--bg-base)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .pipeline-header,html[data-renovel-skin-ready="true"] .sidebar-left,html[data-renovel-skin-ready="true"] .sidebar-right,html[data-renovel-skin-ready="true"] .stage-component,html[data-renovel-skin-ready="true"] .panel-footer{background:var(--surface-0)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;box-shadow:var(--shadow-sm)!important;}
html[data-renovel-skin-ready="true"] .stage-node .node-inner,html[data-renovel-skin-ready="true"] .stage-node.is-active .node-inner{background:var(--surface-1)!important;border-color:var(--border-strong)!important;}
html[data-renovel-skin-ready="true"] .stage-node .label-text,html[data-renovel-skin-ready="true"] .stage-node.is-active .label-text,html[data-renovel-skin-ready="true"] .chapter-item,html[data-renovel-skin-ready="true"] .chapter-item *{color:var(--text-secondary)!important;}
html[data-renovel-skin-ready="true"] .chapter-item:hover,html[data-renovel-skin-ready="true"] .chapter-active,html[data-renovel-skin-ready="true"] .chapter-active:hover{background:var(--overlay-hover)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center{background:var(--bg-base)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-device,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-transfer-log,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-transfer-errors{background:var(--surface-0)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;box-shadow:var(--shadow-sm)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-header h1,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card h2,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card h3,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card dt,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card dd,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card strong,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-device strong,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-progress-grid h3{color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card span,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card label,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card p,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-plan-item,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-scopes,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-progress-meta,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-progress-summary,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-transfer-log,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-transfer-errors{color:var(--text-secondary)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-plan,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-plan-item,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-project-progress-row{border-color:var(--border-default)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center input,html[data-renovel-skin-ready="true"] .renovel-sync-center select,html[data-renovel-skin-ready="true"] .renovel-sync-center textarea{background:var(--bg-input)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-eyebrow,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-description,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-card p,html[data-renovel-skin-ready="true"] .renovel-sync-center dt,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-empty{color:var(--text-tertiary)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-button{background:var(--surface-2)!important;border-color:var(--border-strong)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-button.primary{background:var(--accent-primary)!important;border-color:var(--accent-primary)!important;color:var(--accent-contrast)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-button.secondary{background:var(--accent-muted)!important;border-color:var(--accent-primary)!important;color:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-plan-item,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-scopes,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-progress-meta{color:var(--text-secondary)!important;border-color:var(--border-default)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-progress-track{background:var(--surface-2)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-progress-track>span{background:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-status{background:var(--surface-2)!important;color:var(--text-secondary)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-status.is-online,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-notice.is-success{background:color-mix(in srgb,var(--color-success) 12%,var(--surface-0))!important;color:var(--color-success)!important;}
html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-code,html[data-renovel-skin-ready="true"] .renovel-sync-center .renovel-sync-progress-meta strong{color:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] .renovel-model-role-field,html[data-renovel-skin-ready="true"] .renovel-template-default-panel,html[data-renovel-skin-ready="true"] .renovel-template-role-panel,html[data-renovel-skin-ready="true"] .renovel-project-template-role-panel,html[data-renovel-skin-ready="true"] .renovel-model-default-panel,html[data-renovel-skin-ready="true"] .renovel-project-model-role-panel{background:var(--surface-1)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .renovel-model-role-field>span,html[data-renovel-skin-ready="true"] .renovel-template-default-panel>div,html[data-renovel-skin-ready="true"] .renovel-template-role-panel>div,html[data-renovel-skin-ready="true"] .renovel-model-default-panel>div,html[data-renovel-skin-ready="true"] .renovel-project-model-role-panel>div{color:var(--text-secondary)!important;}
html[data-renovel-skin-ready="true"] select.renovel-summary-model,html[data-renovel-skin-ready="true"] select.renovel-rewrite-model,html[data-renovel-skin-ready="true"] select.renovel-summary-template,html[data-renovel-skin-ready="true"] select.renovel-rewrite-template{background:var(--bg-input)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] body .arco-input-wrapper,html[data-renovel-skin-ready="true"] body .arco-select-view,html[data-renovel-skin-ready="true"] body .arco-textarea-wrapper{background-color:var(--bg-input)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] body .arco-input,html[data-renovel-skin-ready="true"] body .arco-textarea,html[data-renovel-skin-ready="true"] body .arco-select-view-value{color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] body .arco-modal,html[data-renovel-skin-ready="true"] body .arco-modal-content,html[data-renovel-skin-ready="true"] body .arco-drawer{background:var(--surface-0)!important;color:var(--text-primary)!important;border-color:var(--border-default)!important;}
html[data-renovel-skin-ready] :is(.mgmt-header,.editor-head,.section-header,.panel-footer){border-color:var(--border-default)!important;}
html[data-renovel-skin-ready] :is(.model-management,.prompt-management){color:var(--text-primary)!important;}
html[data-renovel-skin-ready] :is(.mgmt-subtitle,.empty-desc,.info-tips,.info-tips svg){color:var(--text-tertiary)!important;}
html[data-renovel-skin-ready] :is(.model-item,.tpl-item):hover{background:var(--overlay-hover)!important;border-color:var(--border-default)!important;}
html[data-renovel-skin-ready] :is(.default-flag,.default-tag){background:var(--accent-muted)!important;color:var(--accent-primary)!important;border-color:var(--accent-primary)!important;}
html[data-renovel-skin-ready] :is(.m-btn.primary,.toolbar-btn.primary,.arco-btn-primary){background:var(--accent-primary)!important;color:var(--accent-contrast)!important;border-color:var(--accent-primary)!important;}
html[data-renovel-skin-ready] :is(.m-btn.primary,.toolbar-btn.primary,.arco-btn-primary):hover:not(:disabled){background:var(--accent-hover)!important;border-color:var(--accent-hover)!important;color:var(--accent-contrast)!important;}
html[data-renovel-skin-ready] :is(.toolbar-btn.danger,.m-btn.danger){color:var(--color-danger)!important;border-color:var(--color-danger)!important;background:var(--color-error-light)!important;}
html[data-renovel-skin-ready] .stage-node.is-clickable:hover .node-inner{border-color:var(--accent-primary)!important;box-shadow:var(--focus-ring)!important;}
html[data-renovel-skin-ready] :is(.stage-node.is-active,.status-process) .label-text{color:var(--accent-primary)!important;}
html[data-renovel-skin-ready] :is(.glass,.surface-glass,.amber-glass,.arco-card,.arco-card-header){background:var(--surface-0)!important;color:var(--text-primary)!important;border-color:var(--border-default)!important;}
html[data-renovel-skin-ready] .renovel-scene-annotations{background:var(--color-info-light)!important;color:var(--text-primary)!important;border-color:var(--accent-primary)!important;}
html[data-renovel-skin-ready] :is(.renovel-scene-annotations-title,.renovel-scene-annotation-tag){color:var(--accent-primary)!important;}
html[data-renovel-skin-ready] :is(.renovel-scene-annotations-title span,.renovel-scene-annotation-text){color:var(--text-secondary)!important;}
html[data-renovel-skin-ready] :is(.renovel-scene-match,.renovel-scene-label){background:var(--accent-muted)!important;color:var(--text-primary)!important;border-color:var(--accent-primary)!important;}

/* Lazy progress views ship after the base workbench bundle. Keep their outer
   layouts transparent and map every visual sheet back to the shared tokens. */
html[data-renovel-skin-ready="true"] :is(.summary-layout,.rewrite-content,.result-section,.chapter-compare,.stage-panel,.context-panel,.panel-content,.panel-body,.manual-panel,.stats-content,.chapter-navigation){color:var(--text-primary)!important;border-color:var(--border-default)!important;}
html[data-renovel-skin-ready="true"] :is(.summary-card,.identify-card,.tab-state,.file-ticket){background:var(--surface-1)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] :is(.character-tag,.event-item,.marker-item){background:var(--surface-2)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .event-number{background:var(--accent-muted)!important;color:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] :is(.marker-tag,.category-info){background:var(--accent-muted)!important;border-color:var(--accent-primary)!important;color:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] .category-success{border-color:var(--color-success)!important;color:var(--color-success)!important;}
html[data-renovel-skin-ready="true"] .category-warning{border-color:var(--color-warning)!important;color:var(--color-warning)!important;}
html[data-renovel-skin-ready="true"] .category-danger{border-color:var(--color-danger)!important;color:var(--color-danger)!important;}
html[data-renovel-skin-ready="true"] :is(.summary-layout,.identify-card,.rewrite-content,.result-section) :is(.plot-text,.character-name,.character-desc,.event-text,.marker-desc,.marker-description,.tab-state h3,.tab-state p){border-color:var(--border-default)!important;}
html[data-renovel-skin-ready="true"] :is(.empty-content,.empty-state,.empty-stage){color:var(--text-secondary)!important;}

/* The compare sheet is the long-form reading surface. The recovered chunk
   hard-codes a dark sheet and light copy, which makes the light palette fail. */
html[data-renovel-skin-ready="true"] .stage-container{--text-primary:var(--color-text);--text-secondary:var(--color-text-secondary);--text-muted:var(--color-text-tertiary);--accent-hover:var(--color-accent-hover);background:var(--bg-base)!important;color:var(--color-text)!important;}
html[data-renovel-skin-ready="true"] :is(.prose-content,.paragraph){color:var(--color-text)!important;}
html[data-renovel-skin-ready="true"] :is(.stage-content-box,.chapter-header){background:var(--surface-0)!important;color:var(--color-text)!important;border-color:var(--border-default)!important;}
html[data-renovel-skin-ready="true"] :is(.compare-dialog,.compare-dialog .arco-modal,.compare-dialog .arco-modal-content){background:var(--surface-0)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .compare-panel{background:var(--surface-0)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .compare-panel :is(.panel-content,.text-layer){background:transparent!important;background-image:none!important;}
html[data-renovel-skin-ready="true"] :is(.text-layer,.compare-paragraph){color:var(--text-primary)!important;caret-color:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] .panel-meta{background:transparent!important;border-color:var(--border-default)!important;color:var(--text-secondary)!important;}
html[data-renovel-skin-ready="true"] .meta-label{color:var(--text-tertiary)!important;}
html[data-renovel-skin-ready="true"] .diff-del{background:var(--color-error-light)!important;border-color:var(--color-danger)!important;color:var(--color-danger)!important;}
html[data-renovel-skin-ready="true"] .diff-ins{background:var(--color-success-light)!important;border-color:var(--color-success)!important;color:var(--color-success)!important;}
html[data-renovel-skin-ready="true"] .diff-del:hover{background:color-mix(in srgb,var(--color-danger) 22%,var(--surface-0))!important;}
html[data-renovel-skin-ready="true"] .diff-ins:hover{background:color-mix(in srgb,var(--color-success) 22%,var(--surface-0))!important;}

/* Later parity rules in Progress.css contain fixed dark values. These
   selectors intentionally sit at the compatibility boundary instead of
   patching generated, hashed assets. */
html[data-renovel-skin-ready="true"] .pipeline-workspace{background:var(--bg-base)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] :is(.pipeline-header,.sidebar-left,.sidebar-right,.stage-component,.panel-footer){background:var(--surface-0)!important;border-color:var(--border-default)!important;color:var(--text-primary)!important;}
html[data-renovel-skin-ready="true"] .progress-stage-indicator :is(.progress-track,.progress-fill){border-color:var(--border-default)!important;}
html[data-renovel-skin-ready="true"] .progress-stage-indicator .progress-track{background:var(--border-default)!important;}
html[data-renovel-skin-ready="true"] .progress-stage-indicator .progress-fill{background:var(--text-tertiary)!important;}
html[data-renovel-skin-ready="true"] .stage-node .node-inner{background:var(--surface-1)!important;border-color:var(--border-strong)!important;}
html[data-renovel-skin-ready="true"] .stage-node :is(.node-number,.label-text){color:var(--text-tertiary)!important;}
html[data-renovel-skin-ready="true"] :is(.stage-node.is-active,.status-process) .node-inner{border-color:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] :is(.stage-node.is-active,.status-process) .label-text{color:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] .action-btn-main.primary{background:var(--accent-muted)!important;border-color:var(--accent-primary)!important;color:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] .file-ticket:hover{background:var(--overlay-hover)!important;border-color:var(--accent-primary)!important;}
html[data-renovel-skin-ready="true"] :is(.message-avatar.user,.message-item.user .message-text){background:var(--accent-primary)!important;color:var(--accent-contrast)!important;}
html[data-renovel-skin-ready="true"] :is(.stat-item.error,.action-btn.danger,.badge-critical,.badge-error,.error-icon-wrapper){border-color:var(--color-danger)!important;}
html[data-renovel-skin-ready="true"] :is(.badge-critical,.badge-error,.error-icon-wrapper){background:var(--color-error-light)!important;color:var(--color-danger)!important;}
html[data-renovel-skin-ready="true"] :is(.stat-item.warning,.action-btn.warning,.badge-warning){border-color:var(--color-warning)!important;}
html[data-renovel-skin-ready="true"] .badge-warning{background:var(--color-warning-light)!important;color:var(--color-warning)!important;}
html[data-renovel-skin-ready="true"] :is(.action-btn.success,.action-btn-main.success){border-color:var(--color-success)!important;color:var(--color-success)!important;}

/* A custom image is painted once by the document runtime. Let it show through
   the workspace shell, retain high-opacity chrome, and use one reading-sheet
   veil instead of stacking translucent backgrounds on every child. */
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] :is(body,#app,.main-container,.pipeline-workspace,.workspace-main,.workspace-content,.pipeline-stage,.chapter-compare,.compare-container){background-color:transparent!important;background-image:none!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] :is(.pipeline-header,.sidebar-left,.sidebar-right,.stage-component,.panel-footer){background:color-mix(in srgb,var(--surface-0) 94%,transparent)!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] .stage-component:has(.chapter-compare){background:transparent!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] :is(.stage-component:has(.stage-content-box),.stage-container,.stage-main-view,.rewrite-content,.stage-content-scroll,.stage-content-inner,.prose-content){background:transparent!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] :is(.stage-content-box,.chapter-header){background:color-mix(in srgb,var(--bg-base) 62%,transparent)!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] :is(.summary-card,.identify-card,.tab-state,.file-ticket){background:color-mix(in srgb,var(--surface-1) 92%,transparent)!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] :is(.character-tag,.event-item,.marker-item){background:color-mix(in srgb,var(--surface-2) 90%,transparent)!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] :is(.compare-dialog,.compare-dialog .arco-modal,.compare-dialog .arco-modal-content,.compare-dialog .arco-modal-body){background:transparent!important;background-image:none!important;}
/* A translucent comparison sheet must reveal the wallpaper, not the reader
   beneath it. Arco unmounts this dialog on close, so visibility restores
   automatically; the explicit dialog rule also supports an embedded modal. */
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] body:has(.arco-modal-container.compare-dialog) #app{visibility:hidden!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] .arco-modal-container.compare-dialog{visibility:visible!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] .compare-panel{background:color-mix(in srgb,var(--bg-base) 62%,transparent)!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] .compare-panel :is(.panel-content,.text-layer){background:transparent!important;background-image:none!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] :is(.project-item,.side-tools,.detail-footer,.mgmt-header){background:color-mix(in srgb,var(--surface-0) 90%,transparent)!important;}
html[data-renovel-skin-ready="true"][data-renovel-theme-mode="custom"] :is(.project-item.active,.model-item.active,.tpl-item.active){background:color-mix(in srgb,var(--accent-primary) 18%,var(--surface-0))!important;}
`;

  // packages/skin/src/runtime.ts
  function usesHostWallpaper(doc) {
    return doc.defaultView?.frameElement?.classList?.contains("novel-workbench-frame") ?? false;
  }
  function applyCachedSelection(doc) {
    const selection = readSelectionFromStorage();
    let skin = null;
    if (selection.mode === "custom") {
      try {
        const snapshot = JSON.parse(doc.defaultView?.localStorage.getItem(SKIN_TOKEN_SNAPSHOT_KEY) ?? "null");
        const tokens = snapshot?.tokens ?? snapshot;
        const valid = tokens && Object.keys(NIGHT_TOKENS).every((key) => key === "backgroundOpacity" ? Number.isFinite(tokens[key]) : typeof tokens[key] === "string" && /^#[0-9a-f]{6}$/i.test(tokens[key]));
        if (valid && (!snapshot.skinId || snapshot.skinId === selection.customSkinId)) {
          const tone = snapshot.tone === "light" || snapshot.tone === "dark" ? snapshot.tone : parseInt(tokens.background.slice(1, 3), 16) > 128 ? "light" : "dark";
          skin = { ...createBuiltinSkin(tone), id: selection.customSkinId ?? "", tokens, tone };
        }
      } catch {
      }
    }
    return applySelection(doc, selection, skin);
  }
  function installSkinStyles(doc, legacy = false) {
    doc.documentElement.dataset.renovelWallpaperOwner = usesHostWallpaper(doc) ? "host" : "self";
    const id = "renovel-skin-shared-styles";
    if (doc.getElementById(id)) return;
    const style = doc.createElement("style");
    style.id = id;
    style.textContent = (legacy ? LEGACY_THEME_CSS : "") + `
    html[data-renovel-skin-ready] { background-color:var(--bg-base); }
    html[data-renovel-skin-ready] body { background-color:var(--bg-base);color:var(--text-primary); }
    html[data-renovel-skin-ready] :is(.main-container,.mgmt-page,.pipeline-workspace,.renovel-sync-center,.renovel-settings-center) {
      background-color:var(--bg-base)!important;background-image:none!important;
    }
    html[data-renovel-theme-mode="custom"] body { isolation:isolate; }
    html[data-renovel-theme-mode="custom"] body::before {
      content:"";position:fixed;inset:0;z-index:-1;pointer-events:none;
      background-image:linear-gradient(135deg,color-mix(in srgb,var(--bg-base) 8%,transparent),color-mix(in srgb,var(--bg-base) 14%,transparent)),var(--renovel-skin-image);
      background-size:cover;background-position:center;background-repeat:no-repeat;opacity:1;
    }
    html[data-renovel-theme-mode="custom"][data-renovel-wallpaper-owner="host"],
    html[data-renovel-theme-mode="custom"][data-renovel-wallpaper-owner="host"] body {
      background:transparent!important;
    }
    html[data-renovel-theme-mode="custom"][data-renovel-wallpaper-owner="host"] body::before {
      display:none!important;
    }
    html[data-renovel-theme-mode="custom"] :is(#app,#root,.app-container,.app-content,.app-layout,.main-container,.mgmt-page,.pipeline-workspace,.renovel-sync-center,.renovel-settings-center,.novel-workbench-host,.novel-workbench-frame) {
      background-color:transparent!important;background-image:none!important;
    }
    html[data-renovel-theme-mode="custom"] :is(.card,.app-sidebar,.mobile-nav,.modal,.renovel-settings-card,.renovel-sync-card,.mgmt-panel,.side-tools,.detail-content,.pipeline-header,.sidebar-left,.sidebar-right,.stage-component,.panel-footer,.arco-modal-content,.arco-drawer) {
      -webkit-backdrop-filter:blur(5px) saturate(1.15);backdrop-filter:blur(5px) saturate(1.15);
      box-shadow:inset 0 1px 0 color-mix(in srgb,var(--text-primary) 12%,transparent),var(--shadow-card);
    }
    html[data-renovel-theme-mode="custom"] .renovel-settings-card {
      background:var(--surface-0)!important;
    }
    html[data-renovel-skin-ready] :is(button,input,textarea,select,a):focus-visible { outline:2px solid var(--accent-primary);outline-offset:3px; }
    html[data-renovel-skin-ready] :is(input[type=checkbox],input[type=range]) { accent-color:var(--accent-primary); }
    @media(prefers-reduced-motion:reduce){html[data-renovel-skin-ready] *,html[data-renovel-skin-ready] *::before,html[data-renovel-skin-ready] *::after{animation-duration:.01ms!important;transition-duration:.01ms!important;scroll-behavior:auto!important;}}
  `;
    doc.head.appendChild(style);
  }
  function createSkinRuntime(repository2 = createSkinRepository()) {
    let doc;
    let view;
    let activeUrl;
    let pending;
    let revision = 0;
    let disposed = false;
    let subscribed = false;
    let scheme;
    let portrait;
    let appliedKey = "";
    let appliedResult;
    async function paint() {
      const selection = await repository2.getSelection();
      const skin = selection.mode === "custom" && selection.customSkinId ? await repository2.getSkin(selection.customSkinId) : null;
      const target = (view?.innerWidth ?? 1280) <= 900 ? "mobile" : "desktop";
      const systemDark = selection.mode === "system" && view?.matchMedia?.("(prefers-color-scheme: dark)").matches;
      const key = JSON.stringify([selection.mode, selection.customSkinId, selection.updatedAt, skin?.updatedAt, target, systemDark]);
      if (key === appliedKey && appliedResult) return appliedResult;
      let nextUrl;
      if (skin && !usesHostWallpaper(doc)) {
        const blob = await repository2.readAsset(skin.id, target);
        if (disposed) return { selection, tokens: skin.tokens, tone: skin.tone };
        nextUrl = URL.createObjectURL(blob);
      }
      if (disposed) {
        if (nextUrl) URL.revokeObjectURL(nextUrl);
        return { selection, tokens: skin?.tokens ?? NIGHT_TOKENS, tone: skin?.tone ?? "dark" };
      }
      const result = applySelection(doc, selection, skin, nextUrl);
      if (activeUrl) URL.revokeObjectURL(activeUrl);
      activeUrl = nextUrl;
      appliedKey = key;
      appliedResult = result;
      view?.dispatchEvent(new CustomEvent("renovel-skin-applied", { detail: result.selection }));
      return result;
    }
    function apply(override) {
      if (disposed) return Promise.reject(new Error("\u76AE\u80A4\u8FD0\u884C\u65F6\u5DF2\u91CA\u653E"));
      doc = override ?? doc ?? document;
      view = doc.defaultView;
      revision++;
      if (!pending) pending = (async () => {
        while (true) {
          const applied = revision;
          try {
            const result = await paint();
            if (applied === revision || disposed) return result;
          } catch (error) {
            if (applied === revision || disposed) throw error;
          }
        }
      })().finally(() => {
        pending = void 0;
      });
      return pending;
    }
    const refresh = () => {
      if (!disposed) void apply().catch(reportError);
    };
    const reportError = (error) => view?.dispatchEvent(new CustomEvent("renovel-skin-error", { detail: error }));
    const onStorage = (event) => {
      if (event.key === SKIN_SELECTION_KEY || event.key === SKIN_TOKEN_SNAPSHOT_KEY) refresh();
    };
    const onMessage = (event) => {
      if (event.origin === view?.location.origin && event.data?.type === "renovel-skin-change") {
        refresh();
        view?.dispatchEvent(new Event("renovel-skin-library-change"));
      }
    };
    function subscribe() {
      if (subscribed || !view) return;
      subscribed = true;
      view.addEventListener("storage", onStorage);
      view.addEventListener("renovel-skin-change", refresh);
      view.addEventListener("message", onMessage);
      scheme = view.matchMedia?.("(prefers-color-scheme: dark)");
      portrait = view.matchMedia?.("(max-width: 900px)");
      scheme?.addEventListener("change", refresh);
      portrait?.addEventListener("change", refresh);
    }
    return {
      repository: repository2,
      apply,
      async initialize(override) {
        doc = override ?? document;
        view = doc.defaultView;
        applyCachedSelection(doc);
        installSkinStyles(doc);
        subscribe();
        return apply(doc);
      },
      async setMode(mode, customSkinId = null) {
        await repository2.setSelection(normalizeSelection({ mode, customSkinId, updatedAt: Date.now() }));
        return apply();
      },
      dispose() {
        disposed = true;
        view?.removeEventListener("storage", onStorage);
        view?.removeEventListener("renovel-skin-change", refresh);
        view?.removeEventListener("message", onMessage);
        scheme?.removeEventListener("change", refresh);
        portrait?.removeEventListener("change", refresh);
        if (activeUrl) URL.revokeObjectURL(activeUrl);
        activeUrl = void 0;
      }
    };
  }

  // packages/skin/src/reading.css
  var reading_default = '/* One reading surface for merged chapters, rewrite prose, and comparison/edit text. */\r\nhtml[data-renovel-skin-ready] {\r\n  --renovel-reading-font-family: "Noto Serif SC", "Source Han Serif SC", STSong, SimSun, "Songti SC", "Songti TC", PMingLiU, MingLiU, Georgia, "Times New Roman", serif;\r\n  --renovel-reading-font-size: 1.125rem;\r\n  --renovel-reading-line-height: 1.65;\r\n  --renovel-reading-paragraph-gap: .75rem;\r\n  --renovel-reading-inline-space: 24px;\r\n  --renovel-reading-block-space: 20px;\r\n  --renovel-reading-max-width: 1100px;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] :is(.prose-content, .chapter-compare .text-layer) {\r\n  font-family: var(--renovel-reading-font-family) !important;\r\n  font-size: var(--renovel-reading-font-size) !important;\r\n  line-height: var(--renovel-reading-line-height) !important;\r\n  color: var(--text-primary) !important;\r\n  letter-spacing: .02em;\r\n  word-spacing: .1em;\r\n  text-rendering: optimizeLegibility;\r\n  -webkit-font-smoothing: antialiased;\r\n  -moz-osx-font-smoothing: grayscale;\r\n  font-feature-settings: "kern" 1, "liga" 1;\r\n  overflow-wrap: anywhere;\r\n  word-break: break-word;\r\n  min-width: 0;\r\n  box-sizing: border-box;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] :is(.prose-content .paragraph, .prose-content .renovel-illustrated-reader > p, .chapter-compare .text-layer .compare-paragraph) {\r\n  margin: 0 0 var(--renovel-reading-paragraph-gap) !important;\r\n  font-family: inherit !important;\r\n  font-size: inherit !important;\r\n  line-height: inherit !important;\r\n  color: var(--text-primary) !important;\r\n  letter-spacing: inherit;\r\n  word-spacing: inherit;\r\n  white-space: pre-wrap;\r\n  overflow-wrap: anywhere;\r\n  word-break: break-word;\r\n  hyphens: auto;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] :is(.prose-content .paragraph, .prose-content .renovel-illustrated-reader > p, .chapter-compare .text-layer .compare-paragraph):last-child {\r\n  margin-bottom: 0 !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] :is(.stage-content-inner:has(> .prose-content), .chapter-compare .text-layer) {\r\n  width: 100% !important;\r\n  max-width: var(--renovel-reading-max-width) !important;\r\n  margin-inline: auto !important;\r\n  padding: var(--renovel-reading-block-space) var(--renovel-reading-inline-space) !important;\r\n  box-sizing: border-box;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .chapter-compare .compare-container {\r\n  padding: 0 !important;\r\n  gap: 0 !important;\r\n  min-width: 0;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .compare-dialog .arco-modal-body {\r\n  padding: 0 !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .chapter-compare .compare-container > .compare-panel {\r\n  min-width: 0;\r\n  border: 0 !important;\r\n  border-radius: 0 !important;\r\n  box-shadow: none !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .chapter-compare .compare-panel .panel-meta {\r\n  padding-inline: var(--renovel-reading-inline-space) !important;\r\n}\r\n\r\n/* Preserve the existing scroll owner and edit/diff modes; remove only nested framing. */\r\nhtml[data-renovel-skin-ready] :is(.compare-dialog .arco-modal-content, .compare-dialog .arco-modal-body, .chapter-compare .panel-content, [data-renovel-reading-view] .stage-content-box) {\r\n  box-shadow: none !important;\r\n}\r\n\r\n@media (max-width: 900px) {\r\n  html[data-renovel-skin-ready] {\r\n    --renovel-reading-font-size: clamp(16px, 4.2vw, 18px);\r\n    --renovel-reading-inline-space: 12px;\r\n    --renovel-reading-block-space: 12px;\r\n    --renovel-reading-max-width: 100%;\r\n  }\r\n\r\n  html[data-renovel-skin-ready] .chapter-compare .compare-container {\r\n    width: 100% !important;\r\n    max-width: none !important;\r\n    margin: 0 !important;\r\n  }\r\n\r\n  html[data-renovel-skin-ready] :is(.chapter-compare .compare-panel .panel-content, .chapter-compare .compare-panel .text-layer) {\r\n    max-width: 100% !important;\r\n    min-width: 0;\r\n  }\r\n\r\n  html[data-renovel-skin-ready] .chapter-compare .mode-toggles .toggle-item {\r\n    min-width: 44px;\r\n    min-height: 44px;\r\n  }\r\n}\r\n';

  // packages/skin/src/project-overlays.css
  var project_overlays_default = '/* Project operations and the recovered wizard share the active skin palette. */\r\nhtml[data-renovel-skin-ready] {\r\n  --renovel-project-busy-mask: color-mix(in srgb, var(--color-surface) 32%, transparent);\r\n}\r\n\r\nhtml[data-renovel-skin-ready] :is(.creating-overlay, .arco-spin-mask),\r\nhtml[data-renovel-skin-ready] .pipeline-workspace > :is(.loading-overlay, .error-overlay) {\r\n  background: var(--renovel-project-busy-mask) !important;\r\n  color: var(--text-primary) !important;\r\n  backdrop-filter: blur(6px);\r\n  -webkit-backdrop-filter: blur(6px);\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .creating-content {\r\n  padding: 24px 32px;\r\n  max-width: calc(100vw - 48px);\r\n  box-sizing: border-box;\r\n  border: 1px solid var(--border-default);\r\n  border-radius: var(--radius-lg, 16px);\r\n  background: var(--surface-0);\r\n  color: var(--text-primary);\r\n  box-shadow: var(--shadow-lg);\r\n  backdrop-filter: blur(16px);\r\n  -webkit-backdrop-filter: blur(16px);\r\n}\r\n\r\nhtml[data-renovel-skin-ready] :is(.creating-content h3, .wizard-page .loading-title, .wizard-page .empty-title) {\r\n  color: var(--text-primary) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] :is(.creating-content p, .wizard-page .loading-desc, .wizard-page .empty-desc) {\r\n  color: var(--text-secondary) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] :is(.creating-content .spinner, .wizard-page .loading-spinner) {\r\n  border-radius: 50% !important;\r\n  border-color: var(--border-default) !important;\r\n  border-top-color: var(--accent-primary) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .arco-spin-mask-icon {\r\n  color: var(--accent-primary) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page {\r\n  color: var(--text-primary) !important;\r\n  background: var(--color-background) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page :is(.wizard-container, .wizard-sidebar, .wizard-main, .bottom-dock) {\r\n  background: var(--surface-0) !important;\r\n  color: var(--text-primary) !important;\r\n  border-color: var(--border-default) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page :is(.wizard-sidebar, .bottom-dock) {\r\n  backdrop-filter: blur(12px);\r\n  -webkit-backdrop-filter: blur(12px);\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page :is(.panel-card, .selected-model-card, .config-section, .preview-section, .info-group, .book-preview-container, .mode-card, .output-selector, .dropzone-container, .confirm-value, .path-box) {\r\n  background: var(--surface-1) !important;\r\n  border-color: var(--border-default) !important;\r\n  color: var(--text-primary) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page :is(.content-area, .step-content, .content-body, .steps-navigation) {\r\n  background: transparent !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page .step-circle {\r\n  background: var(--surface-2) !important;\r\n  color: var(--text-secondary) !important;\r\n  border-color: var(--border-default) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page .step-item.active .step-circle {\r\n  background: var(--accent-muted) !important;\r\n  color: var(--accent-primary) !important;\r\n  border-color: var(--accent-primary) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page .step-item.completed .step-circle {\r\n  background: var(--color-success-light) !important;\r\n  color: var(--color-success) !important;\r\n  border-color: var(--color-success) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page :is(.sidebar-title, .step-title, .model-name, .info-value, .group-title, .section-title) {\r\n  color: var(--text-primary) !important;\r\n}\r\n\r\nhtml[data-renovel-skin-ready] .wizard-page :is(.step-desc, .hint-text, .step-subtitle, .param-label, .info-label) {\r\n  color: var(--text-secondary) !important;\r\n}\r\n\r\n/* Avoid stacking multiple opaque parent sheets over a custom background. */\r\nhtml[data-renovel-skin-ready][data-renovel-theme-mode="custom"] :is(.wizard-page, .wizard-page .wizard-container) {\r\n  background: transparent !important;\r\n}\r\n';

  // packages/skin/src/legacy-entry.ts
  var repository = createSkinRepository();
  var runtime = createSkinRuntime(repository);
  applyCachedSelection(document);
  installSkinStyles(document, true);
  var readingStyle = document.createElement("style");
  readingStyle.id = "renovel-shared-reading-styles";
  readingStyle.textContent = reading_default;
  document.head.appendChild(readingStyle);
  var projectOverlayStyle = document.createElement("style");
  projectOverlayStyle.id = "renovel-project-overlay-styles";
  projectOverlayStyle.textContent = project_overlays_default;
  document.head.appendChild(projectOverlayStyle);
  var api = {
    ...runtime,
    preview: previewSkin,
    getSelection: repository.getSelection.bind(repository),
    setSelection: async (...args) => {
      await repository.setSelection(...args);
      return runtime.apply();
    },
    listSkins: repository.listSkins.bind(repository),
    getSkin: repository.getSkin.bind(repository),
    createSkin: repository.createSkin.bind(repository),
    updateSkin: repository.updateSkin.bind(repository),
    deleteSkin: repository.deleteSkin.bind(repository),
    readAsset: repository.readAsset.bind(repository),
    subscribe(listener) {
      const events = ["renovel-skin-change", "renovel-skin-applied", "renovel-skin-library-change"];
      events.forEach((event) => window.addEventListener(event, listener));
      return () => events.forEach((event) => window.removeEventListener(event, listener));
    }
  };
  Object.assign(window, { __RENOVEL_SKIN__: api });
  var start = () => {
    void runtime.initialize().catch((error) => window.dispatchEvent(new CustomEvent("renovel-skin-error", { detail: error })));
  };
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start, { once: true });
  else start();
})();
