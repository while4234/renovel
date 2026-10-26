import assert from 'node:assert/strict';
import test from 'node:test';
import { fileURLToPath } from 'node:url';
import { build } from 'esbuild';

const root = fileURLToPath(new URL('../../..', import.meta.url));
async function load(file) {
  const bundle = await build({ absWorkingDir: root, entryPoints: [file], bundle: true, format: 'esm', platform: 'node', write: false });
  return import('data:text/javascript;base64,' + Buffer.from(bundle.outputFiles[0].text).toString('base64'));
}
const notices = await load('apps/ui/src/illustrations/background-job-dismissals.ts');
const state = await load('apps/ui/src/illustrations/background-job-state.ts');
const job = (id, status = 'succeeded', extra = {}) => ({ id, status, projectId: 'qa', projectName: '办公室插图验收', purpose: 'cover', targetId: null, assetId: status === 'succeeded' ? 'asset-' + id : null, error: null, createdAt: 1, updatedAt: 2, ...extra });
const batch = (id, status = 'completed', extra = {}) => ({ id, status, projectId: 'qa', projectName: '办公室插图验收', total: 2, succeeded: status === 'completed' ? 2 : 0, failed: status === 'completed_with_failures' ? 1 : 0, cancelled: status === 'cancelled' ? 1 : 0, cancelRequested: false, createdAt: 1, updatedAt: 2, ...extra });
const storage = () => { let value = null; return { getItem: () => value, setItem: (_key, next) => { value = next; } }; };

test('notice event identity includes status/revision/result/error but never persists error contents', () => {
  const original = job('one', 'unknown', { error: 'private provider detail' });
  const signature = notices.jobEventSignature(original);
  for (const patch of [{ status: 'succeeded' }, { updatedAt: 3 }, { assetId: 'new-asset' }, { error: 'different detail' }]) {
    assert.notEqual(notices.jobEventSignature({ ...original, ...patch }), signature);
  }
  assert.equal(notices.jobEventSignature({ ...original, projectName: '已重命名', createdAt: 99 }), signature);
  assert.doesNotMatch(signature, /private provider detail/);
  const local = storage();
  local.setItem(notices.JOB_DISMISSALS_STORAGE_KEY, JSON.stringify({version:1,events:[signature]}));
  assert.doesNotMatch(local.getItem(), /private provider detail/);
});

test('queued/sent/running are never hidden even if passed a matching dismissal signature', () => {
  for (const status of ['queued', 'sent', 'running']) {
    const current = job('active', status), signatures = new Set([notices.jobEventSignature(current)]);
    assert.equal(notices.canDismissJob(current), false);
    assert.equal(notices.isDismissedJob(current, signatures), false);
    assert.deepEqual(notices.matchingDismissalEvents([current], signatures, new Set()), []);
  }
  for (const status of ['succeeded', 'failed', 'cancelled', 'unknown', 'abandoned']) assert.equal(notices.canDismissJob(job('ended', status)), true);
});

test('unsuccessful-event clear includes exactly failed/cancelled/unknown/abandoned', () => {
  for (const status of ['queued', 'sent', 'running', 'succeeded']) assert.equal(notices.isUnsuccessfulJob(job('keep', status)), false);
  for (const status of ['failed', 'cancelled', 'unknown', 'abandoned']) assert.equal(notices.isUnsuccessfulJob(job('clear', status)), true);
});

test('batch notifications are dismissible only after completion and failed batches join failure cleanup', () => {
  for (const status of ['queued', 'running', 'cancelling']) assert.equal(notices.canDismissBatch(batch('active', status)), false);
  assert.equal(notices.canDismissBatch(batch('done', 'completed')), true);
  for (const status of ['completed_with_failures', 'cancelled']) assert.equal(notices.isUnsuccessfulBatch(batch('failed', status)), true);
  assert.equal(notices.isUnsuccessfulBatch(batch('done', 'completed')), false);
  const current = batch('done', 'completed_with_failures', { updatedAt: 11, failed: 2 });
  assert.equal(notices.batchEventSignature(current), `batch:${JSON.stringify(['done', 'completed_with_failures', 11, 0, 2, 0])}`);
  assert.deepEqual(notices.batchHistoryDeleteSelection(current), { projectId: 'qa', batchId: 'done', expectedStatus: 'completed_with_failures', expectedUpdatedAt: 11 });
});

test('confirmation freezes exact events and excludes later arrivals and same-id new results', () => {
  const one = job('one'), unknown = job('unknown', 'unknown');
  const frozen = new Set([one, unknown].map(notices.jobEventSignature));
  const latest = [one, job('unknown', 'succeeded', { updatedAt: 3 }), job('new-result'), job('active', 'running')];
  assert.deepEqual(notices.matchingDismissalEvents(latest, frozen, new Set()).map(item => item.id), ['one']);
  assert.deepEqual(notices.matchingDismissalEvents(latest, frozen, new Set([notices.jobEventSignature(one)])), []);
});

