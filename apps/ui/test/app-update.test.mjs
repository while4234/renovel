import test from "node:test";
import assert from "node:assert/strict";
import { generateKeyPairSync, createHash, sign } from "node:crypto";
import { androidVersionCode, manifests, verifyUpdaterSignature, draftReleaseId, publicationCiState, windowsUpgradeAccepted, androidAcceptanceSkipped } from "../../../scripts/update-release-lib.mjs";
import { verifyNativeVoice } from "../../../scripts/listening-package.mjs";
import { giteeAssetUrl, assertGiteeReleaseOrder } from "../../../scripts/update-release-gitee.mjs";

function signed(bytes, version) {
  const { privateKey, publicKey } = generateKeyPairSync("ed25519");
  const keyId = Buffer.alloc(8, 7);
  const rawKey = publicKey.export({ type: "spki", format: "der" }).subarray(-32);
  const signature = sign(null, createHash("blake2b512").update(bytes).digest(), privateKey);
  const comment = `timestamp:1\tfile:app.exe\tversion:${version}`;
  const encodedKey = Buffer.from(`untrusted comment: test\n${Buffer.concat([Buffer.from("Ed"), keyId, rawKey]).toString("base64")}\n`).toString("base64");
  const encodedSignature = Buffer.from(`untrusted comment: test\n${Buffer.concat([Buffer.from("ED"), keyId, signature]).toString("base64")}\ntrusted comment: ${comment}\n${sign(null, Buffer.concat([signature, Buffer.from(comment)]), privateKey).toString("base64")}\n`).toString("base64");
  return { publicKey: encodedKey, signature: encodedSignature };
}

test("publication can explicitly defer pending CI while retaining strict default checks", () => {
  const input = { runs: [{ headSha: "current", status: "in_progress", conclusion: "" }], head: "current", checkCi: "passed" };
  assert.throws(() => publicationCiState(input), /must pass remote CI/);
  assert.equal(publicationCiState({ ...input, allowPending: true }), "pending");
  assert.equal(publicationCiState({ ...input, runs: [], checkCi: "pending", allowPending: true }), "pending");
});

test("publication deferral never accepts a known failed local or exact-commit CI result", () => {
  const input = { runs: [], head: "current", checkCi: "passed", allowPending: true };
  for (const checkCi of ["failed", "blocked", undefined]) assert.throws(() => publicationCiState({ ...input, checkCi }), /Local CI/);
  for (const conclusion of ["failure", "cancelled", "timed_out"]) assert.throws(() => publicationCiState({ ...input, runs: [{ headSha: "current", status: "completed", conclusion }] }), /failed remote CI/);
});

test("publication requires CI success for the exact commit and records deferred local checks truthfully", () => {
  const run = { headSha: "current", status: "completed", conclusion: "success" };
  const input = { runs: [run], head: "current", checkCi: "passed" };
  assert.equal(publicationCiState(input), "passed");
  assert.throws(() => publicationCiState({ ...input, head: "another" }), /must pass remote CI/);
  assert.equal(publicationCiState({ ...input, checkCi: "pending", allowPending: true }), "pending");
});

test("Windows upgrade acceptance can be skipped only by an explicit user-authorized release flag", () => {
  assert.equal(windowsUpgradeAccepted({ windowsUpgrade: "passed" }), true);
  const skipped = {
    windowsUpgrade: "not_run",
    windowsUpgradeSkipReason: "user_requested_no_installer_install",
  };
  assert.equal(windowsUpgradeAccepted(skipped), false);
  assert.equal(windowsUpgradeAccepted({ ...skipped, windowsUpgradeSkipReason: "unspecified" }, { allowUserAuthorizedSkip: true }), false);
  assert.equal(windowsUpgradeAccepted({ ...skipped, windowsUpgrade: "passed" }, { allowUserAuthorizedSkip: true }), true);
  assert.equal(windowsUpgradeAccepted(skipped, { allowUserAuthorizedSkip: true }), true);
});

