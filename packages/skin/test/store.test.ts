import assert from "node:assert/strict";
import test from "node:test";
import { indexedDB as fakeIndexedDB } from "fake-indexeddb";
import FDBObjectStore from "fake-indexeddb/lib/FDBObjectStore";
import { normalizeFocus, DAY_TOKENS, SKIN_SELECTION_KEY, SKIN_TOKEN_SNAPSHOT_KEY, type SkinRecord } from "../src/model.ts";
import type { ProcessedSkinImage, SkinImageProcessor } from "../src/image-processor.ts";
import {
  IndexedDbSkinRepository,
  MemorySkinRepository,
  readSelectionFromStorage,
  type SkinStorage,
} from "../src/store.ts";

test("IndexedDB CRUD stores generated assets, refreshes crops, and falls back after active deletion", async () => {
  const databaseName = uniqueDatabaseName("crud");
  const storage = new MapStorage();
  const events = new EventTarget();
  const changes: Array<Event & { detail?: unknown }> = [];
  const processorCalls: Array<{ name: string; x: number }> = [];
  let now = 1_000;
  const processor = fakeProcessor(processorCalls);
  const repository = new IndexedDbSkinRepository({
    databaseName,
    indexedDbFactory: fakeIndexedDB,
    storage,
    eventTarget: events,
    imageProcessor: processor,
    now: () => ++now,
    createId: () => "skin-test",
  });
  events.addEventListener("renovel-skin-change", (event) => changes.push(event));

  try {
    const created = await repository.createSkin(
      new File([new Uint8Array([1])], "mountain.png", { type: "image/png" }),
      { name: "Mountain", focus: { x: 0.25, y: 0.75 } },
    );
    assert.equal(created.id, "skin-test");
    assert.deepEqual(created.focus, { x: 0.25, y: 0.75, scale: 1 });
    assert.equal((await repository.listSkins()).length, 3);
    assert.equal(await (await repository.readAsset(created.id, "original")).text(), "original:mountain.png");
    assert.equal(changes.length, 1, "creating a library entry publishes one refresh event");

    const updated = await repository.updateSkin(created.id, {
      name: "Retargeted",
      focus: { x: 1, y: 0, scale: 2 },
    });
    assert.equal(updated.name, "Retargeted");
    assert.deepEqual(updated.focus, { x: 1, y: 0, scale: 2 });
    assert.equal(await (await repository.readAsset(created.id, "desktop")).text(), "desktop:1.00:0.00:2.00");
    assert.equal(processorCalls.length, 2, "create and focus update use the shared image processor");
    assert.equal(changes.length, 2);

    await repository.setSelection({ schemaVersion: 1, mode: "custom", customSkinId: created.id, updatedAt: 2_000 });
    assert.deepEqual(JSON.parse(storage.getItem(SKIN_TOKEN_SNAPSHOT_KEY) ?? "null"), {
      tokens: DAY_TOKENS,
      tone: "light",
      skinId: created.id,
    });
    assert.equal(changes.length, 3);

    await repository.deleteSkin(created.id);
    assert.deepEqual(await repository.getSelection(), {
      schemaVersion: 1,
      mode: "dark",
      customSkinId: null,
      updatedAt: 1_004,
    });
    assert.equal(storage.getItem(SKIN_TOKEN_SNAPSHOT_KEY), null);
    assert.equal(await repository.getSkin(created.id), null);
    await assert.rejects(repository.readAsset(created.id, "desktop"), /找不到皮肤资源/);
    assert.equal(changes.length, 4, "active deletion publishes only the final fallback state");
    assert.equal((changes.at(-1)?.detail as { selection?: { mode?: string } } | undefined)?.selection?.mode, "dark");
    await assert.rejects(repository.deleteSkin(created.id), /找不到自定义皮肤/);
  } finally {
    repository.close();
    await Promise.resolve();
    await deleteDatabase(databaseName);
  }
});

