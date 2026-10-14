import test from "node:test";
import assert from "node:assert/strict";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { installReleaseNetworkSecurity } from "../../../scripts/android-network-security.mjs";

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
  assert.match(wrapper, /lib\/arm64-v8a\/librenovel_native\.so/);
  assert.match(wrapper, /uncompressedSize !== nativeSize/);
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

test("Android build wrapper replaces empty cross-compiler variables", async () => {
  const wrapper = await read("scripts/android-build.mjs");
  assert.match(wrapper, /if \(!env\.CC_aarch64_linux_android\)/);
  assert.match(wrapper, /if \(!env\.CXX_aarch64_linux_android\)/);
  assert.match(wrapper, /if \(!env\.AR_aarch64_linux_android\)/);
  assert.match(wrapper, /if \(!env\.CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER\)/);
});

test("Release restores its network policy on regenerated Android projects", async () => {
  const temporaryRoot = path.join(root, ".codex", "tmp");
  await mkdir(temporaryRoot, { recursive: true });
  const app = await mkdtemp(path.join(temporaryRoot, "android-network-test-"));
  try {
    const main = path.join(app, "src/main/AndroidManifest.xml");
    const debug = path.join(app, "src/debug/AndroidManifest.xml");
    await mkdir(path.dirname(main), { recursive: true });
    await mkdir(path.dirname(debug), { recursive: true });
    await writeFile(main, '<application android:usesCleartextTraffic="${usesCleartextTraffic}" />');
    await writeFile(debug, '<application android:usesCleartextTraffic="true" />');
    await installReleaseNetworkSecurity(app);
    const release = await readFile(path.join(app, "src/release/AndroidManifest.xml"), "utf8");
    const policy = await readFile(path.join(app, "src/release/res/xml/renovel_network_security_config.xml"), "utf8");
    assert.match(release, /android:networkSecurityConfig="@xml\/renovel_network_security_config"/);
    assert.match(policy, /<base-config cleartextTrafficPermitted="false"\s*\/>/);
    const exception = policy.match(/<domain-config cleartextTrafficPermitted="true">([\s\S]*?)<\/domain-config>/);
    assert.ok(exception);
    assert.deepEqual([...exception[1].matchAll(/<domain includeSubdomains="false">([^<]+)<\/domain>/g)].map((match) => match[1]), ["127.0.0.1", "localhost"]);
    assert.equal((policy.match(/cleartextTrafficPermitted="true"/g) ?? []).length, 1);
    await installReleaseNetworkSecurity(app);
    assert.equal(await readFile(path.join(app, "src/release/AndroidManifest.xml"), "utf8"), release);
    assert.equal(await readFile(path.join(app, "src/release/res/xml/renovel_network_security_config.xml"), "utf8"), policy);
    assert.equal(await readFile(debug, "utf8"), '<application android:usesCleartextTraffic="true" />');
    assert.equal(await readFile(main, "utf8"), '<application android:usesCleartextTraffic="${usesCleartextTraffic}" />');
  } finally {
    await rm(app, { recursive: true, force: true });
  }
});

test("Release build checks both the broad policy and loopback exception", async () => {
  const patcher = await read("scripts/patch-android-release.mjs");
  const wrapper = await read("scripts/android-build.mjs");
  assert.match(patcher, /cleartext disabled/);
  assert.match(patcher, /installReleaseNetworkSecurity/);
  assert.match(wrapper, /android:networkSecurityConfig="@xml\/renovel_network_security_config"/);
});
