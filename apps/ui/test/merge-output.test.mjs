import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';
import { patchMergeOutput } from '../../../scripts/patch-legacy-merge-output.mjs';

const compiled = await build({ entryPoints: [fileURLToPath(new URL('../src/workbench-bridge.ts', import.meta.url))], bundle: true, write: false, format: 'esm', platform: 'node' });
const { createWorkbenchBridge } = await import(`data:text/javascript;base64,${Buffer.from(compiled.outputFiles[0].text).toString('base64')}`);
const projectId = '11111111-1111-4111-8111-111111111111';

test('merge patches are repeatable and refuse unknown source', async () => {
  const source = await readFile(new URL('../public/workbench/assets/Progress-DLX7DR-T.js', import.meta.url), 'utf8');
  assert.equal(patchMergeOutput(source), source);
  assert.throws(() => patchMergeOutput('changed bundle'), /anchor missing/);
});

test('merge statistics refresh only on stable revisions and illustration updates keep正文 mounted', async () => {
  const source = await readFile(new URL('../public/workbench/assets/Progress-DLX7DR-T.js', import.meta.url), 'utf8');
  const bridge = await readFile(new URL('../src/workbench-bridge.ts', import.meta.url), 'utf8');
  const patched = patchMergeOutput(source);
  assert.match(patched, /statsInFlight=null,statsProjectId/);
  assert.match(patched, /const refreshMergeStats=\(\)=>loadMergeStats\(!0\)/);
  assert.match(patched, /get_export_statistics",\{projectId,force\}/);
  assert.match(patched, /const stopStats=q\(mergeStatsRevision,\(\)=>loadMergeStats\(!0\)/);
  assert.match(patched, /window\.addEventListener\("pipeline-stage-complete",onMergeStatsStage\)/);
  assert.match(patched, /Number\.isFinite\(stage\)&&stage<4\)return/);
  assert.doesNotMatch(patched, /window\.addEventListener\("pipeline-project-status",onMergeStatsStage\)/);
  assert.doesNotMatch(patched, /q\(\(\)=>\[r\.currentProject\?\.id,r\.currentChapters\],loadMergeStats/);
  assert.match(patched, /const loadMergeIllustrationsForChapter=async/);
  assert.match(patched, /onMergeIllustrationsChanged/);
  assert.doesNotMatch(patched, /window\.addEventListener\("renovel:illustrations:changed",P\)/);
  assert.equal((patched.match(/window\.addEventListener\("renovel:illustrations:changed",onMergeIllustrationsChanged\)/g) || []).length, 1);
  assert.equal((patched.match(/window\.removeEventListener\("renovel:illustrations:changed",onMergeIllustrationsChanged\)/g) || []).length, 1);
  assert.match(bridge, /if \(value\.force === true\) exportStatisticsLoading\.delete\(projectId\)/);
  assert.match(bridge, /exportStatisticsLoading\.get\(projectId\) === pending/);
});

test('native and Web share coalesced, retryable statistics for untouched books', async () => {
  const previous = globalThis.window;
  try {
    for (const native of [false, true]) {
      globalThis.window = { location: { origin: 'https://fixture.test' }, ...(native ? { __TAURI_INTERNALS__: {} } : {}) };
      let calls = 0, fail = false;
      const bridge = createWorkbenchBridge({ authFetch: async () => Response.json({}), requestJson: async url => {
        if (url.endsWith('/workspace?view=index')) return { source: { id: 'source', revision: 1 }, split: { revision: 1 } };
        assert.ok(url.endsWith('/exports/statistics'));
        calls++;
        if (fail) throw new Error('统计暂时不可用');
        return { statistics: { rewritten: 0, original: 457, total: 457, originalCount: 1457514, outputCount: 1457514 } };
      } });
      const responses = await Promise.all([1, 2, 3].map(() => bridge.invoke('get_export_statistics', { projectId })));
      assert.equal(calls, 1);
      assert.ok(responses.every(r => r.success && r.data.total === 457 && r.data.outputCount > 0));
      fail = true;
      assert.equal((await bridge.invoke('get_export_statistics', { projectId })).success, false);
      fail = false;
      assert.equal((await bridge.invoke('get_export_statistics', { projectId })).data.original, 457);
      assert.equal(calls, 3, 'no permanent cache hides updated rewrites or a recovered request');
    }
  } finally { globalThis.window = previous; }
});

test('plain reader does not wait for image requests and image failure preserves text', async () => {
  const previous = globalThis.window;
  globalThis.window = { location: { origin: 'https://fixture.test' } };
  try {
    let imageCalls = 0;
    const bridge = createWorkbenchBridge({ authFetch: async () => Response.json({}), requestJson: async url => {
      if (url.includes('/illustrations/')) { imageCalls++; throw new Error('Bad gateway'); }
      return { title: '第一章', displayText: '完整原文', sourceType: 'original', wordCount: 4 };
    } });
    const text = await bridge.invoke('get_chapter_reader_content', { projectId, id: 'chapter-0', textOnly: true });
    assert.equal(text.data.content, '完整原文');
    assert.equal(imageCalls, 0);
    const images = await bridge.invoke('get_chapter_reader_illustrations', { projectId, id: 'chapter-0' });
    assert.equal(images.success, true);
    assert.match(images.data.illustrationWarning, /已保留正文/);
    const combined = await bridge.invoke('get_chapter_reader_content', { projectId, id: 'chapter-0' });
    assert.equal(combined.data.content, '完整原文');
    assert.match(combined.data.illustrationWarning, /已保留正文/);
  } finally { globalThis.window = previous; }
});
