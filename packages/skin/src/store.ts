import { processSkinImage, type ProcessedSkinImage, type SkinImageProcessor } from "./image-processor.ts";
import {
  createBuiltinSkin,
  DEFAULT_SKIN_SELECTION,
  normalizeFocus,
  SKIN_DATABASE_NAME,
  SKIN_SCHEMA_VERSION,
  SKIN_SELECTION_KEY,
  SKIN_TOKEN_SNAPSHOT_KEY,
  type CreateSkinOptions,
  type SkinAssetTarget,
  type SkinChangeDetail,
  type SkinMode,
  type SkinPatch,
  type SkinRecord,
  type SkinRepository,
  type SkinSelection,
  type SkinTokens,
  type SkinTone,
} from "./model.ts";
import { validateImageFile } from "./crop.ts";

const DATABASE_VERSION = 1;
const SKINS_STORE = "skins";
const ASSETS_STORE = "assets";
const SKIN_CHANGE_EVENT = "renovel-skin-change";
const BUILTIN_SKINS = [createBuiltinSkin("dark"), createBuiltinSkin("light")];

interface SkinAssetRecord {
  key: string;
  blob: Blob;
  skinId?: string;
  target?: SkinAssetTarget;
}

interface TokenSnapshot {
  tokens: SkinTokens;
  tone: SkinTone;
  skinId: string;
}

export interface SkinStorage {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
  removeItem(key: string): void;
}

export interface SkinRepositoryOptions {
  databaseName?: string;
  indexedDbFactory?: IDBFactory | null;
  storage?: SkinStorage | null;
  eventTarget?: EventTarget | null;
  imageProcessor?: SkinImageProcessor;
  now?: () => number;
  createId?: () => string;
}

interface ResolvedRepositoryOptions {
  databaseName: string;
  indexedDbFactory: IDBFactory | null;
  storage: SkinStorage | null;
  eventTarget: EventTarget | null;
  imageProcessor: SkinImageProcessor;
  now: () => number;
  createId: () => string;
}

export class SkinStoreError extends Error {
  constructor(message: string, options?: ErrorOptions) {
    super(message, options);
    this.name = "SkinStoreError";
  }
}

export function createSkinRepository(options: SkinRepositoryOptions = {}): SkinRepository {
  const resolved = resolveOptions(options);
  return resolved.indexedDbFactory
    ? new IndexedDbSkinRepository(resolved)
    : new MemorySkinRepository(resolved);
}

export class IndexedDbSkinRepository implements SkinRepository {
  private readonly options: ResolvedRepositoryOptions;
  private databasePromise: Promise<IDBDatabase> | undefined;

  constructor(options: SkinRepositoryOptions | ResolvedRepositoryOptions = {}) {
    this.options = resolveOptions(options);
    if (!this.options.indexedDbFactory) throw new SkinStoreError("当前环境不支持 IndexedDB");
  }

