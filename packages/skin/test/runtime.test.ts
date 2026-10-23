import test from "node:test";
import assert from "node:assert/strict";
import { applySelection } from "../src/apply.ts";
import { createSkinRuntime } from "../src/runtime.ts";
import { createBuiltinSkin, DAY_TOKENS, NIGHT_TOKENS, type SkinRepository, type SkinSelection } from "../src/model.ts";

function documentFixture() {
  const queries = new Map<string, EventTarget & { matches: boolean }>();
  const styles: Array<{ id: string; textContent: string }> = [];
  const view = Object.assign(new EventTarget(), {
    innerWidth: 1280, location: { origin: "http://localhost" },
    matchMedia(query: string) {
      if (!queries.has(query)) queries.set(query, Object.assign(new EventTarget(), { matches: false }));
      return queries.get(query)!;
    },
  });
  const element = () => ({
    dataset: {} as Record<string, string>, attributes: {} as Record<string, string>,
    style: { values: new Map<string, string>(), setProperty(key: string, value: string) { this.values.set(key, value); }, colorScheme: "" },
    classList: { values: new Set<string>(), toggle(key: string, value: boolean) { if (value) this.values.add(key); else this.values.delete(key); } },
    setAttribute(key: string, value: string) { this.attributes[key] = value; },
  });
  const root = element(), body = element();
  const doc = { documentElement: root, body, defaultView: view, getElementById: () => null, createElement: () => ({ id: "", textContent: "" }), head: { appendChild(style: { id: string; textContent: string }) { styles.push(style); } } } as unknown as Document;
  return { doc, root, body, view, queries, styles };
}

const selection = (mode: SkinSelection["mode"], id: string | null = null): SkinSelection => ({ schemaVersion: 1, mode, customSkinId: id, updatedAt: Date.now() });

