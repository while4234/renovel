import assert from "node:assert/strict";
import { build } from "esbuild";
import { fileURLToPath } from "node:url";
import test from "node:test";

const compiled = await build({ entryPoints: [fileURLToPath(new URL("../src/illustrations/client.ts", import.meta.url))], bundle: true, format: "esm", platform: "node", packages: "external", write: false });
const { IllustrationClient } = await import(`data:text/javascript;base64,${Buffer.from(compiled.outputFiles[0].text).toString("base64")}`);
const input = (projectId = "project-a") => ({ projectId, purpose: "cover", targetId: null, mode: "text_to_image", styleId: "photorealistic", requestedSize: "1024x1536", userInstructions: "neutral cover", referenceAssetIds: [], participantCharacterIds: [], unknownStyleConfirmed: false, contextRevision: null });
function journal() {
  const values = new Map();
  return { values, getItem: key => values.get(key) ?? null, setItem: (key, value) => values.set(key, value), removeItem: key => values.delete(key) };
}

test("character batch options normalize native model DTO labels and mode bindings", async () => {
  const client = new IllustrationClient(async (_command, args) => {
    assert.match(args.path, /options\?purpose=character$/);
    return { success: true, data: { models: [{ id: "image", displayName: "原生模型名称", configJson: JSON.stringify({ generationModelId: "generation", editModelId: "edit" }) }] } };
  });
  const options = await client.characterBatchOptions("project");
  assert.equal(options.models[0].name, "原生模型名称");
  assert.equal(options.models[0].generationModelId, "generation");
  assert.equal(options.models[0].editModelId, "edit");
});

test("character batches retain lost acknowledgements across clients and separate intentional new versions", async () => {
  const store = journal(), requests = [], batches = new Map();
  const invoke = async (_command, args) => {
    requests.push(args.body);
    const id = args.body.requestId;
    if (!batches.has(id)) batches.set(id, { id: `batch-${batches.size + 1}` });
    if (requests.length === 1) throw new Error("batch acknowledgement lost");
    return { success: true, data: { batch: batches.get(id) } };
  };
  const input = { purpose: "character", requestId: crypto.randomUUID(), characterIds: ["role"], styleIds: ["photorealistic"], skipExistingPortraits: true, mode: "text_to_image" };
  await assert.rejects(new IllustrationClient(invoke, store).createCharacterBatch("project", input));
  const client = new IllustrationClient(invoke, store);
  const first = await client.createCharacterBatch("project", { ...input, requestId: crypto.randomUUID() });
  assert.equal(requests[0].requestId, requests[1].requestId);
  assert.equal(store.values.size, 0);
  const second = await client.createCharacterBatch("project", { ...input, requestId: crypto.randomUUID() });
  assert.notEqual(first.batch.id, second.batch.id);
  assert.equal(batches.size, 2);
});
function bridge({ loseFirstAcknowledgement = false } = {}) {
  const requests = [], jobs = new Map();
  const invoke = async (command, args) => {
    assert.equal(command, "illustration_request");
    assert.equal(args.method, "POST");
    const body = args.body;
    requests.push({ path: args.path, ...body });
    const key = `${body.projectId}/${body.requestId}`;
    if (!jobs.has(key)) jobs.set(key, { id: `job-${jobs.size + 1}`, status: "sent" });
    if (loseFirstAcknowledgement && requests.length === 1) throw new TypeError("acknowledgement lost after acceptance");
    return { success: true, data: { job: jobs.get(key) } };
  };
  return { invoke, requests, jobs };
}

test("an acknowledgement-loss retry reuses the accepted request and a later intentional generation is new", async () => {
  const fake = bridge({ loseFirstAcknowledgement: true });
  const store = journal();
  const client = new IllustrationClient(fake.invoke, store);
  await assert.rejects(client.generate(input(), "image-model", "private prompt", null), /acknowledgement lost/);
  assert.equal(store.values.size, 1);
  assert.ok([...store.values].every(([key, value]) => !`${key}${value}`.includes("private prompt")));
  const first = await client.generate(input(), "image-model", "private prompt", null);
  assert.equal(fake.jobs.size, 1);
  assert.equal(fake.requests[0].requestId, fake.requests[1].requestId);
  assert.equal(store.values.size, 0);
  const next = await client.generate(input(), "image-model", "private prompt", null);
  assert.notEqual(next.id, first.id);
  assert.notEqual(fake.requests[1].requestId, fake.requests[2].requestId);
});

test("a recreated client resumes an unconfirmed submission without persisting the prompt", async () => {
  const fake = bridge({ loseFirstAcknowledgement: true });
  const store = journal();
  await assert.rejects(new IllustrationClient(fake.invoke, store).generate(input(), "image-model", "private prompt", null));
  await new IllustrationClient(fake.invoke, store).generate({ ...input(), contextRevision: "updated-derived-context" }, "image-model", "private prompt", null);
  assert.equal(fake.jobs.size, 1);
  assert.equal(fake.requests[0].requestId, fake.requests[1].requestId);
});

test("concurrent duplicate submission clicks issue only one POST and freeze reference arrays", async () => {
  let finish;
  const requests = [];
  const client = new IllustrationClient(async (_command, args) => {
    requests.push(args.body);
    return new Promise(resolve => { finish = () => resolve({ success: true, data: { job: { id: "one-job", status: "queued" } } }); });
  }, null);
  const firstInput = input();
  firstInput.referenceAssetIds = ["reference-before-click"];
  const first = client.generate(firstInput, "image-model", "prompt", null);
  const duplicate = client.generate({ ...firstInput }, "image-model", "prompt", null);
  firstInput.referenceAssetIds.push("later-edit");
  assert.equal(requests.length, 1);
  assert.deepEqual(requests[0].referenceAssetIds, ["reference-before-click"]);
  finish();
  assert.equal((await first).id, (await duplicate).id);
});