test("Android acceptance can be skipped only when the user confirms desktop testing is sufficient", () => {
  const skipped = {
    androidNative: "not_run",
    androidAcceptanceSkipReason: "user_confirmed_desktop_test_sufficient",
  };
  assert.equal(androidAcceptanceSkipped(skipped), false);
  assert.equal(androidAcceptanceSkipped({ ...skipped, androidAcceptanceSkipReason: "unspecified" }, { allowUserAuthorizedSkip: true }), false);
  assert.equal(androidAcceptanceSkipped({ ...skipped, androidNative: "passed" }, { allowUserAuthorizedSkip: true }), false);
  assert.equal(androidAcceptanceSkipped(skipped, { allowUserAuthorizedSkip: true }), true);
});

test("release versions are stable, bounded and ordered numerically", () => {
  assert.equal(androidVersionCode("0.2.0"), 2000);
  assert.ok(androidVersionCode("0.10.0") > androidVersionCode("0.9.99"));
  for (const version of ["0.2", "0.2.0-beta.1", "0.1000.0", "01.2.0", "9999.0.0"]) assert.throws(() => androidVersionCode(version));
});

test("speech-disabled emulator artifacts are rejected by production release checks", () => {
  assert.throws(() => verifyNativeVoice(".", Buffer.from("RENOVEL_EMULATOR_UI_ONLY RENOVEL_LISTENING_PACKAGE_LITE_V1"), "lite"), /acceptance builds/);
});

test("publication locates an authenticated draft by ID before its tag is public", () => {
  assert.equal(draftReleaseId([{ id: 42, draft: true, tag_name: "v0.2.0" }], "v0.2.0"), 42);
  for (const releases of [[], [{ id: 42, draft: true, tag_name: "v0.1.0" }], [{ id: 42, draft: false, tag_name: "v0.2.0" }], [{ id: "42", draft: true, tag_name: "v0.2.0" }]]) {
    assert.throws(() => draftReleaseId(releases, "v0.2.0"), /draft release/);
  }
});

test("both update manifests describe the same immutable release", () => {
  const artifact = { name: "app.exe", size: 100, sha256: "a".repeat(64), signature: "signature" };
  const value = manifests({ version: "0.2.0", notes: "改进", publishedAt: "2026-10-28T00:00:00Z", windows: artifact, android: { ...artifact, name: "app.apk" } });
  assert.equal(value.windows.version, value.android.version);
  assert.equal(value.android.versionCode, 2000);
  assert.equal(value.android.appId, "com.while4234.renovel");
  assert.match(value.windows.platforms["windows-x86_64"].url, /\/releases\/download\/v0\.2\.0\/app\.exe$/);
  assert.equal(value.windows.platforms["windows-x86_64"].mirrors.gitee, giteeAssetUrl("0.2.0", "app.exe"));
  assert.equal(value.android.mirrors.gitee, giteeAssetUrl("0.2.0", "app.apk"));
  assert.throws(() => manifests({ version: "0.2.0", windows: { ...artifact, signature: "" }, android: artifact }));
});

test("Gitee publishing refuses downgrades and unsafe asset names", () => {
  assert.doesNotThrow(() => assertGiteeReleaseOrder([{tag_name:"v0.3.0",prerelease:true},{tag_name:"v0.2.0",prerelease:false}], "0.2.0"));
  assert.throws(() => assertGiteeReleaseOrder([{tag_name:"v0.10.0",prerelease:false}], "0.9.0"), /newer stable/);
  for (const name of ["../secret", "app.exe?token=x", "https://evil.example/app.exe"]) assert.throws(() => giteeAssetUrl("0.2.0", name));
});

test("release verification rejects tampering, wrong key and version substitution", () => {
  const bytes = Buffer.from("neutral installer fixture");
  const fixture = signed(bytes, "0.2.0");
  assert.doesNotThrow(() => verifyUpdaterSignature(bytes, fixture.signature, fixture.publicKey, "0.2.0"));
  assert.throws(() => verifyUpdaterSignature(Buffer.from("corrupt"), fixture.signature, fixture.publicKey, "0.2.0"));
  assert.throws(() => verifyUpdaterSignature(bytes, fixture.signature, fixture.publicKey, "0.3.0"));
  assert.throws(() => verifyUpdaterSignature(bytes, fixture.signature, signed(bytes, "0.2.0").publicKey, "0.2.0"));
});
