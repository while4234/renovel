import test from 'node:test';
import assert from 'node:assert/strict';
import { build } from 'esbuild';
import { fileURLToPath } from 'node:url';
async function load(name) {
  const bundle = await build({ entryPoints: [fileURLToPath(new URL(`../src/${name}.ts`, import.meta.url))], bundle: true, write: false, format: 'esm', platform: 'node' });
  return import(`data:text/javascript;base64,${Buffer.from(bundle.outputFiles[0].text).toString('base64')}`);
}
const { WebImageCache } = await load('web-image-cache');
const { createIllustrationBridge } = await load('illustration-bridge');
const { createWorkbenchBridge } = await load('workbench-bridge');
const { createWebRequestLoader } = await load('web-request-loader');
const { WebRevisionCache } = await load('web-revision-cache');
const { WebTaskMonitor, webFailureGroups, taskFailureMessage } = await load('web-task-monitor');
const key = (assetId = 'a', thumbnail = false) => ({ projectId: '11111111-1111-4111-8111-111111111111', assetId, thumbnail });
const deferred = () => { let resolve, reject; const promise = new Promise((a, b) => { resolve = a; reject = b; }); return { promise, resolve, reject }; };

test('Web progress reads independently, coalesces ticks and fences navigation responses', async () => {
  const gate = deferred(); const states = []; let calls = 0;
  const monitor = new WebTaskMonitor(async (url, init) => { calls++; assert.ok(url.endsWith('/activity')); assert.equal(init.cache, 'no-store'); return gate.promise; }, 'one', value => states.push(value));
  monitor.start(); await monitor.refresh(); assert.equal(calls, 1);
  monitor.stop(); gate.resolve({ projectId: 'one' }); await new Promise(r => setImmediate(r));
  assert.equal(states.length, 0, 'a late response cannot repopulate the old project');
});

test('Web progress preserves the last confirmed status during a read failure and recovers', async () => {
  const states = []; let fail = false;
  const monitor = new WebTaskMonitor(async () => { if (fail) throw Error('502'); return { projectId: 'one', tasks: [{ status: 'error', message: 'provider failure' }] }; }, 'one', value => states.push(value));
  try {
    monitor.start(); await new Promise(r => setImmediate(r));
    fail = true; await monitor.refresh();
    assert.equal(states.at(-1).activity.tasks[0].message, 'provider failure');
    assert.match(states.at(-1).error, /状态暂未更新/);
    fail = false; await monitor.refresh(); assert.equal(states.at(-1).error, undefined);
  } finally { monitor.stop(); }
});

test('Web retry acknowledges immediately, coalesces double clicks and never reads the full book', async () => {
  const previous = globalThis.window;
  globalThis.window = { location: { origin: 'https://fixture.test' } };
  const gate = deferred(), events = []; let calls = 0;
  try {
    const bridge = createWorkbenchBridge({ authFetch: async () => Response.json({}), iframe: () => ({ contentWindow: { postMessage: event => events.push(event) } }), requestJson: async url => {
      calls++; assert.equal(url, '/api/projects/one/workspace?view=execution'); return gate.promise;
    } });
    const first = bridge.invoke('retry_failed', { projectId: 'one', rewriteOnly: true });
    const second = bridge.invoke('retry_failed', { projectId: 'one', rewriteOnly: true });
    assert.equal(first, second);
    assert.equal(events[0].event, 'web-command-state'); assert.equal(events[0].payload.pending, true);
    // Lease acquisition is asynchronous, including the no-DOM test bypass.
    // Acknowledgement/deduplication stay synchronous; preparation follows it.
    await new Promise(resolve => setImmediate(resolve));
    assert.equal(calls, 1);
    gate.resolve({ chapters: [] });
    assert.equal((await first).success, false);
    assert.match(events.at(-1).payload.error, /没有可重试/);
  } finally { globalThis.window = previous; }
});

