import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import vm from "node:vm";

const bridgeSource = fs.readFileSync(new URL("../public/workbench/bridge.js", import.meta.url), "utf8");
const modelManagementSource = fs.readFileSync(
  new URL("../public/workbench/assets/ModelManagement-CGJkAAxC.js", import.meta.url),
  "utf8",
);

function defaultsSession(invoke) {
  const start = bridgeSource.indexOf("  function bridgeData(response) {");
  const end = bridgeSource.indexOf("  function roleModelList() {", start);
  assert.ok(start >= 0 && end > start);
  const context = { bridge: () => ({ invoke }) };
  vm.runInNewContext(bridgeSource.slice(start, end), context);
  return context;
}

test("saved image default survives a fresh settings session and a second save", async () => {
  const expected = {
    imageModelId: "seedream-image",
    illustrationPromptModelId: "prompt-text",
    visionModelId: "vision-text",
    illustrationPromptTemplateId: "prompt-template",
    summaryModelId: "summary-text",
    rewriteModelId: "rewrite-text",
    summaryTemplateId: "summary-template",
    rewriteTemplateId: "rewrite-template",
  };
  let stored = {};
  const invoke = async (command, args) => {
    if (command === "save_global_defaults") stored = JSON.parse(JSON.stringify(args.defaults));
    else assert.equal(command, "get_global_defaults");
    return { success: true, data: { defaults: structuredClone(stored) } };
  };
  await defaultsSession(invoke).saveGlobalDefaults(expected);
  const reopened = defaultsSession(invoke);
  const restored = await reopened.loadGlobalDefaults();
  assert.deepEqual(JSON.parse(JSON.stringify(restored)), expected);
  await reopened.saveGlobalDefaults(restored);
  assert.deepEqual(stored, expected, "saving reopened settings must not clear the image binding");
});

test("an unset or explicitly cleared image default stays empty in a fresh session", async () => {
  for (const defaults of [{}, { imageModelId: null }, { imageModelId: "" }]) {
    const session = defaultsSession(async () => ({ success: true, data: { defaults } }));
    assert.equal((await session.loadGlobalDefaults()).imageModelId, "");
  }
});

function deferred() {
  let resolve;
  const promise = new Promise((nextResolve) => { resolve = nextResolve; });
  return { promise, resolve };
}

function roleCatalogContext(responses, selects = []) {
  const calls = [];
  const listeners = new Map();
  const document = {
    querySelectorAll: () => selects,
    createElement: () => ({
      value: "",
      textContent: "",
    }),
  };
  const context = {
    document,
    window: {
      addEventListener: (name, handler) => listeners.set(name, handler),
    },
    bridge: () => ({
      invoke: () => {
        const response = responses[calls.length];
        calls.push(response);
        return response.promise;
      },
    }),
  };
  // Load the production cache declarations together. Invalidation owns both
  // text and image catalogues; a hand-maintained partial VM used to omit the
  // image generation counter and failed before either behaviour was tested.
  const stateStart = bridgeSource.indexOf("  var roleModelCache = null;");
  const stateEnd = bridgeSource.indexOf("  var roleTemplateCache = null;", stateStart);
  const start = bridgeSource.indexOf("  function roleModelList() {");
  const end = bridgeSource.indexOf("  function roleTemplateList() {", start);
  assert.ok(stateStart >= 0 && stateEnd > stateStart, "model catalogue state should remain together");
  assert.ok(start >= 0 && end > start, "role model catalog functions should remain in bridge.js");
  vm.runInNewContext(`${bridgeSource.slice(stateStart, stateEnd)}\n${bridgeSource.slice(start, end)}\nglobalThis.roleModelList = roleModelList;\nglobalThis.imageModelList = imageModelList;\nglobalThis.invalidateRoleModelCatalog = invalidateRoleModelCatalog;`, context);
  return { context, calls, listeners };
}

test("late model catalog response is refetched and never returned to a mounted selector", async () => {
  const oldResponse = deferred();
  const newResponse = deferred();
  const imageResponse = deferred();
  const { context, calls } = roleCatalogContext([oldResponse, newResponse, imageResponse]);

  const firstRead = vm.runInContext("roleModelList()", context);
  vm.runInContext("invalidateRoleModelCatalog()", context);
  oldResponse.resolve({ success: true, data: { models: [{ id: "old-model" }] } });
  newResponse.resolve({ success: true, data: { models: [{ id: "new-model" }] } });
  imageResponse.resolve({ success: true, data: { models: [] } });

  const models = await firstRead;
  assert.deepEqual(models.map((model) => model.id), ["new-model"]);
  assert.equal(calls.length, 3, "invalidation should refresh both text and image catalogues");
});