test("pending identities are isolated by project and changed intent; explicit new attempts do not reuse them", async () => {
  const requests = [];
  const client = new IllustrationClient(async (_command, args) => { requests.push(args.body); throw new Error("unconfirmed transport"); }, null);
  await assert.rejects(client.generate(input(), "image-model", "prompt", null));
  await assert.rejects(client.generate(input("project-b"), "image-model", "prompt", null));
  await assert.rejects(client.generate(input(), "image-model", "changed prompt", null));
  await assert.rejects(client.generate(input(), "image-model", "prompt", null));
  assert.equal(requests[0].requestId, requests[3].requestId);
  assert.notEqual(requests[0].requestId, requests[1].requestId);
  assert.notEqual(requests[0].requestId, requests[2].requestId);
  await assert.rejects(client.generate(input(), "image-model", "prompt", null, { newAttempt: true }));
  assert.notEqual(requests[3].requestId, requests[4].requestId);
});

test("an incomplete acknowledgement retains the same request and restricted browser storage still permits recovery", async () => {
  const requests = [];
  const blockedStorage = { getItem() { throw new Error("blocked"); }, setItem() { throw new Error("blocked"); }, removeItem() { throw new Error("blocked"); } };
  const client = new IllustrationClient(async (_command, args) => {
    requests.push(args.body);
    return requests.length === 1 ? { success: true, data: {} } : { success: true, data: { job: { id: "restored", status: "unknown" } } };
  }, blockedStorage);
  await assert.rejects(client.generate(input(), "image-model", "prompt", null), /尚未确认/);
  assert.equal((await client.generate(input(), "image-model", "prompt", null)).status, "unknown");
  assert.equal(requests[0].requestId, requests[1].requestId);
});

test("a late acknowledgement for an older attempt cannot clear the newer unconfirmed identity", async () => {
  const waiting = [];
  const requests = [];
  const client = new IllustrationClient(async (_command, args) => {
    requests.push(args.body);
    return new Promise((resolve, reject) => { waiting.push({ resolve, reject }); });
  }, null);
  const original = client.generate(input(), "image-model", "prompt", null);
  const newer = client.generate(input(), "image-model", "prompt", null, { newAttempt: true });
  const newerFailed = assert.rejects(newer, /new response lost/);
  waiting[1].reject(new Error("new response lost"));
  await newerFailed;
  waiting[0].resolve({ success: true, data: { job: { id: "old-job", status: "sent" } } });
  await original;
  const replay = client.generate(input(), "image-model", "prompt", null);
  assert.equal(requests[1].requestId, requests[2].requestId);
  assert.notEqual(requests[0].requestId, requests[2].requestId);
  waiting[2].resolve({ success: true, data: { job: { id: "new-job", status: "sent" } } });
  assert.equal((await replay).id, "new-job");
});

test("a journal that refuses deletion does not permanently reuse a confirmed image job", async () => {
  const fake = bridge();
  const store = journal();
  store.removeItem = () => { throw new Error("delete blocked"); };
  const first = await new IllustrationClient(fake.invoke, store).generate(input(), "image-model", "prompt", null);
  const nextClient = new IllustrationClient(fake.invoke, store);
  const second = await nextClient.generate(input(), "image-model", "prompt", null);
  assert.notEqual(first.id, second.id);
  assert.ok([...store.values.values()].every(value => value.startsWith("acknowledged:")));
  store.setItem = () => { throw new Error("write blocked"); };
  await nextClient.generate(input(), "image-model", "prompt", null);
  await nextClient.generate(input(), "image-model", "prompt", null);
  assert.equal(fake.jobs.size, 4);
});

for (const outcome of ["acknowledged", "lost", "incomplete"]) test(`a ${outcome} acknowledgement reconciles the durable list once without resubmitting`, async t => {
  const originalWindow = Object.getOwnPropertyDescriptor(globalThis, "window");
  const events = new EventTarget();
  Object.defineProperty(globalThis, "window", { configurable: true, value: events });
  t.after(() => { if (originalWindow) Object.defineProperty(globalThis, "window", originalWindow); else delete globalThis.window; });
  const calls = [], observed = [];
  const durableJob = { id: "accepted-before-acknowledgement", status: "sent", createdAt: 1, request: input() };
  const client = new IllustrationClient(async (_command, args) => {
    calls.push(args);
    if (args.method === "GET") return { success: true, data: { jobs: [durableJob] } };
    assert.equal(args.method, "POST");
    if (outcome === "lost") throw new TypeError("response transport lost");
    return { success: true, data: outcome === "incomplete" ? {} : { job: durableJob } };
  }, null);
  let calibration;
  events.addEventListener("renovel:illustration-jobs:changed", event => {
    observed.push(event.detail);
    calibration = client.workspace(event.detail.projectId, 1, "");
  });
  const submission = client.generate(input(), "image-model", "prompt", null);
  if (outcome === "acknowledged") assert.equal((await submission).id, durableJob.id);
  else await assert.rejects(submission);
  assert.equal((await calibration).jobs[0].id, durableJob.id);
  assert.equal(observed.length, 1);
  assert.equal(observed[0].projectId, "project-a");
  assert.equal(observed[0].job?.id, outcome === "acknowledged" ? durableJob.id : undefined);
  assert.deepEqual(calls.map(call => call.method), ["POST", "GET"]);
});