test('Web observed failures drive chapter retry affordances without changing native state', async () => {
  const previous = globalThis.window;
  try {
    for (const native of [false, true]) {
      globalThis.window = { location: { origin: 'https://fixture.test' }, ...(native ? { __TAURI_INTERNALS__: {} } : {}) };
      const bridge = createWorkbenchBridge({ authFetch: async () => Response.json({}), requestJson: async () => ({ snapshot: {}, source: {}, split: {}, chapters: [{ id: 'one', title: '第一章', needsRewrite: true }] }) });
      bridge.observeWebActivity('project', [{ chapterId: 'one', chapterTitle: '第一章', stage: 4, status: 'error', message: 'provider quota fixture' }]);
      const response = await bridge.invoke('list_chapters', { projectId: 'project' });
      assert.equal(response.success, true);
      assert.equal(response.data.chapters[0].stageStatus[4].status, native ? 'pending' : 'error');
      if (!native) {
        assert.equal(response.data.chapters[0].stageStatus[4].message, 'provider quota fixture');
        assert.equal(response.data.chapters[0].stageStatus[4].errorInfo, 'provider quota fixture');
      }
      bridge.observeWebActivity('');
      const cleared = await bridge.invoke('list_chapters', { projectId: 'project' });
      assert.equal(cleared.data.chapters[0].stageStatus[4].status, 'pending');
    }
  } finally { globalThis.window = previous; }
});

test('Web retry fences pre-reset polls, preserves successful scenes and scopes chapter failures', async () => {
  const delayed = deferred(), states = []; let reads = 0;
  const activity = { projectId: 'one', tasks: [
    { chapterId: 'a', stage: 4, kind: 'scene', windowId: 's2', status: 'error', message: 'old failure' },
    { chapterId: 'b', stage: 4, kind: 'scene', windowId: 's1', status: 'error', message: 'untouched failure' },
  ], chapters: [{ id: 'a', rewriteScenes: { total: 3, succeeded: 2, failed: 1, running: 0, pending: 0 } }] };
  const monitor = new WebTaskMonitor(async () => {
    reads++;
    if (reads === 1) return structuredClone(activity);
    if (reads === 2) return delayed.promise;
    throw new Error('temporary outage after accepted retry');
  }, 'one', value => states.push(value));
  try {
    monitor.start(); await new Promise(r => setImmediate(r));
    const old = monitor.refresh();
    monitor.resetFailedChapters(['a']);
    await new Promise(r => setImmediate(r));
    delayed.resolve(activity); await old;
    const latest = states.at(-1);
    assert.deepEqual(latest.activity.tasks.map(row => row.chapterId), ['b']);
    assert.deepEqual(latest.activity.chapters[0].rewriteScenes, { total: 3, succeeded: 2, failed: 0, running: 0, pending: 1 });
    assert.match(latest.error, /temporary outage/);
  } finally { monitor.stop(); }
});

test('Web failures preserve multiple scene numbers, counts and detailed errors', () => {
  const tasks = [0, 2].map(sceneIndex => ({ chapterId: 'a', stage: 4, kind: 'scene', windowId: `s${sceneIndex}`, sceneIndex, sceneCount: 3, status: 'error', message: `provider detail ${sceneIndex} (502)` }));
  const group = [...webFailureGroups([...tasks, tasks[0]]).values()][0];
  assert.equal(group.failedScenes, 2);
  assert.match(group.message, /失败 2\/3/);
  assert.match(group.message, /场景 1：provider detail 0 \(502\)/);
  assert.match(group.message, /场景 3：provider detail 2 \(502\)/);
  assert.match(taskFailureMessage(null), /任务执行失败/);
});

test('chapter cache reuses index-confirmed revisions, revalidates stale observations and rejects late writes', async () => {
  let now = 0, reads = 0; const cache = new WebRevisionCache(() => now, 1000, 2);
  const fetch = async () => ({ text: `body-${++reads}` });
  cache.observe('one', 'v1'); assert.equal((await cache.read('one', fetch)).text, 'body-1');
  now = 2000; assert.equal((await cache.read('one', fetch)).text, 'body-1');
  now = 11000; assert.equal((await cache.read('one', fetch)).text, 'body-2');
  cache.observe('one', 'v2'); assert.equal((await cache.read('one', fetch)).text, 'body-3');
  const delayed = deferred(); cache.observe('two', 'v1'); const pending = cache.read('two', () => delayed.promise);
  cache.clear(); delayed.resolve({ text: 'old' }); await pending;
  cache.observe('two', 'v2'); assert.equal((await cache.read('two', fetch)).text, 'body-4');
});

test('Web images share in-flight reads, survive panel navigation and reuse original bytes for saving', async () => {
  let calls = 0; const pending = deferred();
  const cache = new WebImageCache(async () => { calls++; return pending.promise; });
  const first = cache.assetUrl(key()), second = cache.assetUrl(key());
  assert.equal(calls, 1);
  pending.resolve(new Blob(['original'], { type: 'image/png' }));
  const [a, b] = await Promise.all([first, second]); assert.equal(a.url, b.url);
  cache.release({ ...key(), ...a }); cache.release({ ...key(), ...b });
  const again = await cache.assetUrl(key()); assert.equal(again.url, a.url);
  assert.equal(await (await cache.content(key())).text(), 'original'); assert.equal(calls, 1);
  const thumb = await cache.assetUrl(key('a', true)); assert.notEqual(thumb.url, a.url); assert.equal(calls, 2);
  cache.invalidate(key().projectId);
});

