import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import vm from "node:vm";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

let bridgeModule;
async function loadBridge() {
  bridgeModule ??= (async () => {
    const result = await build({ entryPoints: [fileURLToPath(new URL("../src/workbench-bridge.ts", import.meta.url))], bundle: true, format: "esm", platform: "node", write: false });
    return import(`data:text/javascript;base64,${Buffer.from(result.outputFiles[0].text).toString("base64")}`);
  })();
  return bridgeModule;
}

test("web TXT import shares upload and preview, uses compact metadata, and reuses the preview", async () => {
  const { createWorkbenchBridge } = await loadBridge();
  const previousWindow = globalThis.window;
  globalThis.window = { location: { origin: "https://renovel.test" } };
  try {
    const uploads = [], previews = [];
    const bridge = createWorkbenchBridge({
      authFetch: async (url, init) => {
        uploads.push({ url, bytes: new Uint8Array(init.body) });
        await new Promise(resolve => setImmediate(resolve));
        return Response.json({ display_name: "章节.txt", source_revision: { source_id: "source", revision: 1 } });
      },
      requestJson: async (url, init) => {
        if (init.method === "PUT") return {};
        assert.match(url, /split\/preview\?source_revision=1&compact=true$/);
        previews.push(JSON.parse(init.body));
        await new Promise(resolve => setImmediate(resolve));
        return { nodes: [{ kind: "chapter", title: "第一节 开始", text: "", word_count: 2300, line_number: 13 }] };
      },
    });
    const bytes = Uint8Array.from([255, 254, 0, 78]);
    const filePath = bridge.registerFile("章节.txt", bytes);
    const results = await Promise.all([bridge.invoke("preview_txt_chapters", { filePath }), bridge.invoke("parse_book", { filePath })]);
    assert.ok(results.every(result => result.success), JSON.stringify(results));
    assert.equal(uploads.length, 1);
    assert.match(uploads[0].url, /source\?compact=true$/);
    assert.deepEqual(uploads[0].bytes, bytes, "upload must retain UTF-16 bytes");
    assert.equal(previews.length, 1);
    assert.deepEqual(results[0].data.chapters, [{ index: 1, title: "第一节 开始", wordCount: 2300, lineNumber: 13 }]);
    assert.equal(results[1].data.totalWords, 2300);
    await bridge.invoke("preview_txt_chapters", { filePath });
    assert.equal(previews.length, 1, "returning to the preview must not download the book again");
    await bridge.invoke("preview_txt_chapters", { filePath, rules: { mode: "custom", customPattern: "第.*节" } });
    assert.equal(previews.length, 2, "changed rules must be reparsed");
  } finally { globalThis.window = previousWindow; }
});

test("failed web previews remain visible to the caller and can be retried", async () => {
  const { createWorkbenchBridge } = await loadBridge();
  const previousWindow = globalThis.window;
  globalThis.window = { location: { origin: "https://renovel.test" } };
  try {
    let attempts = 0;
    const bridge = createWorkbenchBridge({
      authFetch: async () => Response.json({ source_revision: { source_id: "source", revision: 1 } }),
      requestJson: async (url, init) => {
        if (init.method === "PUT") return {};
        if (++attempts === 1) throw new Error("连接中断，请重试");
        return { nodes: [{ kind: "chapter", title: "第一节", text: "", word_count: 2, line_number: 1 }] };
      },
    });
    const filePath = bridge.registerFile("章节.txt", new Uint8Array([1]));
    const failure = await bridge.invoke("preview_txt_chapters", { filePath });
    assert.equal(failure.success, false);
    assert.match(failure.error.message, /连接中断/);
    assert.equal((await bridge.invoke("preview_txt_chapters", { filePath })).success, true);
    assert.equal(attempts, 2);
  } finally { globalThis.window = previousWindow; }
});

