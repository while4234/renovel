import assert from "node:assert/strict";
import { build } from "esbuild";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
import test from "node:test";

// Run with a local Playwright installation; this opens an isolated headless page, never a native app or user profile.
const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || "playwright")); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }
const root = fileURLToPath(new URL("../../..", import.meta.url));
const fixture = `
import React from "react";
import { createRoot } from "react-dom/client";
import { IllustrationClient } from "./apps/ui/src/illustrations/client";
import { IllustrationWorkspace } from "./apps/ui/src/illustrations/workspace";
const calls = [], jobs = [], acknowledgements = [], listReads = [];
let holdLists = false;
const character = id => ({ id, name:id === "character-a" ? "角色甲" : "角色乙", aliases:[], description:"测试角色", appearanceChapters:1, summarizedChapters:1, appearanceProbability:1, firstChapterOrder:1, revision:1 });
const workspace = projectId => ({ projectName:projectId, characters:{items:[character("character-a"),character("character-b")],page:1,pageSize:5,total:2,totalPages:1,summarizedChapters:1}, characterIndex:[], scenes:[], assets:[], placements:[], cover:null, models:[{id:"image-model",name:"测试图像模型",generationModelId:"fake-generation",editModelId:"fake-edit"}], jobs:jobs.filter(job=>job.request.projectId===projectId) });
const client = new IllustrationClient(async (command, args) => {
  calls.push({command,...args});
  if(command === "get_global_defaults") return {success:true,data:{defaults:{imageModelId:"image-model"}}};
  if(command !== "illustration_request") throw Error("Unexpected command " + command);
  if(args.method === "GET" && args.path.startsWith("/api/illustration-capabilities")) return {success:true,data:{sizes:[{size:"1024x1536",ratio:"2:3"}],modes:["text_to_image","image_to_image"]}};
  const path = args.path.match(/^\\/api\\/projects\\/([^/]+)\\/illustrations(.*)$/);
  if(!path) throw Error("Unexpected path " + args.path);
  if(args.method === "GET" && path[2].startsWith("?")) {
    const read = () => ({success:true,data:structuredClone(workspace(path[1]))});
    return holdLists ? new Promise(resolve=>listReads.push(()=>resolve(read()))) : read();
  }
  if(args.method === "GET" && path[2].startsWith("/jobs/")) return {success:true,data:{job:jobs.find(job=>job.id===path[2].slice(6))}};
  if(args.method === "POST" && path[2] === "/jobs") {
    const existing = jobs.find(job=>job.request.requestId===args.body.requestId && job.request.projectId===path[1]);
    const job = existing || {id:"job-"+(jobs.length+1),status:"sent",createdAt:1,request:structuredClone(args.body)};
    if(!existing) jobs.push(job);
    return new Promise((resolve,reject)=>acknowledgements.push({resolve:()=>resolve({success:true,data:{job:structuredClone(job)}}),reject:()=>reject(Error("acknowledgement lost after acceptance"))}));
  }
  throw Error("Unexpected request " + args.method + " " + args.path);
}, null);
let reactRoot;
function mount(projectId="project-a") { reactRoot?.unmount(); reactRoot=createRoot(document.getElementById("app")); reactRoot.render(<IllustrationWorkspace projectId={projectId} coverOnly={false} client={client}/>); }
Object.assign(window,{fixture:{calls,jobs,acknowledgements,listReads,mount,holdLists:()=>{holdLists=true},releaseLists:()=>{holdLists=false;listReads.splice(0).forEach(resolve=>resolve())}}});
mount();
`;
const bundle = chromium ? await build({ absWorkingDir: root, stdin: { contents: fixture, loader: "tsx", resolveDir: root }, bundle: true, platform: "browser", format: "iife", write: false, define: { "process.env.NODE_ENV": '"production"' } }) : null;

async function pageFixture(t) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage();
  const errors = [];
  page.on("pageerror", error => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, []));
  await page.route("**/*", route => route.fulfill({ contentType: "text/html", body: '<!doctype html><html><body><div id="app"></div></body></html>' }));
  await page.goto("http://127.0.0.1:41739/isolated-image-submission");
  await page.addScriptTag({ content: bundle.outputFiles[0].text });
  await page.locator(".ri-character.ri-selected").filter({ hasText: "角色甲" }).waitFor();
  await page.getByLabel("可编辑的生成提示词").fill("Neutral portrait regression fixture");
  await page.getByRole("button", { name: "生成角色立绘", exact: true }).click();
  await page.waitForFunction(() => window.fixture.acknowledgements.length === 1);
  return page;
}

for (const outcome of ["acknowledged", "lost"]) test(`switching away before a ${outcome} acknowledgement keeps the returning target blocked without another POST`, { skip: !chromium && "Set RENOVEL_PLAYWRIGHT_MODULE to run the real React lifecycle regression" }, async t => {
  const page = await pageFixture(t);
  await page.locator(".ri-character").filter({ hasText: "角色乙" }).click();
  await page.getByRole("heading", { name: "角色乙", exact: true }).waitFor();
  const readsBeforeAck = await page.evaluate(() => window.fixture.calls.filter(call => call.method === "GET" && call.path?.includes("/illustrations?")).length);
  if (outcome === "acknowledged") await page.evaluate(() => window.fixture.holdLists());
  await page.evaluate(outcome => window.fixture.acknowledgements[0][outcome === "lost" ? "reject" : "resolve"](), outcome);
  await page.waitForFunction(previous => window.fixture.calls.filter(call => call.method === "GET" && call.path?.includes("/illustrations?")).length > previous, readsBeforeAck);
  await page.locator(".ri-character").filter({ hasText: "角色甲" }).click();
  await page.locator('[aria-label="当前对象生成任务"] [data-job-status="sent"]').waitFor();
  const generate = page.locator(".ri-generate-footer button");
  assert.equal(await generate.isDisabled(), true);
  // Even a programmatic native click on the disabled button must not dispatch another paid request.
  await generate.evaluate(button => button.click());
  assert.equal(await page.evaluate(() => window.fixture.calls.filter(call => call.method === "POST").length), 1);
  assert.equal(await page.evaluate(() => window.fixture.jobs.length), 1);
  await page.evaluate(() => window.fixture.releaseLists());
});

test("an acknowledgement from an unmounted project neither refreshes nor contaminates another project", { skip: !chromium && "Set RENOVEL_PLAYWRIGHT_MODULE to run the real React lifecycle regression" }, async t => {
  const page = await pageFixture(t);
  await page.evaluate(() => window.fixture.mount("project-b"));
  await page.locator(".ri-workspace-heading .ri-eyebrow").filter({ hasText: "project-b" }).waitFor();
  const otherReads = await page.evaluate(() => window.fixture.calls.filter(call => call.method === "GET" && call.path?.includes("/project-b/illustrations?")).length);
  await page.evaluate(() => window.fixture.acknowledgements[0].resolve());
  await page.evaluate(() => new Promise(resolve => setTimeout(resolve, 0)));
  assert.equal(await page.locator('[aria-label="当前对象生成任务"]').count(), 0);
  assert.equal(await page.evaluate(() => window.fixture.calls.filter(call => call.method === "GET" && call.path?.includes("/project-b/illustrations?")).length), otherReads);
  await page.evaluate(() => window.fixture.mount("project-a"));
  await page.locator('[aria-label="当前对象生成任务"] [data-job-status="sent"]').waitFor();
  assert.equal(await page.locator(".ri-generate-footer button").isDisabled(), true);
  assert.equal(await page.evaluate(() => window.fixture.calls.filter(call => call.method === "POST").length), 1);
});