test('Web cache retries failures and rejects deleted in-flight images without reviving stale entries', async () => {
  let calls = 0; const slow = deferred();
  const cache = new WebImageCache(async () => { calls++; if (calls === 1) throw Error('network'); if (calls === 2) return slow.promise; return new Blob(['fresh']); });
  await assert.rejects(cache.assetUrl(key()), /network/);
  const old = cache.assetUrl(key()); const rejection = assert.rejects(old, /图片已更新/);
  cache.invalidate(key().projectId, 'a');
  const fresh = await cache.assetUrl(key()); slow.resolve(new Blob(['old'])); await rejection;
  assert.equal((await cache.assetUrl(key())).url, fresh.url); assert.equal(calls, 3);
  cache.invalidate(key().projectId);
});

test('Web cache bounds idle memory, protects mounted images and limits concurrent downloads', async () => {
  let calls = 0;
  const cache = new WebImageCache(async () => { calls++; return new Blob(['1234']); }, 8, 2);
  const active = await cache.assetUrl(key('active'));
  for (const id of ['old', 'new']) { const url = await cache.assetUrl(key(id)); cache.release({ ...key(id), ...url }); }
  assert.equal((await cache.assetUrl(key('active'))).url, active.url);
  await cache.assetUrl(key('old')); assert.equal(calls, 4);
  cache.invalidate(key().projectId);
  const gates = []; let running = 0, max = 0;
  const bounded = new WebImageCache(async () => { const gate = deferred(); gates.push(gate); running++; max = Math.max(max, running); await gate.promise; running--; return new Blob(['x']); });
  const downloads = Array.from({ length: 12 }, (_, i) => bounded.assetUrl(key(String(i))));
  for (let i = 0; i < 12; i++) { while (!gates[i]) await new Promise(r => setImmediate(r)); gates[i].resolve(); }
  await Promise.all(downloads); assert.equal(max, 4); bounded.invalidate(key().projectId);
});

test('bridge keeps native URL release behavior and invalidates Web deletes', async () => {
  const previous = globalThis.window;
  try {
    for (const native of [true, false]) {
      globalThis.window = native ? { __TAURI_INTERNALS__: {} } : {};
      let calls = 0;
      const bridge = createIllustrationBridge(async () => ({}), async () => { calls++; return new Response(new Blob(['x'])); });
      const a = await bridge.assetUrl(key()); bridge.releaseAssetUrl({ ...key(), ...a });
      const b = await bridge.assetUrl(key()); assert.equal(calls, native ? 2 : 1);
      assert.equal(a.url === b.url, !native);
      await bridge.request({ method: 'DELETE', path: `/api/projects/${key().projectId}/illustrations/assets/a` });
      bridge.releaseAssetUrl({ ...key(), ...b });
      await bridge.assetUrl(key()); assert.equal(calls, native ? 3 : 2);
      bridge.invalidateProject(key().projectId);
    }
  } finally { globalThis.window = previous; }
});

test('Web catalogue returns projects without waiting for cover bytes', async () => {
  const previous = globalThis.window; globalThis.window = { location: { origin: 'https://fixture.test' } };
  try {
    let downloads = 0;
    const bridge = createWorkbenchBridge({ authFetch: async () => { downloads++; throw Error('slow cover'); }, requestJson: async url => {
      if (url === '/api/projects/catalog') return { projects: [{ id: key().projectId, name: 'Book', cover: { id: 'cover' } }] };
      if (url.endsWith('/settings')) return {};
      throw Error('unexpected fallback');
    } });
    const result = await bridge.invoke('list_projects'); assert.equal(result.success, true);
    assert.equal(result.data.projects.length, 1); assert.equal(downloads, 0);
    assert.match(result.data.projects[0].bookMetadata.coverImage, /\/content\?thumbnail=true$/);
  } finally { globalThis.window = previous; }
});

