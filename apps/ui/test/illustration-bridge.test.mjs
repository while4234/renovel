import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import { fileURLToPath } from "node:url";
const root = fileURLToPath(new URL("../../../", import.meta.url));
async function load(entry) {
  const result = await build({ absWorkingDir:root,entryPoints:[entry],bundle:true,write:false,format:"esm",platform:"node",target:"es2022" });
  return import(`data:text/javascript;base64,${Buffer.from(result.outputFiles[0].text).toString("base64")}`);
}
const bridge = await load("apps/ui/src/illustration-bridge.ts");
const reader = await load("apps/ui/src/illustration-reader.ts");

test("illustration bridge accepts only feature routes and rejects path escapes", () => {
  assert.equal(bridge.illustrationApiPath("/api/projects/aaa-bbb/illustrations?characterPage=2"),"/api/projects/aaa-bbb/illustrations?characterPage=2");
  assert.equal(bridge.illustrationApiPath("/api/illustration-jobs/delete"), "/api/illustration-jobs/delete");
  assert.equal(bridge.illustrationApiPath("/api/video-jobs?page=2"), "/api/video-jobs?page=2");
  assert.throws(() => bridge.illustrationApiPath("/api/video-jobs/delete"));
  assert.throws(() => bridge.illustrationApiPath("/api/illustration-capabilities/delete"));
  assert.throws(() => bridge.illustrationApiPath("/api/illustration-jobs/delete-extra"));
  for (const path of ["https://example.org/", "//example.org/", "/api/models", "/api/projects/aaa/illustrations/../../models", "/api/projects/aaa/illustrations/%2f..", "/api/projects/aaa/illustrations#models"]) assert.throws(() => bridge.illustrationApiPath(path));
});
test("reader preserves text-image-text order and escapes manuscript and captions", async () => {
  const html = await reader.illustrationReaderHtml([
    {type:"text",text:"A<script>alert(1)</script>\r\n第二行"},
    {type:"image",asset:{id:"one"},caption:'角色 <img onerror="bad">'},
    {type:"text",text:"B"},
  ],async id => `blob:local/${id}`);
  assert.ok(html.indexOf("第二行") < html.indexOf("<figure"));
  assert.ok(html.indexOf("</figure>") < html.lastIndexOf('>B</p>'));
  assert.ok(html.includes("&lt;script&gt;"));
  assert.ok(html.includes("&lt;img onerror=&quot;bad&quot;&gt;"));
  assert.ok(!html.includes("<script"));
});
test("reader refuses upstream image URLs, so saved illustrations work offline", async () => {
  await assert.rejects(reader.illustrationReaderHtml([{type:"image",asset:{id:"one"}}],async()=>"https://upstream.invalid/image.png"));
});
test("reader removal controls use exact project and placement IDs, never an asset delete", async () => {
  const projectId = "11111111-1111-4111-8111-111111111111";
  const placementId = "22222222-2222-4222-8222-222222222222";
  const block = { type: "image", asset: { id: "asset" }, placementId };
  const html = await reader.illustrationReaderHtml([block], async () => "blob:local/asset", projectId);
  assert.ok(html.includes(`data-project-id="${projectId}"`));
  assert.ok(html.includes(`data-placement-id="${placementId}"`));
  assert.ok(html.includes("图片仍保留在资产库中"));
  const invalid = await reader.illustrationReaderHtml([{ ...block, placementId: '\"><script>bad</script>' }], async () => "blob:local/asset", projectId);
  assert.ok(!invalid.includes("data-illustration-remove"));
});