  async getSelection(): Promise<SkinSelection> {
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

  async setSelection(selection: SkinSelection): Promise<void> {
    const normalized = normalizeSelection(selection, this.options.now);
    let skin: SkinRecord | null = null;
    if (normalized.mode === "custom") {
      if (!normalized.customSkinId) throw new SkinStoreError("找不到要应用的自定义皮肤");
      skin = await this.getSkin(normalized.customSkinId);
      if (!skin || skin.builtin) throw new SkinStoreError("找不到要应用的自定义皮肤");
    }
    persistSelection(normalized, this.options.storage);
    publishSkinChange({ selection: normalized, skin }, this.options);
  }

  async listSkins(): Promise<SkinRecord[]> {
    const database = await this.openDatabase();
    const customSkins = await requestToPromise<SkinRecord[]>(
      database.transaction(SKINS_STORE).objectStore(SKINS_STORE).getAll(),
      "读取皮肤列表失败",
    );
    return [...BUILTIN_SKINS, ...customSkins.sort(compareSkins)];
  }

  async getSkin(id: string): Promise<SkinRecord | null> {
    const builtin = BUILTIN_SKINS.find((skin) => skin.id === id);
    if (builtin) return builtin;
    const database = await this.openDatabase();
    const skin = await requestToPromise<SkinRecord | undefined>(
      database.transaction(SKINS_STORE).objectStore(SKINS_STORE).get(id),
      "读取皮肤失败",
    );
    return skin ?? null;
  }

  async createSkin(file: File, options: CreateSkinOptions = {}): Promise<SkinRecord> {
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

  async updateSkin(id: string, patch: SkinPatch): Promise<SkinRecord> {
    const existing = await this.getSkin(id);
    if (!existing) throw new SkinStoreError("找不到自定义皮肤");
    if (existing.builtin) throw new SkinStoreError("内置皮肤不能修改");
    const updated: SkinRecord = {
      ...existing,
      name: patch.name === undefined ? existing.name : sanitizeSkinName(patch.name, existing.name),
      description: patch.description === undefined ? existing.description : sanitizeSkinDescription(patch.description),
      tokens: patch.tokens ?? existing.tokens,
      focus: normalizeFocus({ ...existing.focus, ...patch.focus }),
      updatedAt: this.options.now(),
    };
    const assets: SkinAssetRecord[] = [];
    if (patch.focus) {
      const original = await this.readAsset(id, "original");
      const processed = await this.options.imageProcessor(asImageFile(original, `${id}.webp`), updated.focus);
      assets.push(
        { key: updated.assets.desktopKey, skinId: id, target: "desktop", blob: processed.desktop },
        { key: updated.assets.mobileKey, skinId: id, target: "mobile", blob: processed.mobile },
      );
    }
    await this.writeSkin(updated, assets);
    await this.publishCurrentChange();
    return updated;
  }

  async deleteSkin(id: string): Promise<void> {
    if (isBuiltinSkin(id)) throw new SkinStoreError("内置皮肤不能删除");
    const existing = await this.getSkin(id);
    if (!existing) throw new SkinStoreError("找不到自定义皮肤");
    const database = await this.openDatabase();
    await transactionDone(database, [SKINS_STORE, ASSETS_STORE], "readwrite", (transaction) => {
      transaction.objectStore(SKINS_STORE).delete(id);
      const assets = transaction.objectStore(ASSETS_STORE);
      for (const target of ["original", "desktop", "mobile"] as const) assets.delete(assetKey(id, target));
    });

    const selection = readSelectionFromStorage(this.options.storage, this.options.now);
    if (selection.mode === "custom" && selection.customSkinId === id) {
      await this.setSelection(defaultSelection(this.options.now()));
    } else {
      await this.publishCurrentChange();
    }
  }

  async readAsset(id: string, target: SkinAssetTarget): Promise<Blob> {
    if (isBuiltinSkin(id)) throw new SkinStoreError("内置皮肤没有图片资源");
    const database = await this.openDatabase();
    const asset = await requestToPromise<SkinAssetRecord | undefined>(
      database.transaction(ASSETS_STORE).objectStore(ASSETS_STORE).get(assetKey(id, target)),
      "读取皮肤资源失败",
    );
    if (!asset?.blob || typeof asset.blob.arrayBuffer !== "function") throw new SkinStoreError("找不到皮肤资源");
    return asset.blob;
  }

  close(): void {
    void this.databasePromise?.then((database) => database.close()).catch(() => undefined);
    this.databasePromise = undefined;
  }

  private async publishCurrentChange(): Promise<void> {
    const selection = await this.getSelection();
    const skin = selection.mode === "custom" && selection.customSkinId
      ? await this.getSkin(selection.customSkinId)
      : null;
    publishSkinChange({ selection, skin }, this.options);
  }

  private async writeSkin(record: SkinRecord, assets: SkinAssetRecord[]): Promise<void> {
    const database = await this.openDatabase();
    await transactionDone(database, [SKINS_STORE, ASSETS_STORE], "readwrite", (transaction) => {
      transaction.objectStore(SKINS_STORE).put(record);
      const assetStore = transaction.objectStore(ASSETS_STORE);
      for (const asset of assets) assetStore.put(asset);
    });
  }

  private openDatabase(): Promise<IDBDatabase> {
    if (this.databasePromise) return this.databasePromise;
    const factory = this.options.indexedDbFactory;
    if (!factory) return Promise.reject(new SkinStoreError("当前环境不支持 IndexedDB"));
    this.databasePromise = new Promise((resolve, reject) => {
      const request = factory.open(this.options.databaseName, DATABASE_VERSION);
      request.onerror = () => {
        this.databasePromise = undefined;
        reject(storeFailure("无法打开皮肤存储", request.error));
      };
      request.onblocked = () => {
        this.databasePromise = undefined;
        reject(new SkinStoreError("皮肤存储正在被其他页面升级，请关闭其他页面后重试"));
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
}

export class MemorySkinRepository implements SkinRepository {
  private readonly options: ResolvedRepositoryOptions;
  private readonly skins = new Map<string, SkinRecord>();
  private readonly assets = new Map<string, Blob>();
  private selection: SkinSelection;

  constructor(options: SkinRepositoryOptions | ResolvedRepositoryOptions = {}) {
    this.options = resolveOptions({ ...options, indexedDbFactory: null });
    this.selection = readSelectionFromStorage(this.options.storage, this.options.now);
  }

  async getSelection(): Promise<SkinSelection> {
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

  async setSelection(selection: SkinSelection): Promise<void> {
    const normalized = normalizeSelection(selection, this.options.now);
    const skin = normalized.mode === "custom" && normalized.customSkinId
      ? this.skins.get(normalized.customSkinId) ?? null
      : null;
    if (normalized.mode === "custom" && !skin) throw new SkinStoreError("找不到要应用的自定义皮肤");
    this.selection = normalized;
    persistSelection(normalized, this.options.storage);
    publishSkinChange({ selection: normalized, skin }, this.options);
  }

  async listSkins(): Promise<SkinRecord[]> {
    return [...BUILTIN_SKINS, ...[...this.skins.values()].sort(compareSkins)];
  }

  async getSkin(id: string): Promise<SkinRecord | null> {
    return BUILTIN_SKINS.find((skin) => skin.id === id) ?? this.skins.get(id) ?? null;
  }

  async createSkin(file: File, options: CreateSkinOptions = {}): Promise<SkinRecord> {
    validateImageFile(file);
    const processed = await this.options.imageProcessor(file, options.focus);
    const record = await createSkinRecord(file, options, processed, this.options);
    this.skins.set(record.id, record);
    for (const asset of imageAssets(record, processed)) this.assets.set(asset.key, asset.blob);
    if (options.applyAfterCreate) await this.setSelection(customSelection(record.id, this.options.now()));
    else this.publishCurrentChange();
    return record;
  }

  async updateSkin(id: string, patch: SkinPatch): Promise<SkinRecord> {
    const existing = this.skins.get(id);
    if (!existing) throw new SkinStoreError("找不到自定义皮肤");
    const updated: SkinRecord = {
      ...existing,
      name: patch.name === undefined ? existing.name : sanitizeSkinName(patch.name, existing.name),
      description: patch.description === undefined ? existing.description : sanitizeSkinDescription(patch.description),
      tokens: patch.tokens ?? existing.tokens,
      focus: normalizeFocus({ ...existing.focus, ...patch.focus }),
      updatedAt: this.options.now(),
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

  async deleteSkin(id: string): Promise<void> {
    if (isBuiltinSkin(id)) throw new SkinStoreError("内置皮肤不能删除");
    if (!this.skins.delete(id)) throw new SkinStoreError("找不到自定义皮肤");
    for (const target of ["original", "desktop", "mobile"] as const) this.assets.delete(assetKey(id, target));
    if (this.selection.mode === "custom" && this.selection.customSkinId === id) {
      await this.setSelection(defaultSelection(this.options.now()));
    } else {
      this.publishCurrentChange();
    }
  }

  async readAsset(id: string, target: SkinAssetTarget): Promise<Blob> {
    const asset = this.assets.get(assetKey(id, target));
    if (!asset) throw new SkinStoreError("找不到皮肤资源");
    return asset;
  }

  private publishCurrentChange(): void {
    const skin = this.selection.mode === "custom" && this.selection.customSkinId
      ? this.skins.get(this.selection.customSkinId) ?? null
      : null;
    publishSkinChange({ selection: this.selection, skin }, this.options);
  }
}

export function normalizeSelection(
  value: Partial<SkinSelection> | null | undefined,
  now: () => number = Date.now,
): SkinSelection {
  let mode = isSkinMode(value?.mode) ? value.mode : DEFAULT_SKIN_SELECTION.mode;
  const customSkinId = typeof value?.customSkinId === "string" && value.customSkinId.trim()
    ? value.customSkinId
    : null;
  if (mode === "custom" && !customSkinId) mode = DEFAULT_SKIN_SELECTION.mode;
  return {
    schemaVersion: SKIN_SCHEMA_VERSION,
    mode,
    customSkinId: mode === "custom" ? customSkinId : null,
    updatedAt: Number.isFinite(value?.updatedAt) ? Number(value?.updatedAt) : now(),
  };
}

export function readSelectionFromStorage(
  storage: SkinStorage | null = browserStorage(),
  now: () => number = Date.now,
): SkinSelection {
  if (!storage) return { ...DEFAULT_SKIN_SELECTION };
  const current = storage.getItem(SKIN_SELECTION_KEY);
  if (current) {
    try {
      return normalizeSelection(JSON.parse(current) as Partial<SkinSelection>, now);
    } catch {
      storage.removeItem(SKIN_SELECTION_KEY);
    }
  }
  const legacy = storage.getItem("renovel-theme");
  const mode: SkinMode = legacy === "light" || legacy === "system" || legacy === "dark" ? legacy : "dark";
  const migrated = normalizeSelection({ mode, customSkinId: null, updatedAt: now() }, now);
  persistSelection(migrated, storage);
  return migrated;
}

function resolveOptions(options: SkinRepositoryOptions | ResolvedRepositoryOptions): ResolvedRepositoryOptions {
  return {
    databaseName: options.databaseName ?? SKIN_DATABASE_NAME,
    indexedDbFactory: "indexedDbFactory" in options ? options.indexedDbFactory ?? null : browserIndexedDb(),
    storage: options.storage === undefined ? browserStorage() : options.storage,
    eventTarget: options.eventTarget === undefined ? browserEventTarget() : options.eventTarget,
    imageProcessor: options.imageProcessor ?? processSkinImage,
    now: options.now ?? Date.now,
    createId: options.createId ?? createSkinId,
  };
}

async function createSkinRecord(
  file: File,
  options: CreateSkinOptions,
  processed: ProcessedSkinImage,
  dependencies: ResolvedRepositoryOptions,
): Promise<SkinRecord> {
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
      sha256: await digestBlob(processed.original),
    },
    tokens: processed.tokens,
    assets: {
      originalKey: assetKey(id, "original"),
      desktopKey: assetKey(id, "desktop"),
      mobileKey: assetKey(id, "mobile"),
    },
  };
}

function imageAssets(record: SkinRecord, processed: ProcessedSkinImage): SkinAssetRecord[] {
  return [
    { key: record.assets.originalKey, skinId: record.id, target: "original", blob: processed.original },
    { key: record.assets.desktopKey, skinId: record.id, target: "desktop", blob: processed.desktop },
    { key: record.assets.mobileKey, skinId: record.id, target: "mobile", blob: processed.mobile },
  ];
}

function customSelection(id: string, updatedAt: number): SkinSelection {
  return { schemaVersion: SKIN_SCHEMA_VERSION, mode: "custom", customSkinId: id, updatedAt };
}

function defaultSelection(updatedAt: number): SkinSelection {
  return { ...DEFAULT_SKIN_SELECTION, updatedAt };
}

function persistSelection(selection: SkinSelection, storage: SkinStorage | null): SkinSelection {
  if (!storage) return selection;
  try {
    storage.setItem(SKIN_SELECTION_KEY, JSON.stringify(selection));
    return selection;
  } catch (error) {
    throw storeFailure("无法保存皮肤选择", error);
  }
}

function persistTokenSnapshot(storage: SkinStorage | null, skin: SkinRecord | null): void {
  if (!storage) return;
  try {
    if (!skin) {
      storage.removeItem(SKIN_TOKEN_SNAPSHOT_KEY);
      return;
    }
    const snapshot: TokenSnapshot = { tokens: skin.tokens, tone: skin.tone, skinId: skin.id };
    storage.setItem(SKIN_TOKEN_SNAPSHOT_KEY, JSON.stringify(snapshot));
  } catch {
    // This is only a startup paint cache. The authoritative skin and assets
    // remain in IndexedDB; a full localStorage must not block reading them.
    try { storage.removeItem(SKIN_TOKEN_SNAPSHOT_KEY); } catch { /* Storage may be unavailable. */ }
  }
}

function publishSkinChange(detail: SkinChangeDetail, options: ResolvedRepositoryOptions): void {
  persistTokenSnapshot(options.storage, detail.skin);
  const target = options.eventTarget;
  if (!target) return;
  target.dispatchEvent(createDetailEvent(SKIN_CHANGE_EVENT, detail));

  if (!isWindow(target)) return;
  const message = { type: SKIN_CHANGE_EVENT, detail };
  const origin = target.location.origin;
  const recipients = new Set<Window>();
  if (target.parent && target.parent !== target) recipients.add(target.parent);
  for (let index = 0; index < target.frames.length; index += 1) {
    const frame = target.frames[index];
    if (frame) recipients.add(frame);
  }
  for (const recipient of recipients) {
    try {
      recipient.postMessage(message, origin);
    } catch {
      // A detached or cross-origin frame must not break local persistence.
    }
  }
}

function createDetailEvent(type: string, detail: SkinChangeDetail): Event {
  if (typeof CustomEvent === "function") return new CustomEvent<SkinChangeDetail>(type, { detail });
  const event = new Event(type) as Event & { detail: SkinChangeDetail };
  event.detail = detail;
  return event;
}

function isWindow(target: EventTarget): target is Window {
  return typeof Window !== "undefined" && target instanceof Window;
}

function isSkinMode(value: unknown): value is SkinMode {
  return value === "dark" || value === "light" || value === "custom" || value === "system";
}

function isBuiltinSkin(id: string): boolean {
  return id === "builtin-dark" || id === "builtin-light";
}

function sanitizeSkinName(value: string | undefined, fallback: string): string {
  const name = (value ?? fallback).replace(/[\u0000-\u001f<>:"/\\|?*]/g, " ").trim().replace(/\s+/g, " ");
  return name.slice(0, 60) || "未命名皮肤";
}

function sanitizeSkinDescription(value: string | undefined): string {
  return String(value ?? "")
    .replace(/[\u0000-\u001f<>]/g, " ")
    .replace(/\s+/g, " ")
    .trim()
    .slice(0, 120);
}

function assetKey(id: string, target: SkinAssetTarget): string {
  return `${id}:${target}`;
}

function createSkinId(): string {
  if (typeof crypto !== "undefined" && typeof crypto.randomUUID === "function") return `skin-${crypto.randomUUID()}`;
  return `skin-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`;
}

async function digestBlob(blob: Blob): Promise<string> {
  if (typeof crypto !== "undefined" && crypto.subtle) {
    const digest = await crypto.subtle.digest("SHA-256", await blob.arrayBuffer());
    return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, "0")).join("");
  }
  return `size-${blob.size}-${blob.type}`;
}

function asImageFile(blob: Blob, name: string): File {
  if (typeof File === "undefined") throw new SkinStoreError("当前环境没有 File 能力");
  return new File([blob], name, { type: blob.type || "image/webp" });
}

function compareSkins(left: SkinRecord, right: SkinRecord): number {
  return right.updatedAt - left.updatedAt || left.id.localeCompare(right.id);
}

function requestToPromise<T>(request: IDBRequest<T>, message: string): Promise<T> {
  return new Promise((resolve, reject) => {
    request.onerror = () => reject(storeFailure(message, request.error));
    request.onsuccess = () => resolve(request.result);
  });
}

function transactionDone(
  database: IDBDatabase,
  stores: string[],
  mode: IDBTransactionMode,
  action: (transaction: IDBTransaction) => void,
): Promise<void> {
  return new Promise((resolve, reject) => {
    const transaction = database.transaction(stores, mode);
    transaction.oncomplete = () => resolve();
    transaction.onerror = () => reject(storeFailure("写入皮肤存储失败", transaction.error));
    transaction.onabort = () => reject(storeFailure("写入皮肤存储失败", transaction.error));
    try {
      action(transaction);
    } catch (error) {
      transaction.abort();
      reject(storeFailure("写入皮肤存储失败", error));
    }
  });
}

function storeFailure(message: string, cause: unknown): SkinStoreError {
  return isQuotaError(cause)
    ? new SkinStoreError("皮肤存储空间不足，请删除不需要的皮肤后重试", { cause })
    : new SkinStoreError(message, { cause });
}

function isQuotaError(error: unknown): boolean {
  if (!error || typeof error !== "object") return false;
  const named = error as { name?: unknown; cause?: unknown };
  return named.name === "QuotaExceededError" || isQuotaError(named.cause);
}

function browserIndexedDb(): IDBFactory | null {
  return typeof indexedDB === "undefined" ? null : indexedDB;
}

function browserStorage(): SkinStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

function browserEventTarget(): EventTarget | null {
  return typeof window === "undefined" ? null : window;
}
