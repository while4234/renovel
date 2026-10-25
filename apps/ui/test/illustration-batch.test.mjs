import test from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { build } from "esbuild";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
async function load(file) {
  const result = await build({ absWorkingDir: root, entryPoints: [file], bundle: true, format: "esm", platform: "node", packages: "external", write: false });
  return import(`data:text/javascript;base64,${Buffer.from(result.outputFiles[0].text).toString("base64")}`);
}

const { IllustrationClient } = await load("apps/ui/src/illustrations/client.ts");

test("batch client uses the durable project batch endpoints and preserves frozen settings", async () => {
  const calls = [];
  const client = new IllustrationClient(async (command, args) => {
    calls.push({ command, args });
    if (args.method === "POST") return { batch: { id: "batch-1", status: "queued", scenes: [] } };
    return { scenes: [], characters: [], models: [], defaults: { mode: "text_to_image" }, batches: [] };
  }, null);
  const options = await client.batchOptions("project-1");
  assert.deepEqual(options.defaults, { mode: "text_to_image" });
  const batch = await client.createBatch("project-1", {
    sceneIds: ["scene-1"], mode: "image_to_image", styleId: null,
    promptModelId: "prompt-1", promptTemplateId: "template-1", imageModelId: "image-1",
    requestedSize: "1024x1536", resolution: "high", concurrency: 2,
    promptMaxAttempts: 2, imageMaxAttempts: 2, participantsByScene: { "scene-1": ["character-1"] },
  });
  assert.equal(batch.id, "batch-1");
  assert.equal(calls[0].args.path, "/api/projects/project-1/illustration-batches/options");
  assert.equal(calls[1].args.path, "/api/projects/project-1/illustration-batches");
  assert.deepEqual(calls[1].args.body.participantsByScene, { "scene-1": ["character-1"] });
});
