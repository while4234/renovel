import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import { fileURLToPath } from "node:url";

async function load(file) {
  const bundle = await build({ entryPoints: [fileURLToPath(new URL(file, import.meta.url))], bundle: true, format: "esm", platform: "node", write: false });
  return import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString("base64")}`);
}
const { generationProgress, generatedCharacterItems } = await load("../src/illustrations/batch-progress.ts");
const { beginCreationWorkflow } = await load("../src/background-creation.ts");

test("character progress and pagination exclude skipped entries but preserve real results", () => {
  const items = Array.from({length: 196}, (_, i) => ({id: String(i), status: i < 155 ? "skipped" : i < 158 ? "succeeded" : i === 158 ? "failed" : "queued"}));
  const batch = {purpose: "character", total: 196, skipped: 155, succeeded: 3, failed: 1, cancelled: 0, characterItems: items};
  assert.deepEqual(generationProgress(batch), {total:41, processed:4, remaining:37});
  const visible = generatedCharacterItems(batch);
  assert.equal(visible.length, 41);
  assert.equal(visible[0].id, "155");
  assert.equal(visible.filter(item => item.status === "failed").length, 1);
  assert.equal(items.length, 196, "durable skip evidence is preserved");
  assert.deepEqual(generationProgress({...batch, total:155, succeeded:0, failed:0}), {total:0, processed:0, remaining:0});
  assert.equal(generationProgress({...batch, purpose:"scene"}).total,196);
});

test("Android workflow leases cover the entire command and do not affect reads or desktop", async () => {
  const previousWindow = globalThis.window;
  const previousNavigator = Object.getOwnPropertyDescriptor(globalThis, "navigator");
  const calls = [];
  Object.defineProperty(globalThis, "navigator", {configurable:true, value:{userAgent:"Android"}});
  globalThis.window = {__TAURI_INTERNALS__:{invoke:async (command,args) => {calls.push([command,args.id]);}}};
  try {
    const release = await beginCreationWorkflow("start_pipeline");
    assert.equal(calls.length,1);
    assert.equal(calls[0][0],"native_creation_begin");
    await beginCreationWorkflow("get_project");
    assert.equal(calls.length,1);
    await release();
    assert.deepEqual(calls[1],["native_creation_end",calls[0][1]]);
    globalThis.navigator.userAgent = "Windows";
    await (await beginCreationWorkflow("start_pipeline"))();
    assert.equal(calls.length,2);
    globalThis.navigator.userAgent = "Android";
    globalThis.window.__TAURI_INTERNALS__.invoke = async () => {throw new Error("service denied");};
    await assert.rejects(beginCreationWorkflow("regenerate_rewrite"), /service denied/);
  } finally {
    globalThis.window = previousWindow;
    if (previousNavigator) Object.defineProperty(globalThis,"navigator",previousNavigator); else delete globalThis.navigator;
  }
});
