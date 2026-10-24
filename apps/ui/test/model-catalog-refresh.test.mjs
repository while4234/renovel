import assert from "node:assert/strict";
import fs from "node:fs";
import test from "node:test";
import vm from "node:vm";

const bridgeSource = fs.readFileSync(new URL("../public/workbench/bridge.js", import.meta.url), "utf8");
const modelManagementSource = fs.readFileSync(
  new URL("../public/workbench/assets/ModelManagement-CGJkAAxC.js", import.meta.url),
  "utf8",
);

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
    roleModelCache: null,
    roleModelLoad: null,
    roleModelGeneration: 0,
  };
  const start = bridgeSource.indexOf("  function roleModelList() {");
  const end = bridgeSource.indexOf("  function roleTemplateList() {", start);
  assert.ok(start >= 0 && end > start, "role model catalog functions should remain in bridge.js");
  vm.runInNewContext(`${bridgeSource.slice(start, end)}\nglobalThis.roleModelList = roleModelList;\nglobalThis.invalidateRoleModelCatalog = invalidateRoleModelCatalog;`, context);
  return { context, calls, listeners };
}

test("late model catalog response is refetched and never returned to a mounted selector", async () => {
  const oldResponse = deferred();
  const newResponse = deferred();
  const { context, calls } = roleCatalogContext([oldResponse, newResponse]);

  const firstRead = vm.runInContext("roleModelList()", context);
  vm.runInContext("invalidateRoleModelCatalog()", context);
  oldResponse.resolve({ success: true, data: { models: [{ id: "old-model" }] } });
  newResponse.resolve({ success: true, data: { models: [{ id: "new-model" }] } });

  const models = await firstRead;
  assert.deepEqual(models.map((model) => model.id), ["new-model"]);
  assert.equal(calls.length, 2, "generation invalidation should issue a fresh catalog request");
});

test("catalog invalidation refreshes already mounted role selectors", async () => {
  const oldResponse = deferred();
  const newResponse = deferred();
  const options = [];
  const select = {
    value: "old-model",
    options,
    remove: (index) => options.splice(index, 1),
    appendChild: (option) => options.push(option),
  };
  const { context } = roleCatalogContext([oldResponse, newResponse], [select]);

  vm.runInContext("roleModelList()", context);
  vm.runInContext("invalidateRoleModelCatalog()", context);
  oldResponse.resolve({ success: true, data: { models: [{ id: "old-model" }] } });
  newResponse.resolve({ success: true, data: { models: [{ id: "new-model", name: "New model" }] } });
  await new Promise((resolve) => setImmediate(resolve));

  assert.deepEqual(options.map((option) => option.value), ["new-model"]);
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