test("catalog invalidation refreshes already mounted role selectors", async () => {
  const oldResponse = deferred();
  const newResponse = deferred();
  const imageResponse = deferred();
  const options = [];
  const select = {
    value: "old-model",
    options,
    remove: (index) => options.splice(index, 1),
    appendChild: (option) => options.push(option),
  };
  const imageOptions = [];
  const imageSelect = { className: "renovel-image-model", value: "", options: imageOptions,
    remove: index => imageOptions.splice(index, 1), appendChild: option => imageOptions.push(option) };
  const visionOptions = [];
  const visionSelect = { className: "renovel-vision-model", value: "", options: visionOptions,
    remove: index => visionOptions.splice(index, 1), appendChild: option => visionOptions.push(option) };
  const { context } = roleCatalogContext([oldResponse, newResponse, imageResponse], [select, imageSelect, visionSelect]);

  vm.runInContext("roleModelList()", context);
  vm.runInContext("invalidateRoleModelCatalog()", context);
  oldResponse.resolve({ success: true, data: { models: [{ id: "old-model" }] } });
  newResponse.resolve({ success: true, data: { models: [{ id: "new-model", name: "New model" }] } });
  imageResponse.resolve({ success: true, data: { models: [{ id: "image-model", modelKind: "image", name: "Image model" }, { id: "text-only" }] } });
  await new Promise((resolve) => setImmediate(resolve));

  assert.deepEqual(options.map((option) => option.value), ["new-model"]);
  assert.deepEqual(imageOptions.map(option => option.value), ["", "image-model"]);
  assert.deepEqual(visionOptions.map(option => option.value), ["", "new-model"]);
  assert.equal(visionSelect.value, "");
});

test("simultaneous stale text and image responses cannot repopulate either cache", async () => {
  const responses = Array.from({ length: 4 }, deferred);
  const { context, calls } = roleCatalogContext(responses);
  const textRead = vm.runInContext("roleModelList()", context);
  const imageRead = vm.runInContext("imageModelList()", context);
  vm.runInContext("invalidateRoleModelCatalog()", context);
  responses.forEach((response, index) => response.resolve({ success: true, data: { models: [
    { id: index < 2 ? "old-text" : "new-text" },
    { id: index < 2 ? "old-image" : "new-image", modelKind: "image" },
  ] } }));
  assert.deepEqual((await textRead).map(model => model.id), ["new-text"]);
  assert.deepEqual((await imageRead).map(model => model.id), ["new-image"]);
  assert.deepEqual((await vm.runInContext("imageModelList()", context)).map(model => model.id), ["new-image"]);
  assert.equal(calls.length, 4);
});

test("legacy model management dispatches catalog invalidation after direct parent invoke", async () => {
  const calls = [];
  const events = [];
  const end = modelManagementSource.indexOf(";import{M as Ie");
  assert.ok(end > 0, "legacy model bundle invokeLegacy marker should remain present");
  const invokeSource = modelManagementSource.slice(modelManagementSource.indexOf("const invokeLegacy="), end);
  const context = {
    Event: class Event {
      constructor(type) { this.type = type; }
    },
    window: {
      parent: {
        __RENOVEL_WORKBENCH__: {
          invoke: (...args) => {
            calls.push(args);
            return Promise.resolve({ success: true });
          },
        },
      },
      dispatchEvent: (event) => events.push(event.type),
    },
  };
  vm.runInNewContext(`${invokeSource}\nglobalThis.invokeLegacy = invokeLegacy;`, context);
  await vm.runInContext('invokeLegacy("create_ai_model", { name: "test" })', context);

  assert.equal(calls.length, 1);
  assert.equal(calls[0][0], "create_ai_model");
  assert.deepEqual(events, ["renovel-model-catalog-changed"]);
});

test("shared model editor invalidates the same catalog as the legacy defaults selectors", async () => {
  const hooks=fs.readFileSync(new URL('../public/workbench/illustration-hooks.js',import.meta.url),'utf8');
  const handlers=new Map(),events=[];
  let refreshes=0;
  const context={document:{addEventListener(){}},CustomEvent:class {constructor(type){this.type=type}},window:{
    addEventListener:(type,handler)=>handlers.set(type,handler),
    __RENOVEL_REFRESH_MODELS__:async()=>{refreshes+=1},
    dispatchEvent:event=>events.push(event.type),
  }};
  vm.runInNewContext(hooks,context);
  await handlers.get('renovel:illustrations:changed')({detail:{kind:'model'}});
  assert.equal(refreshes,1);
  assert.deepEqual(events,['renovel-model-catalog-changed']);
});
