import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");

let modulePromise;
async function loadProviderUrlModule() {
  modulePromise ??= (async () => {
    const bundled = await build({
      absWorkingDir: root,
      entryPoints: [path.join(root, "apps/ui/src/provider-url.ts")],
      bundle: true,
      format: "esm",
      platform: "node",
      target: "es2022",
      write: false,
    });
    const source = bundled.outputFiles[0]?.text;
    assert.ok(source, "esbuild must produce the provider URL module");
    return import(`data:text/javascript;base64,${Buffer.from(source).toString("base64")}`);
  })();
  return modulePromise;
}

test("provider URL normalization accepts Android LAN host input", async () => {
  const { normalizeProviderBaseUrl, isLocalHttpProviderUrl } = await loadProviderUrlModule();
  const baseUrl = normalizeProviderBaseUrl("192.168.1.6:8787/v1");
  assert.equal(baseUrl, "http://192.168.1.6:8787/v1");
  assert.equal(isLocalHttpProviderUrl(baseUrl), true);
});

test("provider URL normalization keeps remote HTTP fail-closed", async () => {
  const { normalizeProviderBaseUrl, isLocalHttpProviderUrl } = await loadProviderUrlModule();
  const baseUrl = normalizeProviderBaseUrl("api.example.test/v1");
  assert.equal(baseUrl, "https://api.example.test/v1");
  assert.equal(isLocalHttpProviderUrl("http://api.example.test/v1"), false);
});

test("provider URL normalization recognizes private and loopback HTTP addresses", async () => {
  const { isLocalHttpProviderUrl } = await loadProviderUrlModule();
  for (const baseUrl of [
    "http://127.0.0.1:8787/v1",
    "http://10.0.2.2:8787/v1",
    "http://172.20.0.4:8787/v1",
    "http://192.168.1.6:8787/v1",
    "http://[fd00::1]:8787/v1",
  ]) {
    assert.equal(isLocalHttpProviderUrl(baseUrl), true, baseUrl);
  }
});
