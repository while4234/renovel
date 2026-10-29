import { readFileSync, writeFileSync, mkdirSync, copyFileSync, readdirSync } from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { androidSigner, applicationId, androidVersionCode, digest, manifests, sourceDigest, verifyUpdaterSignature } from "./update-release-lib.mjs";
import { apkNativeLibrary, verifyNativeVoice } from "./listening-package.mjs";
import { promoVideoArgument, verifyPromoVideo } from "./release-promo.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const config = JSON.parse(readFileSync(path.join(root, "apps/native/src-tauri/tauri.conf.json"), "utf8"));
const version = config.version;
const notesFile = process.argv[2];
if (!notesFile) throw new Error("Usage: npm run release:package -- <release-notes.md> [--promo-video <mp4>]");
const promoFile = promoVideoArgument(process.argv.slice(3));
const promoBytes = promoFile ? verifyPromoVideo(promoFile) : null;
const notes = readFileSync(path.resolve(root, notesFile), "utf8").trim();
if (!notes || notes.length > 16000) throw new Error("Release notes must contain 1–16000 characters");
if (JSON.parse(readFileSync(path.join(root, "package.json"), "utf8")).version !== version) throw new Error("Package versions disagree");
const windowsName = `Renovel_${version}_x64-setup.exe`;
const windowsPath = path.join(root, "target/release/bundle/nsis", windowsName);
const apkPath = path.join(root, "apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk");
const windows = readFileSync(windowsPath), android = readFileSync(apkPath);
const signature = readFileSync(windowsPath + ".sig", "utf8").trim();
verifyUpdaterSignature(windows, signature, config.plugins.updater.pubkey, version);
const androidNative = apkNativeLibrary(android);
verifyNativeVoice(root, androidNative, "lite");
const native = readFileSync(path.join(root, "target/release/renovel-native.exe"));
verifyNativeVoice(root, native, "lite");
for (const binary of [native, androidNative]) {
  if (["RENOVEL_UPDATE_TEST_BUILD", "RENOVEL_EMULATOR_UI_ONLY"].some(marker => binary.includes(Buffer.from(marker)))) throw new Error("Acceptance/test-source builds cannot be published");
}
const sdk = process.env.ANDROID_HOME || path.join(root, ".codex/toolchains/android-sdk");
const buildTools = readdirSync(path.join(sdk, "build-tools")).sort((a,b) => b.localeCompare(a, undefined, { numeric: true }))[0];
const tools = path.join(sdk, "build-tools", buildTools);
const signer = path.join(tools, process.platform === "win32" ? "apksigner.bat" : "apksigner");
const signing = execFileSync(signer, ["verify", "--print-certs", apkPath], { encoding: "utf8", shell: process.platform === "win32" });
if (!signing.toLowerCase().includes(`certificate sha-256 digest: ${androidSigner}`)) throw new Error("APK signer differs from the installed distribution identity");
const badging = execFileSync(path.join(tools, process.platform === "win32" ? "aapt.exe" : "aapt"), ["dump", "badging", apkPath], { encoding: "utf8" });
if (!badging.includes(`name='${applicationId}'`) || !badging.includes(`versionCode='${androidVersionCode(version)}'`) || !badging.includes(`versionName='${version}'`)) throw new Error("APK package/version mismatch");
const output = path.join(root, "artifacts/private/updates", version); mkdirSync(output, { recursive: true });
const androidName = `Renovel_${version}_arm64.apk`;
copyFileSync(windowsPath, path.join(output, windowsName));
copyFileSync(windowsPath + ".sig", path.join(output, windowsName + ".sig"));
copyFileSync(apkPath, path.join(output, androidName));
const generated = manifests({ version, notes, publishedAt: new Date().toISOString(), windows: { name: windowsName, size: windows.length, sha256: digest(windows), signature }, android: { name: androidName, size: android.length, sha256: digest(android) } });
for (const [name, value] of [["latest.json", generated.windows], ["android-latest.json", generated.android]]) writeFileSync(path.join(output, name), JSON.stringify(value, null, 2) + "\n");
writeFileSync(path.join(output, "THIRD_PARTY_NOTICES.txt"), [
  readFileSync(path.join(root, "docs/release/update-notices.txt"), "utf8"),
  readFileSync(path.join(root, "apps/ui/public/licenses/listening.txt"), "utf8"),
].join("\n\n"));
writeFileSync(path.join(output, "RELEASE_NOTES.md"), notes + "\n");
const names = [windowsName, windowsName + ".sig", androidName, "latest.json", "android-latest.json", "THIRD_PARTY_NOTICES.txt", "RELEASE_NOTES.md"];
if (promoBytes) {
  const name = `Renovel_${version}_intro_zh-CN.mp4`;
  writeFileSync(path.join(output, name), promoBytes);
  names.push(name);
}
const files = names.map(name => ({ name, sha256: digest(readFileSync(path.join(output, name))) }));
writeFileSync(path.join(output, "SHA256SUMS.txt"), files.map(f => `${f.sha256}  ${f.name}`).join("\n") + "\n");
files.push({ name: "SHA256SUMS.txt", sha256: digest(readFileSync(path.join(output, "SHA256SUMS.txt"))) });
writeFileSync(path.join(output, "local-receipt.json"), JSON.stringify({ version, sourceDigest: sourceDigest(root), files, windowsSha256: digest(windows), androidSha256: digest(android) }, null, 2) + "\n");
console.log(`Verified release package: ${output}`);