test("one semantic token map covers React, legacy, body overrides and Arco buttons in every mode", () => {
  const { doc, root, body } = documentFixture();
  for (const tone of ["light", "dark"] as const) {
    const tokens = tone === "light" ? DAY_TOKENS : NIGHT_TOKENS;
    applySelection(doc, selection(tone));
    assert.equal(root.style.values.get("--color-accent"), tokens.accent);
    assert.equal(body.style.values.get("--accent-primary"), tokens.accent);
    assert.equal(body.style.values.get("--accent-contrast"), tokens.accentContrast);
    assert.equal(root.style.values.get("--primary-6"), tokens.accent.slice(1).match(/../g)!.map(hex => parseInt(hex, 16)).join(","));
    assert.equal(body.attributes["arco-theme"], tone);
    assert.equal(root.classList.values.has("dark"), tone === "dark");
  }
  const skin = { ...createBuiltinSkin("dark"), id: "custom", tokens: { ...NIGHT_TOKENS, accent: "#e8ba64", accentContrast: "#101010" } };
  applySelection(doc, selection("custom", skin.id), skin, "blob:skin");
  assert.equal(root.style.values.get("--accent-primary"), "#e8ba64");
  assert.equal(body.style.values.get("--color-accent-contrast"), "#101010");
  assert.equal(root.style.values.get("--renovel-skin-image"), 'url("blob:skin")');
  for (const name of ["--surface-0", "--color-surface", "--bg-input", "--color-bg-popup"]) {
    assert.match(root.style.values.get(name) ?? "", /^rgba\(.+,0\.\d+\)$/);
    assert.equal(body.style.values.get(name), root.style.values.get(name));
  }
  assert.equal(root.style.values.get("--bg-base"), NIGHT_TOKENS.background);
  applySelection(doc, selection("dark"));
  assert.equal(root.style.values.get("--surface-0"), NIGHT_TOKENS.surface);
  assert.match(body.style.values.get("--bg-input") ?? "", /^#[\da-f]{6}$/);
});

test("follow-system changes resolve again while a custom tone remains independent", () => {
  const { doc, view } = documentFixture();
  assert.equal(applySelection(doc, selection("system")).tone, "light");
  view.matchMedia("(prefers-color-scheme: dark)").matches = true;
  assert.equal(applySelection(doc, selection("system")).tone, "dark");
  assert.equal(applySelection(doc, selection("custom", "light-skin"), createBuiltinSkin("light")).tone, "light");
});

test("a new selection during a slow image read wins and every obsolete object URL is released", async () => {
  const { doc, root } = documentFixture();
  let current = selection("custom", "test-skin");
  let release!: (blob: Blob) => void;
  const waiting = new Promise<Blob>(resolve => { release = resolve; });
  const skin = { ...createBuiltinSkin("dark"), id: "test-skin" };
  const repo = { getSelection: async () => current, getSkin: async () => skin, readAsset: async () => waiting,
    setSelection: async (value: SkinSelection) => { current = value; } } as SkinRepository;
  const runtime = createSkinRuntime(repo);
  const oldCreate = URL.createObjectURL, oldRevoke = URL.revokeObjectURL;
  const revoked: string[] = [];
  URL.createObjectURL = () => "blob:obsolete";
  URL.revokeObjectURL = value => { revoked.push(value); };
  try {
    const first = runtime.apply(doc);
    await Promise.resolve();
    const second = runtime.setMode("light");
    release(new Blob(["image"]));
    await Promise.all([first, second]);
    assert.equal(root.dataset.renovelSkinTone, "light");
    assert.equal(root.style.values.get("--renovel-skin-image"), "none");
    assert.deepEqual(revoked, ["blob:obsolete"]);
  } finally { runtime.dispose(); URL.createObjectURL = oldCreate; URL.revokeObjectURL = oldRevoke; }
});

test("disposing during image hydration does not create or retain an object URL", async () => {
  const { doc } = documentFixture();
  let finish!: (blob: Blob) => void;
  const image = new Promise<Blob>(resolve => { finish = resolve; });
  const repo = { getSelection: async () => selection("custom", "s"), getSkin: async () => createBuiltinSkin("dark"), readAsset: async () => image } as SkinRepository;
  const runtime = createSkinRuntime(repo);
  const oldCreate = URL.createObjectURL;
  let creates = 0;
  URL.createObjectURL = () => { creates++; return "blob:unexpected"; };
  try {
    const applying = runtime.apply(doc);
    runtime.dispose();
    finish(new Blob(["test"]));
    await applying;
    assert.equal(creates, 0);
  } finally { URL.createObjectURL = oldCreate; }
});

test("a failed obsolete image read still applies the newer queued selection", async () => {
  const { doc, root } = documentFixture();
  let current = selection("custom", "broken");
  let fail!: (error: Error) => void;
  let started!: () => void;
  const reading = new Promise<void>(resolve => { started = resolve; });
  const repo = {
    getSelection: async () => current,
    getSkin: async () => ({ ...createBuiltinSkin("dark"), id: "broken" }),
    readAsset: () => { started(); return new Promise<Blob>((_, reject) => { fail = reject; }); },
    setSelection: async (value: SkinSelection) => { current = value; },
  } as SkinRepository;
  const runtime = createSkinRuntime(repo);
  try {
    const first = runtime.apply(doc);
    await reading;
    const next = runtime.setMode("light");
    await Promise.resolve();
    fail(new Error("obsolete asset missing"));
    await Promise.all([first, next]);
    assert.equal(root.dataset.renovelSkinTone, "light");
  } finally { runtime.dispose(); }
});

test("duplicate notifications reuse image URLs and 900px uses the mobile crop", async () => {
  const { doc, view } = documentFixture();
  view.innerWidth = 900;
  const current = selection("custom", "landscape");
  const targets: string[] = [];
  const repo = {
    getSelection: async () => current,
    getSkin: async () => ({ ...createBuiltinSkin("dark"), id: "landscape", updatedAt: 1 }),
    readAsset: async (_id: string, target: string) => { targets.push(target); return new Blob(["image"]); },
  } as unknown as SkinRepository;
  const runtime = createSkinRuntime(repo);
  try {
    await runtime.apply(doc);
    await runtime.apply(doc);
    assert.deepEqual(targets, ["mobile"]);
    view.innerWidth = 901;
    await runtime.apply(doc);
    assert.deepEqual(targets, ["mobile", "desktop"]);
  } finally { runtime.dispose(); }
});

test("embedded workbench lets its host paint the one continuous wallpaper", async () => {
  const { doc, root, view, styles } = documentFixture();
  Object.assign(view, { frameElement: { classList: { contains: (name: string) => name === "novel-workbench-frame" } } });
  let reads = 0;
  const repo = {
    getSelection: async () => selection("custom", "embedded"),
    getSkin: async () => ({ ...createBuiltinSkin("light"), id: "embedded" }),
    readAsset: async () => { reads++; return new Blob(["image"]); },
  } as SkinRepository;
  const runtime = createSkinRuntime(repo);
  try {
    await runtime.initialize(doc);
    assert.equal(root.dataset.renovelWallpaperOwner, "host");
    assert.equal(root.style.values.get("--renovel-skin-image"), "none");
    assert.equal(reads, 0);
    assert.match(styles[0].textContent, /data-renovel-wallpaper-owner="host"\] body::before \{\s*display:none!important/);
  } finally { runtime.dispose(); }
});