test("native TXT import retains its existing requests and rules", async () => {
  const { createWorkbenchBridge } = await loadBridge();
  const previousWindow = globalThis.window;
  globalThis.window = { __TAURI_INTERNALS__: {}, location: { origin: "http://localhost" } };
  try {
    const requests = [];
    const bridge = createWorkbenchBridge({
      authFetch: async url => { requests.push(url); return Response.json({ source_revision: { source_id: "native", revision: 1 } }); },
      requestJson: async (url, init) => {
        requests.push(url);
        return init.method === "PUT" ? {} : { nodes: [{ kind: "chapter", title: "第一节", text: "正文" }] };
      },
    });
    const filePath = bridge.registerFile("native.txt", new Uint8Array([1]));
    const response = await bridge.invoke("preview_txt_chapters", { filePath });
    assert.equal(response.success, true);
    assert.equal(response.data.chapters[0].wordCount, 2);
    assert.ok(requests.every(url => !url.includes("compact=")));
    assert.equal((await bridge.invoke("get_txt_split_rules")).data.chapterSuffix, "章");
  } finally { globalThis.window = previousWindow; }
});

async function splitComponent({ web = true, preview }) {
  const source = await readFile(new URL("../public/workbench/assets/Wizard-DMWAeO_F.js", import.meta.url), "utf8");
  const start = source.indexOf('setup(I,{expose:b,emit:F})', source.indexOf('name:"TxtSplitConfig"'));
  const bodyStart = source.indexOf('{const e=I', start) + 1;
  const body = source.slice(bodyStart, source.indexOf('return b({getRules:', bodyStart));
  const mounted = [], watchers = [];
  const props = { filePath: "one.txt", modelValue: null };
  const state = vm.runInNewContext(`(()=>{${body}return {run:_,chapters:r,loading:l,error:previewError}})()`, {
    I: props, F() {}, window: { __RENOVEL_WEB_IMPORT__: web }, Error,
    kt: () => ({ getTxtSplitRules: async () => ({}), saveTxtSplitRules: async rules => rules, previewTxtChapters: preview }),
    et: value => value, M: value => ({ value }),
    st: (get, callback) => watchers.push({ get, callback }), Y: callback => mounted.push(callback),
  });
  return { state, props, mount: mounted[0], fileChanged: watchers.at(-1).callback };
}

test("only the web TXT wizard previews automatically and presents recoverable errors", async () => {
  let calls = 0;
  const component = await splitComponent({ preview: async () => { if (++calls === 1) throw new Error("网络暂时不可用"); return [{ title: "第一节" }]; } });
  await component.mount();
  assert.equal(calls, 1);
  assert.equal(component.state.loading.value, false);
  assert.equal(component.state.error.value, "网络暂时不可用");
  await component.state.run();
  assert.equal(component.state.error.value, "");
  assert.equal(component.state.chapters.value.length, 1);
  const native = await splitComponent({ web: false, preview: async () => { throw new Error("native must remain manual"); } });
  await native.mount();
  assert.equal(native.state.error.value, "");
  assert.equal(native.state.chapters.value.length, 0);
});

test("an older web preview cannot replace a subsequently selected file", async () => {
  const pending = [];
  const component = await splitComponent({ preview: path => new Promise(resolve => pending.push({ path, resolve })) });
  const first = component.mount();
  await new Promise(resolve => setImmediate(resolve));
  component.props.filePath = "two.txt";
  const second = component.state.run();
  await new Promise(resolve => setImmediate(resolve));
  pending[1].resolve([{ title: "第二份文件" }]);
  await second;
  pending[0].resolve([{ title: "旧文件" }]);
  await first;
  assert.equal(component.state.chapters.value[0].title, "第二份文件");
});

test("web import bypasses stale legacy chunks without changing native module resolution", async () => {
  const source = await readFile(new URL("../public/workbench/web-import.js", import.meta.url), "utf8");
  for (const native of [false, true]) {
    const maps = [];
    const window = { parent: native ? { __TAURI_INTERNALS__: {} } : {} };
    vm.runInNewContext(source, { window, document: { createElement: () => ({}), head: { appendChild: map => maps.push(map) } } });
    assert.equal(maps.length, native ? 0 : 1);
    if (!native) {
      assert.equal(window.__RENOVEL_WEB_IMPORT__, true);
      assert.equal(maps[0].type, "importmap");
      const imports = JSON.parse(maps[0].textContent).imports;
      assert.match(imports["/workbench/assets/Wizard-DMWAeO_F.js"], /\?web-txt=/);
      assert.match(imports["/workbench/assets/project-CxYZdS6r.js"], /\?web-txt=/);
    }
  }
});
