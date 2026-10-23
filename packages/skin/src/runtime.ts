import { applySelection, type ApplySelectionResult } from "./apply.ts";
import { createBuiltinSkin, NIGHT_TOKENS, SKIN_SELECTION_KEY, SKIN_TOKEN_SNAPSHOT_KEY, type SkinRecord, type SkinRepository, type SkinSelection, type SkinTokens } from "./model.ts";
import { createSkinRepository, normalizeSelection, readSelectionFromStorage } from "./store.ts";
import { LEGACY_THEME_CSS } from "./legacy-theme.ts";

export interface SkinRuntime {
  repository: SkinRepository;
  initialize(targetDocument?: Document): Promise<ApplySelectionResult>;
  apply(targetDocument?: Document): Promise<ApplySelectionResult>;
  setMode(mode: SkinSelection["mode"], customSkinId?: string | null): Promise<ApplySelectionResult>;
  dispose(): void;
}

function usesHostWallpaper(doc: Document): boolean {
  return doc.defaultView?.frameElement?.classList?.contains("novel-workbench-frame") ?? false;
}

/** Paint before the legacy bundle starts; hydrate the image asynchronously. */
export function applyCachedSelection(doc: Document): ApplySelectionResult {
  const selection = readSelectionFromStorage();
  let skin: SkinRecord | null = null;
  if (selection.mode === "custom") {
    try {
      const snapshot = JSON.parse(doc.defaultView?.localStorage.getItem(SKIN_TOKEN_SNAPSHOT_KEY) ?? "null");
      const tokens = snapshot?.tokens ?? snapshot;
      const valid = tokens && Object.keys(NIGHT_TOKENS).every((key) => key === "backgroundOpacity"
        ? Number.isFinite(tokens[key]) : typeof tokens[key] === "string" && /^#[0-9a-f]{6}$/i.test(tokens[key]));
      if (valid && (!snapshot.skinId || snapshot.skinId === selection.customSkinId)) {
        const tone = snapshot.tone === "light" || snapshot.tone === "dark" ? snapshot.tone
          : parseInt(tokens.background.slice(1, 3), 16) > 128 ? "light" : "dark";
        skin = { ...createBuiltinSkin(tone), id: selection.customSkinId ?? "", tokens: tokens as SkinTokens, tone };
      }
    } catch { /* Invalid snapshots fall back to the built-in dark palette. */ }
  }
  return applySelection(doc, selection, skin);
}

export function installSkinStyles(doc: Document, legacy = false): void {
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

export function createSkinRuntime(repository: SkinRepository = createSkinRepository()): SkinRuntime {
  let doc: Document;
  let view: Window | null;
  let activeUrl: string | undefined;
  let pending: Promise<ApplySelectionResult> | undefined;
  let revision = 0;
  let disposed = false;
  let subscribed = false;
  let scheme: MediaQueryList | undefined;
  let portrait: MediaQueryList | undefined;
  let appliedKey = "";
  let appliedResult: ApplySelectionResult | undefined;

  async function paint(): Promise<ApplySelectionResult> {
    const selection = await repository.getSelection();
    const skin = selection.mode === "custom" && selection.customSkinId ? await repository.getSkin(selection.customSkinId) : null;
    const target = (view?.innerWidth ?? 1280) <= 900 ? "mobile" : "desktop";
    const systemDark = selection.mode === "system" && view?.matchMedia?.("(prefers-color-scheme: dark)").matches;
    const key = JSON.stringify([selection.mode, selection.customSkinId, selection.updatedAt, skin?.updatedAt, target, systemDark]);
    if (key === appliedKey && appliedResult) return appliedResult;
    let nextUrl: string | undefined;
    if (skin && !usesHostWallpaper(doc)) {
      const blob = await repository.readAsset(skin.id, target);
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

  function apply(override?: Document): Promise<ApplySelectionResult> {
    if (disposed) return Promise.reject(new Error("皮肤运行时已释放"));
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
          // A failed image read for an obsolete selection must not discard
          // a newer light/dark/custom choice queued while it was pending.
        }
      }
    })().finally(() => { pending = undefined; });
    return pending;
  }

  const refresh = () => { if (!disposed) void apply().catch(reportError); };
  const reportError = (error: unknown) => view?.dispatchEvent(new CustomEvent("renovel-skin-error", { detail: error }));
  const onStorage = (event: StorageEvent) => { if (event.key === SKIN_SELECTION_KEY || event.key === SKIN_TOKEN_SNAPSHOT_KEY) refresh(); };
  const onMessage = (event: MessageEvent) => {
    if (event.origin === view?.location.origin && event.data?.type === "renovel-skin-change") {
      refresh();
      view?.dispatchEvent(new Event("renovel-skin-library-change"));
    }
  };

  function subscribe(): void {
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
    repository, apply,
    async initialize(override?: Document) {
      doc = override ?? document;
      view = doc.defaultView;
      applyCachedSelection(doc);
      installSkinStyles(doc);
      subscribe();
      return apply(doc);
    },
    async setMode(mode, customSkinId = null) {
      await repository.setSelection(normalizeSelection({ mode, customSkinId, updatedAt: Date.now() }));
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
      activeUrl = undefined;
    },
  };
}
