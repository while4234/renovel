import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { patchLegacySkinSource } from "../../../scripts/patch-legacy-skin.mjs";
import vm from "node:vm";
import { build } from "esbuild";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const read = file => readFile(path.join(root, file), "utf8");

let pickerModule;
async function loadPicker() {
  pickerModule ??= build({ absWorkingDir: root, entryPoints: ["apps/ui/src/skin-image-picker.ts"], bundle: true, format: "esm", platform: "node", write: false }).then(result => import(`data:text/javascript;base64,${Buffer.from(result.outputFiles[0].text).toString("base64")}`));
  return pickerModule;
}

test("Android skin images own authorized bytes and remain readable after the picker closes", async () => {
  const { pickAuthorizedSkinImage } = await loadPicker();
  const bytes = Buffer.from("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+j8p0AAAAASUVORK5CYII=", "base64");
  const commands = [];
  const file = await pickAuthorizedSkinImage(async (command, args) => {
    commands.push([command, args]);
    return command === "mobile_open_document" ? { uri: "content://test/skin", displayName: "测试.png", byteLen: bytes.length } : { byteLen: bytes.length, contentBase64: bytes.toString("base64") };
  });
  assert.equal(file.name, "测试.png");
  assert.equal(file.type, "image/png");
  assert.deepEqual(Buffer.from(await file.arrayBuffer()), bytes);
  assert.deepEqual(commands, [["mobile_open_document", { mimeType: "image/*" }], ["mobile_read_document", { uri: "content://test/skin" }]]);
});

test("Android skin picker rejects oversized documents before reading and handles cancellation", async () => {
  const { pickAuthorizedSkinImage } = await loadPicker();
  let calls = 0;
  await assert.rejects(pickAuthorizedSkinImage(async () => { calls++; return { uri: "content://test/large", byteLen: 10 * 1024 * 1024 + 1 }; }), /10 MiB/);
  assert.equal(calls, 1);
  assert.equal(await pickAuthorizedSkinImage(async () => { throw new Error("document picker cancelled"); }), null);
  await assert.rejects(pickAuthorizedSkinImage(async command => {
    if (command === "mobile_open_document") return { uri: "content://test/lost", byteLen: 1 };
    throw new Error("permission denied");
  }), /重新选择/);
});