test('legacy retirement removes only the acknowledged snapshot and preserves a concurrent window entry', () => {
  const local = storage(), first = notices.jobEventSignature(job('one')), other = notices.jobEventSignature(job('other'));
  local.setItem(notices.JOB_DISMISSALS_STORAGE_KEY, JSON.stringify({version:1,events:[first,other]}));
  const saved = notices.retireLegacyDismissals(local, new Set([first]));
  assert.deepEqual(saved, new Set([other]));
  assert.deepEqual(notices.readJobDismissals(local), saved);
  const previous = new Set([first]);
  assert.throws(() => notices.retireLegacyDismissals({ getItem: () => null, setItem: () => { throw Error('quota'); } }, previous), /quota/);
  assert.deepEqual(previous, new Set([first]));
});

test('history deletion submits the frozen project/job/status/timestamp and no prompt or raw error', () => {
  assert.deepEqual(notices.historyDeleteSelection(job('one','unknown',{error:'provider private detail'})), {
    projectId:'qa',jobId:'one',expectedStatus:'unknown',expectedUpdatedAt:2,
  });
});

test('a history mutation invalidates an older in-flight overview before its snapshot can be delivered', async () => {
  const pending = [], received = [];
  const poller = new state.BackgroundJobPoller(() => new Promise(resolve => pending.push(resolve)), jobs => received.push(jobs), error => { throw error; }, {schedule:()=>1,clear:()=>{}});
  poller.start(); poller.invalidate();
  pending.shift()([job('removed')]);
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(received, []);
  pending.shift()([job('retained')]);
  await new Promise(resolve => setImmediate(resolve));
  assert.deepEqual(received.map(rows=>rows.map(row=>row.id)), [['retained']]);
  poller.stop();
});

test('reloaded cleared history is quiet but a newer result for the same job is unread and visible', () => {
  const unknown = job('one', 'unknown'), signature = notices.jobEventSignature(unknown), dismissed = new Set([signature]);
  let snapshot = state.updateBackgroundJobs(state.initialBackgroundJobs(), [unknown, job('old-history')], dismissed);
  assert.deepEqual(snapshot.unreadIds, []);
  assert.equal(notices.isDismissedJob(snapshot.jobs.find(item => item.id === 'one'), dismissed), true);
  const completed = job('one', 'succeeded', { updatedAt: 3 });
  snapshot = state.updateBackgroundJobs(snapshot, [completed, job('old-history')], dismissed);
  assert.deepEqual(snapshot.unreadIds, ['one']);
  assert.equal(notices.isDismissedJob(completed, dismissed), false);
  const reopenedAfterCompletion = state.updateBackgroundJobs(state.initialBackgroundJobs(), [completed, job('old-history')], dismissed);
  assert.deepEqual(reopenedAfterCompletion.unreadIds, ['one']);
  assert.deepEqual(state.updateBackgroundJobs({ ...snapshot, unreadIds: [] }, snapshot.jobs, dismissed).unreadIds, []);
});

test('ordinary notifications stay in execution order even when a newer job is active', () => {
  const rows = [job('old', 'succeeded', { createdAt: 10, updatedAt: 10 }), job('new-active', 'running', { createdAt: 20, updatedAt: 20 }), job('middle', 'failed', { createdAt: 15, updatedAt: 15 })];
  assert.deepEqual(state.updateBackgroundJobs(state.initialBackgroundJobs(), rows).jobs.map(item => item.id), ['new-active', 'middle', 'old']);
});

test('batch and ordinary notifications share one chronological timeline and page boundary', () => {
  const jobs = [job('new-single', 'running', { createdAt: 40 }), job('old-active', 'running', { createdAt: 10 })];
  const batches = [batch('old-batch', 'completed', { createdAt: 20 }), batch('new-batch', 'running', { createdAt: 30 })];
  const events = state.orderBackgroundEvents(jobs, batches);
  assert.deepEqual(events.map(event => [event.kind, event.value.id]), [
    ['job', 'new-single'], ['batch', 'new-batch'], ['batch', 'old-batch'], ['job', 'old-active'],
  ]);
  assert.deepEqual(events.slice(0, 2).map(event => event.value.id), ['new-single', 'new-batch']);
  assert.deepEqual(jobs.map(item => item.id), ['new-single', 'old-active']);
  assert.deepEqual(batches.map(item => item.id), ['old-batch', 'new-batch']);
});

test('same-status result revisions and error changes are new events and clearing removes their unread badge', () => {
  const old = job('one', 'failed', { error: 'original failure' });
  const dismissed = new Set([notices.jobEventSignature(old)]);
  const baseline = state.updateBackgroundJobs(state.initialBackgroundJobs(), [old], dismissed);
  const current = { ...old, error: 'new failure' };
  const next = state.updateBackgroundJobs(baseline, [current], dismissed);
  assert.deepEqual(next.unreadIds, ['one']);
  dismissed.add(notices.jobEventSignature(current));
  assert.deepEqual(state.updateBackgroundJobs(next, [current], dismissed).unreadIds, []);
});

test('corrupt or unsupported local data is rejected rather than silently hiding notifications', () => {
  for (const raw of ['not-json', 'null', '{"version":2,"events":[]}', '{"version":1,"events":["bad"]}', JSON.stringify({ version: 1, events: [notices.jobEventSignature(job('running', 'running'))] })]) {
    assert.throws(() => notices.readJobDismissals({ getItem: () => raw, setItem: () => {} }));
  }
});