test("existing v1 records with {key, blob} assets remain readable and migrate the token snapshot", async () => {
  const databaseName = uniqueDatabaseName("legacy");
  const skin = legacySkin();
  await seedLegacyDatabase(databaseName, skin);
  const storage = new MapStorage();
  storage.setItem(SKIN_SELECTION_KEY, JSON.stringify({
    schemaVersion: 1,
    mode: "custom",
    customSkinId: skin.id,
    updatedAt: 42,
  }));
  storage.setItem(SKIN_TOKEN_SNAPSHOT_KEY, JSON.stringify(skin.tokens));
  const repository = new IndexedDbSkinRepository({
    databaseName,
    indexedDbFactory: fakeIndexedDB,
    storage,
    eventTarget: null,
    imageProcessor: fakeProcessor([]),
  });

  try {
    assert.equal((await repository.getSelection()).customSkinId, skin.id);
    assert.equal(await (await repository.readAsset(skin.id, "desktop")).text(), "legacy-desktop");
    assert.equal((await repository.listSkins()).some((entry) => entry.id === skin.id), true);
    assert.deepEqual(JSON.parse(storage.getItem(SKIN_TOKEN_SNAPSHOT_KEY) ?? "null"), {
      tokens: skin.tokens,
      tone: skin.tone,
      skinId: skin.id,
    });
  } finally {
    repository.close();
    await Promise.resolve();
    await deleteDatabase(databaseName);
  }
});

test("legacy theme selection migrates and malformed custom selection falls back", () => {
  const storage = new MapStorage();
  storage.setItem("renovel-theme", "light");
  assert.equal(readSelectionFromStorage(storage, () => 77).mode, "light");
  assert.equal(JSON.parse(storage.getItem(SKIN_SELECTION_KEY) ?? "null").updatedAt, 77);

  storage.setItem(SKIN_SELECTION_KEY, JSON.stringify({ mode: "custom", customSkinId: "" }));
  assert.equal(readSelectionFromStorage(storage, () => 78).mode, "dark");
});

test("quota failures use an actionable storage error", async () => {
  const initial = JSON.stringify({ schemaVersion: 1, mode: "dark", customSkinId: null, updatedAt: 1 });
  const storage: SkinStorage = {
    getItem: (key) => key === SKIN_SELECTION_KEY ? initial : null,
    setItem: () => { throw new DOMException("quota", "QuotaExceededError"); },
    removeItem: () => undefined,
  };
  const repository = new MemorySkinRepository({
    storage,
    eventTarget: null,
    imageProcessor: fakeProcessor([]),
  });
  await assert.rejects(
    repository.setSelection({ schemaVersion: 1, mode: "light", customSkinId: null, updatedAt: 2 }),
    /存储空间不足.*删除不需要的皮肤/,
  );
});

test("a full optional token cache does not block loading or applying the saved IndexedDB skin", async () => {
  const databaseName = uniqueDatabaseName("token-cache-quota");
  const skin = legacySkin();
  await seedLegacyDatabase(databaseName, skin);
  const values = new MapStorage();
  const selection = { schemaVersion: 1 as const, mode: "custom" as const, customSkinId: skin.id, updatedAt: 42 };
  values.setItem(SKIN_SELECTION_KEY, JSON.stringify(selection));
  values.setItem(SKIN_TOKEN_SNAPSHOT_KEY, "stale cache");
  const storage: SkinStorage = {
    getItem: key => values.getItem(key),
    removeItem: key => values.removeItem(key),
    setItem: (key, value) => {
      if (key === SKIN_TOKEN_SNAPSHOT_KEY) throw new DOMException("quota", "QuotaExceededError");
      values.setItem(key, value);
    },
  };
  const events = new EventTarget();
  let changes = 0;
  events.addEventListener("renovel-skin-change", () => changes++);
  const repository = new IndexedDbSkinRepository({ databaseName, indexedDbFactory: fakeIndexedDB, storage, eventTarget: events });
  try {
    assert.deepEqual(await repository.getSelection(), selection);
    assert.equal(storage.getItem(SKIN_TOKEN_SNAPSHOT_KEY), null);
    await repository.setSelection(selection);
    assert.equal(changes, 1);
    assert.equal(await (await repository.readAsset(skin.id, "desktop")).text(), "legacy-desktop");
  } finally {
    repository.close();
    await Promise.resolve();
    await deleteDatabase(databaseName);
  }
});