test("React and legacy adapters build the same semantic runtime and image processor", async () => {
  const [entry, adapter, generator, theme] = await Promise.all([
    read("packages/skin/src/legacy-entry.ts"), read("apps/ui/src/skin-adapter.ts"),
    read("scripts/build-legacy-skin.mjs"), read("packages/skin/src/legacy-theme.ts"),
  ]);
  assert.match(entry, /createSkinRuntime/);
  assert.match(adapter, /createSkinRuntime/);
  assert.match(entry, /preview: previewSkin/);
  assert.match(generator, /bundle: true/);
  assert.match(generator, /image-worker\.ts/);
  assert.doesNotMatch(entry + adapter, /#[\da-f]{6}/i);
  assert.doesNotMatch(theme, /data-renovel-skin-tone="light"/);
  for (const page of ["model-management", "prompt-management", "renovel-sync-center", "pipeline-workspace"]) assert.ok(theme.includes(page));
  for (const token of ["--accent-primary", "--accent-contrast", "--surface-0", "--text-primary"]) assert.ok(theme.includes(token));
});

test("settings has an accessible shell overlay and uses shared previews instead of CSS-only crops", async () => {
  const source = await read("apps/ui/public/workbench/settings-center.js");
  assert.match(source, /root\.insertBefore\(link, syncLink\)/);
  assert.match(source, /#\/projects\?view=settings/);
  assert.match(source, /document\.body\.appendChild\(mount\)/);
  assert.match(source, /__RENOVEL_SHELL_OVERLAY__\.position/);
  assert.match(await read("apps/ui/public/workbench/shell-overlay.js"), /window.innerHeight - top/);
  assert.match(source, /api\.preview/);
  assert.match(source, /revokeEditorPreviewUrls/);
  assert.match(source, /revokeLibraryPreviewUrls/);
  assert.match(source, /type="text"/);
  assert.match(source, /aria-live/);
  assert.match(source, /applyAfterCreate/);
  assert.match(source, /仅保存/);
});

test("mobile navigation has separate equal-height sync and settings cells", async () => {
  const css = await read("apps/ui/public/workbench/mobile.css");
  assert.match(css, /grid-template-rows:\s*repeat\(2,\s*44px\)/);
  assert.match(css, /renovel-sync-nav[^{}]*\{[^}]*grid-row:\s*1/s);
  assert.match(css, /renovel-settings-nav[^{}]*\{[^}]*grid-row:\s*2/s);
  assert.match(css, /align-items:\s*center/);
  assert.match(css, /justify-content:\s*center/);
});

test("legacy startup patch is idempotent and refuses missing or duplicate anchors", async () => {
  const anchor = 'sA.initTheme();document.body.setAttribute("arco-theme","dark");';
  const patched = patchLegacySkinSource(`before;${anchor}after;`);
  assert.equal(patchLegacySkinSource(patched), patched);
  assert.match(patched, /renovelSkinTone/);
  assert.throws(() => patchLegacySkinSource("unexpected new bundle"), /expected 1, found 0/);
  assert.throws(() => patchLegacySkinSource(anchor + anchor), /expected 1, found 2/);
  const asset = await read("apps/ui/public/workbench/assets/index-BgQ00rP4.js");
  assert.equal(patchLegacySkinSource(asset), asset);
});

test("native CSP permits local image blobs and the same-origin image worker", async () => {
  const config = JSON.parse(await read("apps/native/src-tauri/tauri.conf.json"));
  assert.match(config.app.security.csp, /img-src 'self' blob:/);
  assert.match(config.app.security.csp, /worker-src 'self'/);
});

test("direct workbench links enter through the host instead of showing an empty catalog", async () => {
  const packageMetadata = JSON.parse(await read("apps/ui/package.json"));
  const webVersion = `${packageMetadata.version}-web`;
  const nativeVersion = `${packageMetadata.version}-native`;
  const source = await read("apps/ui/public/workbench/bridge.js");
  let destination;
  const window = { location: { hash: "#/projects?view=settings", replace(value) { destination = value; } } };
  window.parent = window;
  vm.runInNewContext(source, { window });
  assert.equal(destination, "/#/projects?view=settings");
  const result = await build({ absWorkingDir: root, entryPoints: ["apps/ui/src/workbench-entry.ts"], bundle: true, format: "esm", platform: "node", write: false });
  const { workbenchEntry } = await import(`data:text/javascript;base64,${Buffer.from(result.outputFiles[0].text).toString("base64")}`);
  assert.equal(workbenchEntry(window.location.hash), `/workbench/index.html?v=${nativeVersion}#/projects?view=settings`);
  assert.equal(workbenchEntry("#/settings"), `/workbench/index.html?v=${nativeVersion}#/settings`);
  assert.equal(workbenchEntry("#/unrecognized"), `/workbench/index.html?v=${nativeVersion}`);
  assert.equal(workbenchEntry("#/settings", true), `/workbench/index.html?v=${webVersion}#/projects?view=settings`);
});

test("shell overlays fill the available viewport and release the hidden page's focus", async () => {
  const main = { inert: false, style: { visibility: "" }, getBoundingClientRect: () => ({ top: 97, left: 0, width: 390, height: 300 }) };
  const mount = { dataset: {}, style: {} };
  const navigation = { getBoundingClientRect: () => ({ bottom: 97 }) };
  const context = { window: { innerWidth: 390, innerHeight: 844 }, document: { querySelector(selector) {
    if (selector === ".main-container") return main;
    if (selector === ".sidebar-container") return navigation;
    return mount.dataset.renovelOverlayActive === "true" ? mount : null;
  } } };
  vm.runInNewContext(await read("apps/ui/public/workbench/shell-overlay.js"), context);
  const overlay = context.window.__RENOVEL_SHELL_OVERLAY__;
  assert.equal(overlay.position(mount), true);
  assert.equal(mount.style.height, "747px");
  assert.equal(mount.style.width, "390px");
  assert.equal(main.inert, true);
  assert.equal(main.style.visibility, "hidden");
  overlay.hide(mount);
  assert.equal(main.inert, false);
  assert.equal(main.style.visibility, "");
  mount.style.display = "none";
  assert.equal(overlay.position(mount), false);
  assert.equal(main.inert, false);
});