test('concurrent Web JSON reads share transport but not objects; writes and failures allow fresh reads', async () => {
  let calls = 0; const waiting = deferred();
  const request = createWebRequestLoader(async () => { calls++; if (calls === 1) return waiting.promise; return { value: calls }; });
  const a = request('/api/models'), b = request('/api/models'); assert.equal(calls, 1);
  await request('/api/models', { method: 'PUT' });
  assert.equal((await request('/api/models')).value, 3);
  waiting.resolve({ value: 1 }); const [x, y] = await Promise.all([a, b]); x.value = 90; assert.equal(y.value, 1);
  assert.equal((await request('/api/models')).value, 4);
  let attempts = 0; const retry = createWebRequestLoader(async () => { if (!attempts++) throw Error('offline'); return {}; });
  await assert.rejects(retry('/api/templates'), /offline/); await retry('/api/templates'); assert.equal(attempts, 2);
});

test('Web retries interrupted reads but never repeats writes, authentication failures or endless 502s', async () => {
  let calls = 0; const waits = [];
  const loader = createWebRequestLoader(async () => { if (++calls < 3) throw Object.assign(Error('gateway'), { status: 502 }); return {}; }, async ms => waits.push(ms));
  await Promise.all([loader('/api/models'), loader('/api/models')]); assert.equal(calls, 3); assert.deepEqual(waits, [250, 750]);
  for (const [method, status, expected] of [['GET', 401, 1], ['PUT', 502, 1], ['GET', 502, 3]]) {
    let attempts = 0; const fail = createWebRequestLoader(async () => { attempts++; throw Object.assign(Error('failed'), { status }); }, async () => {});
    await assert.rejects(fail('/api/models', { method }), /failed/); assert.equal(attempts, expected);
  }
});

test('Web project save reads no manuscript, reuses settings and keeps acknowledged writes successful after read-back failure', async () => {
  const previous = globalThis.window; globalThis.window = { location: { origin: 'https://fixture.test' } };
  try {
    let reads = 0, workspaces = 0, writes = 0;
    let settings = { revision: 1, baseJson: '{}', aiJson: '{}', strategyJson: JSON.stringify({ templateDocument: { name: 'Rules', systemPrompt: 'Saved rules' } }), configJson: '{}' };
    const bridge = createWorkbenchBridge({ authFetch: async () => Response.json({}), requestJson: async (url, init = {}) => {
      if (url.endsWith('/workspace?view=index')) { if (++workspaces > 1) throw Error('502'); return { project: { id: key().projectId, name: 'Book' }, snapshot: {}, chapters: [{ id: 'chapter-0' }] }; }
      if (url.endsWith('/settings') && init.method === 'PUT') { writes++; const body = JSON.parse(init.body); assert.equal(body.expectedRevision, 1); settings = { ...settings, ...body, revision: 2 }; return { settings }; }
      if (url.endsWith('/settings')) { reads++; return { settings }; }
      throw Error(`unexpected request ${url}`);
    } });
    const result = await bridge.invoke('update_project', { id: key().projectId, data: { summaryModelId: 'new-summary' } });
    assert.equal(result.success, true); assert.equal(reads, 1); assert.equal(writes, 1);
    assert.equal(JSON.parse(settings.aiJson).summaryModelId, 'new-summary'); assert.equal(workspaces, 2);
  } finally { globalThis.window = previous; }
});

test('Web prompt documents reuse catalogue revisions and keep ordered results with four concurrent readers', async () => {
  const previous = globalThis.window; globalThis.window = {};
  try {
    const rows = Array.from({ length: 7 }, (_, i) => ({ id: `template-${i}`, name: `Rules ${i}`, currentRevision: 1 }));
    let active = 0, max = 0, documents = 0;
    const bridge = createWorkbenchBridge({ authFetch: async () => Response.json({}), requestJson: async url => {
      if (url === '/api/templates') return { templates: rows };
      assert.ok(url.endsWith('/document')); documents++; active++; max = Math.max(max, active);
      await new Promise(r => setTimeout(r, 5)); active--;
      const id = url.split('/')[3]; return { document: { id, name: id, systemPrompt: 'rules' } };
    } });
    const first = await bridge.invoke('list_prompt_templates'); assert.equal(first.success, true);
    assert.equal(documents, 7); assert.equal(max, 4);
    await bridge.invoke('list_prompt_templates'); assert.equal(documents, 7);
    rows[2].currentRevision++; const changed = await bridge.invoke('list_prompt_templates');
    assert.equal(documents, 8); assert.deepEqual(changed.data.templates.map(x => x.id), rows.map(x => x.id));
  } finally { globalThis.window = previous; }
});
