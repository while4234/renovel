export type SkinMode = "dark" | "light" | "custom" | "system";

export type SkinTone = "light" | "dark";

export type SkinAssetTarget = "original" | "desktop" | "mobile";

export interface SkinFocus {
  x: number;
  y: number;
  scale: number;
}

export interface SkinSource {
  mime: string;
  byteLength: number;
  width: number;
  height: number;
  sha256: string;
}

export interface SkinAssets {
  originalKey: string;
  desktopKey: string;
  mobileKey: string;
}

export interface SkinTokens {
  background: string;
  surface: string;
  surfaceMuted: string;
  surfaceElevated: string;
  text: string;
  textSecondary: string;
  textTertiary: string;
  border: string;
  borderStrong: string;
  accent: string;
  accentHover: string;
  accentContrast: string;
  success: string;
  warning: string;
  danger: string;
  backgroundOverlay: string;
  backgroundOpacity: number;
}

export interface SkinRecord {
  id: string;
  schemaVersion: 1;
  name: string;
  description?: string;
  builtin?: boolean;
  createdAt: number;
  updatedAt: number;
  tone: SkinTone;
  focus: SkinFocus;
  source: SkinSource;
  tokens: SkinTokens;
  assets: SkinAssets;
}

export interface SkinSelection {
  schemaVersion: 1;
  mode: SkinMode;
  customSkinId: string | null;
  updatedAt: number;
}

export interface CreateSkinOptions {
  name?: string;
  description?: string;
  focus?: Partial<SkinFocus>;
  applyAfterCreate?: boolean;
}

export interface SkinPatch {
  name?: string;
  description?: string;
  focus?: Partial<SkinFocus>;
  tokens?: SkinTokens;
}

export interface SkinRepository {
  getSelection(): Promise<SkinSelection>;
  setSelection(selection: SkinSelection): Promise<void>;
  listSkins(): Promise<SkinRecord[]>;
  getSkin(id: string): Promise<SkinRecord | null>;
  createSkin(file: File, options?: CreateSkinOptions): Promise<SkinRecord>;
  updateSkin(id: string, patch: SkinPatch): Promise<SkinRecord>;
  deleteSkin(id: string): Promise<void>;
  readAsset(id: string, target: SkinAssetTarget): Promise<Blob>;
}

export interface SkinChangeDetail {
  selection: SkinSelection;
  skin: SkinRecord | null;
}

export const SKIN_SCHEMA_VERSION = 1 as const;
export const SKIN_DATABASE_NAME = "renovel-skins-v1" as const;
export const SKIN_SELECTION_KEY = "renovel.skin.selection.v1" as const;
export const SKIN_TOKEN_SNAPSHOT_KEY = "renovel.skin.tokens.v1" as const;

export const BUILTIN_SKIN_IDS = {
  dark: "builtin-dark",
  light: "builtin-light",
} as const;

export const DEFAULT_SKIN_SELECTION: SkinSelection = {
  schemaVersion: SKIN_SCHEMA_VERSION,
  mode: "dark",
  customSkinId: null,
  updatedAt: 0,
};

export const NIGHT_TOKENS: SkinTokens = {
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
  backgroundOpacity: 0.14,
};

export const DAY_TOKENS: SkinTokens = {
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
  backgroundOpacity: 0.1,
};

export function createBuiltinSkin(id: "dark" | "light"): SkinRecord {
  const now = 0;
  const tokens = id === "dark" ? NIGHT_TOKENS : DAY_TOKENS;
  return {
    id: BUILTIN_SKIN_IDS[id],
    schemaVersion: SKIN_SCHEMA_VERSION,
    name: id === "dark" ? "夜间模式" : "日间模式",
    description: "RENovel 内置模式",
    builtin: true,
    createdAt: now,
    updatedAt: now,
    tone: id,
    focus: { x: 0.5, y: 0.5, scale: 1 },
    source: { mime: "", byteLength: 0, width: 0, height: 0, sha256: "" },
    tokens,
    assets: { originalKey: "", desktopKey: "", mobileKey: "" },
  };
}

export function normalizeFocus(focus?: Partial<SkinFocus>): SkinFocus {
  return {
    x: clamp(focus?.x ?? 0.5, 0, 1),
    y: clamp(focus?.y ?? 0.5, 0, 1),
    scale: clamp(focus?.scale ?? 1, 1, 4),
  };
}

export function clamp(value: number, minimum: number, maximum: number): number {
  return Math.min(maximum, Math.max(minimum, Number.isFinite(value) ? value : minimum));
}
