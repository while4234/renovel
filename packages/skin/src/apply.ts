import {
  DAY_TOKENS,
  NIGHT_TOKENS,
  type SkinRecord,
  type SkinSelection,
  type SkinTokens,
} from "./model.ts";

export interface ApplySelectionResult {
  selection: SkinSelection;
  tokens: SkinTokens;
  tone: "light" | "dark";
}

export function applySelection(
  targetDocument: Document,
  selection: SkinSelection,
  skin: SkinRecord | null = null,
  backgroundUrl?: string,
): ApplySelectionResult {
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
    // Arco defines its own color variables directly on `body`.  A value set
    // only on `:root` is therefore shadowed by those declarations (most
    // visible in the light theme, where cards kept their dark defaults).
    // Mirror the semantic token map on body so both the recovered Workbench
    // variables and Arco's variables resolve to the selected palette.
    setTokenProperties(body, resolved.tokens, resolved.tone, glass);
  }
  return { selection, tokens: resolved.tokens, tone: resolved.tone };
}

export function resolveTokens(
  selection: SkinSelection,
  skin: SkinRecord | null,
  view: Window | null = typeof window === "undefined" ? null : window,
): { tokens: SkinTokens; tone: "light" | "dark" } {
  if (selection.mode === "custom" && skin) return { tokens: skin.tokens, tone: skin.tone };
  if (selection.mode === "light") return { tokens: DAY_TOKENS, tone: "light" };
  if (selection.mode === "system") {
    const dark = view?.matchMedia?.("(prefers-color-scheme: dark)").matches ?? true;
    return dark ? { tokens: NIGHT_TOKENS, tone: "dark" } : { tokens: DAY_TOKENS, tone: "light" };
  }
  return { tokens: NIGHT_TOKENS, tone: "dark" };
}

export function setTokenProperties(root: HTMLElement, tokens: SkinTokens, tone: "light" | "dark" = inferTone(tokens), glass = false): void {
  const light = tone === "light";
  const panel = glass ? rgba(tokens.surface, 0.58) : tokens.surface;
  const mutedPanel = glass ? rgba(tokens.surfaceMuted, 0.5) : tokens.surfaceMuted;
  const raisedPanel = glass ? rgba(tokens.surfaceElevated, 0.54) : tokens.surfaceElevated;
  const pageBackground = glass ? rgba(tokens.background, 0.28) : tokens.background;
  const hover = light ? mix(tokens.background, tokens.text, 0.055) : mix(tokens.surface, "#ffffff", 0.08);
  const active = light ? mix(tokens.background, tokens.text, 0.1) : mix(tokens.surface, "#ffffff", 0.14);
  const input = glass ? rgba(light ? tokens.surface : tokens.background, 0.58)
    : light ? tokens.surface : mix(tokens.background, "#000000", 0.18);
  const sidebar = glass ? panel : light ? mix(tokens.background, tokens.surface, 0.5) : tokens.background;
  const overlayHover = rgba(light ? tokens.text : "#ffffff", light ? 0.055 : 0.04);
  const overlayActive = rgba(light ? tokens.text : "#ffffff", light ? 0.085 : 0.06);
  const overlaySelected = rgba(light ? tokens.accent : "#ffffff", light ? 0.13 : 0.08);
  const colorBgOverlay = rgba(light ? tokens.text : "#000000", glass ? 0.2 : light ? 0.24 : 0.6);
  const mask = rgba(light ? tokens.text : "#000000", glass ? 0.28 : light ? 0.42 : 0.6);
  const shadow = light ? "23,32,51" : "0,0,0";
  const shadowAlpha = light ? [0.08, 0.12, 0.18, 0.22] : [0.3, 0.4, 0.5, 0.6];
  const values: Record<string, string> = {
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
    "--shadow-l3": `0 8px 24px rgba(${shadow}, ${shadowAlpha[2]})`,
  };
  for (const [name, value] of Object.entries(values)) root.style.setProperty(name, value);
  // Arco consumes RGB triplets instead of CSS colors for its ten-step ramps.
  for (const [name, color] of Object.entries({ primary: tokens.accent, arcoblue: tokens.accent, success: tokens.success, warning: tokens.warning, danger: tokens.danger })) {
    for (let step = 1; step <= 10; step++) {
      const adjusted = step === 6 ? color : step < 6
        ? mix(tokens.surface, color, step / 6)
        : mix(color, tokens.text, (step - 6) * 0.09);
      root.style.setProperty(`--${name}-${step}`, parseHex(adjusted)?.join(",") ?? "0,0,0");
    }
  }
}

function inferTone(tokens: SkinTokens): "light" | "dark" {
  return tokens.background === DAY_TOKENS.background ? "light" : "dark";
}

function mix(first: string, second: string, amount: number): string {
  const a = parseHex(first);
  const b = parseHex(second);
  if (!a || !b) return first;
  const ratio = Math.max(0, Math.min(1, amount));
  return `#${[0, 1, 2].map((index) => Math.round(a[index] * (1 - ratio) + b[index] * ratio).toString(16).padStart(2, "0")).join("")}`;
}

function rgba(hex: string, alpha: number): string {
  const rgb = parseHex(hex);
  if (!rgb) return hex;
  return `rgba(${rgb.join(",")},${Math.max(0, Math.min(1, alpha))})`;
}

function parseHex(hex: string): [number, number, number] | null {
  const value = hex.trim().replace(/^#/, "");
  if (!/^[0-9a-f]{6}$/i.test(value)) return null;
  return [parseInt(value.slice(0, 2), 16), parseInt(value.slice(2, 4), 16), parseInt(value.slice(4), 16)];
}

function quoteCssUrl(value: string): string {
  return `"${value.replaceAll("\\", "\\\\").replaceAll('"', '\\"').replaceAll("\n", "")}"`;
}
