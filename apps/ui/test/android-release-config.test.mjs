import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../../..");
const read = (file) => readFile(path.join(root, file), "utf8");

test("Android build wrapper is project-local and uses the standard Tauri build", async () => {
  const wrapper = await read("scripts/android-build.mjs");
  assert.match(wrapper, /tauri.*android.*build/);
  assert.match(wrapper, /--apk/);
  assert.match(wrapper, /--split-per-abi/);
  assert.match(wrapper, /--target/);
  assert.match(wrapper, /RENOVEL_TOOLCHAINS/);
  assert.match(wrapper, /GRADLE_USER_HOME/);
  assert.match(wrapper, /checkSymlinkCapability/);
  assert.doesNotMatch(wrapper, /rustBuildArm64|assembleArm64.*-x/);
});

test("Android signer is fixed to the project-local legacy key by default", async () => {
  const wrapper = await read("scripts/android-build.mjs");
  const patcher = await read("scripts/patch-android-release.mjs");
  assert.match(wrapper, /android-user[\s\S]*debug\.keystore/);
  assert.match(wrapper, /renovel-debug\.keystore/);
  assert.match(wrapper, /RENOVEL_ANDROID_SIGNING_STORE/);
  assert.match(patcher, /RENOVEL_LOCAL_SIGNING_CONFIG/);
  assert.match(patcher, /signingConfigs\.getByName\("renovelLocal"\)/);
  assert.match(patcher, /renovel-debug\.keystore/);
});

test("Release keeps the generated cleartext policy", async () => {
  const patcher = await read("scripts/patch-android-release.mjs");
  assert.match(patcher, /cleartext disabled/);
  assert.match(patcher, /usesCleartextTraffic.*true/);
  assert.match(patcher, /replace\(/);
});