test("IndexedDB quota failures are translated without touching a real browser database", async () => {
  const databaseName = uniqueDatabaseName("quota");
  const repository = new IndexedDbSkinRepository({
    databaseName,
    indexedDbFactory: fakeIndexedDB,
    storage: new MapStorage(),
    eventTarget: null,
    imageProcessor: fakeProcessor([]),
  });
  const originalPut = FDBObjectStore.prototype.put;
  FDBObjectStore.prototype.put = function quotaPut(): IDBRequest<IDBValidKey> {
    throw new DOMException("quota", "QuotaExceededError");
  };
  try {
    await assert.rejects(
      repository.createSkin(new File(["x"], "quota.png", { type: "image/png" })),
      /存储空间不足.*删除不需要的皮肤/,
    );
  } finally {
    FDBObjectStore.prototype.put = originalPut;
    repository.close();
    await Promise.resolve();
    await deleteDatabase(databaseName);
  }
});

class MapStorage implements SkinStorage {
  private readonly values = new Map<string, string>();

  getItem(key: string): string | null {
    return this.values.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.values.set(key, value);
  }

  removeItem(key: string): void {
    this.values.delete(key);
  }
}

function fakeProcessor(calls: Array<{ name: string; x: number }>): SkinImageProcessor {
  return async (file, focus): Promise<ProcessedSkinImage> => {
    const normalized = normalizeFocus(focus);
    calls.push({ name: file.name, x: normalized.x });
    const suffix = `${normalized.x.toFixed(2)}:${normalized.y.toFixed(2)}:${normalized.scale.toFixed(2)}`;
    return {
      tokens: { ...DAY_TOKENS },
      tone: "light",
      focus: normalized,
      readability: { text: 10, secondary: 7, accent: 5, passed: true },
      original: new Blob([`original:${file.name}`], { type: "image/webp" }),
      desktop: new Blob([`desktop:${suffix}`], { type: "image/webp" }),
      mobile: new Blob([`mobile:${suffix}`], { type: "image/webp" }),
      source: { mime: file.type, byteLength: file.size, width: 4000, height: 3000 },
    };
  };
}

function legacySkin(): SkinRecord {
  return {
    id: "skin-legacy",
    schemaVersion: 1,
    name: "Legacy",
    createdAt: 10,
    updatedAt: 10,
    tone: "light",
    focus: { x: 0.5, y: 0.5, scale: 1 },
    source: { mime: "image/png", byteLength: 10, width: 100, height: 50, sha256: "legacy" },
    tokens: { ...DAY_TOKENS },
    assets: {
      originalKey: "skin-legacy:original",
      desktopKey: "skin-legacy:desktop",
      mobileKey: "skin-legacy:mobile",
    },
  };
}

async function seedLegacyDatabase(databaseName: string, skin: SkinRecord): Promise<void> {
  const database = await new Promise<IDBDatabase>((resolve, reject) => {
    const request = fakeIndexedDB.open(databaseName, 1);
    request.onupgradeneeded = () => {
      request.result.createObjectStore("skins", { keyPath: "id" });
      request.result.createObjectStore("assets", { keyPath: "key" });
    };
    request.onerror = () => reject(request.error);
    request.onsuccess = () => resolve(request.result);
  });
  const transaction = database.transaction(["skins", "assets"], "readwrite");
  transaction.objectStore("skins").put(skin);
  transaction.objectStore("assets").put({ key: skin.assets.originalKey, blob: new Blob(["legacy-original"], { type: "image/webp" }) });
  transaction.objectStore("assets").put({ key: skin.assets.desktopKey, blob: new Blob(["legacy-desktop"], { type: "image/webp" }) });
  transaction.objectStore("assets").put({ key: skin.assets.mobileKey, blob: new Blob(["legacy-mobile"], { type: "image/webp" }) });
  await transactionComplete(transaction);
  database.close();
}

function transactionComplete(transaction: IDBTransaction): Promise<void> {
  return new Promise((resolve, reject) => {
    transaction.oncomplete = () => resolve();
    transaction.onerror = () => reject(transaction.error);
    transaction.onabort = () => reject(transaction.error);
  });
}

function deleteDatabase(databaseName: string): Promise<void> {
  return new Promise((resolve, reject) => {
    const request = fakeIndexedDB.deleteDatabase(databaseName);
    request.onerror = () => reject(request.error);
    request.onblocked = () => reject(new Error(`database ${databaseName} remained open`));
    request.onsuccess = () => resolve();
  });
}

function uniqueDatabaseName(label: string): string {
  return `renovel-skin-test-${label}-${crypto.randomUUID()}`;
}
