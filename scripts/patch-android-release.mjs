import { access, copyFile, cp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { installReleaseNetworkSecurity } from "./android-network-security.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const gradlePath = path.join(
  root,
  "apps",
  "native",
  "src-tauri",
  "gen",
  "android",
  "app",
  "build.gradle.kts",
);
const signerSource = path.join(root, ".codex", "toolchains", "android-user", "debug.keystore");
const signerTarget = path.join(root, ".codex", "toolchains", "renovel-debug.keystore");

const uiDist = path.join(root, "apps", "ui", "dist");
const androidAssets = path.join(root, "apps", "native", "src-tauri", "gen", "android", "app", "src", "main", "assets");

async function syncUiAssets() {
  if (!await access(uiDist).then(() => true, () => false)) return;
  await mkdir(androidAssets, { recursive: true });
  // Tauri Android init copies the UI once. Subsequent builds reuse the
  // generated project, so explicitly refresh the UI-owned entries on
  // every build; otherwise the APK can silently embed an older workbench.
  // Public runtime notices must be packaged on upgrades as well as fresh init.
  for (const entry of ["index.html", "assets", "workbench", "licenses"]) {
    const source = path.join(uiDist, entry);
    const target = path.join(androidAssets, entry);
    await rm(target, { recursive: true, force: true });
    await cp(source, target, { recursive: true, force: true });
  }
}

// Keep direct `tauri android build` invocations usable as well as the wrapper.
// The source key is an existing local test signer; never create or rotate it.
if (!process.env.RENOVEL_ANDROID_SIGNING_STORE) {
  await mkdir(path.dirname(signerTarget), { recursive: true });
  const targetExists = await access(signerTarget).then(() => true, () => false);
  if (!targetExists && await access(signerSource).then(() => true, () => false)) {
    await copyFile(signerSource, signerTarget);
  }
}

const source = await readFile(gradlePath, "utf8").then((value) => value.replace(/^\uFEFF/u, "")).catch((error) => {
  if (error?.code === "ENOENT") return null;
  throw error;
});

if (source === null) process.exit(0);

const releaseStart = source.indexOf('getByName("release")');
const compileOptionsStart = source.indexOf("    compileOptions", releaseStart);
if (releaseStart < 0 || compileOptionsStart <= releaseStart) {
  throw new Error("generated Android Gradle file has an unexpected buildTypes layout");
}

// Keep app-wide cleartext disabled. The Release resource overlay explicitly
// permits the loopback Rust API on Android 7–16 as well as Android 17+.
const releaseBlock = source.slice(releaseStart, compileOptionsStart)
  .replace(/\r?\n\s*\/\/ The native Rust API[\s\S]*?manifestPlaceholders\["usesCleartextTraffic"\] = "true"\s*/u, "\n")
  .replace(/\r?\n\s*\/\/ The Rust API[^\r\n]*\r?\n\s*\/\/ Release must[^\r\n]*/u, "\n")
  .replace(/\r?\n\s*manifestPlaceholders\["usesCleartextTraffic"\] = "true"\s*/u, "\n");

let patched = source.slice(0, releaseStart) + releaseBlock + source.slice(compileOptionsStart);

const signingMarker = "// RENOVEL_LOCAL_SIGNING_BEGIN";
const signingPrelude = `${signingMarker}
val renovelSigningStore = file(System.getenv("RENOVEL_ANDROID_SIGNING_STORE")
    ?: "../../../../../../.codex/toolchains/renovel-debug.keystore")
val renovelSigningPassword = System.getenv("RENOVEL_ANDROID_SIGNING_STORE_PASSWORD")
    ?: "android"
val renovelSigningAlias = System.getenv("RENOVEL_ANDROID_SIGNING_KEY_ALIAS")
    ?: "androiddebugkey"
val renovelSigningKeyPassword = System.getenv("RENOVEL_ANDROID_SIGNING_KEY_PASSWORD")
    ?: "android"
// RENOVEL_LOCAL_SIGNING_END

`;
if (!patched.includes(signingMarker)) {
  const importBoundary = patched.match(/\r?\n\r?\n/u);
  if (!importBoundary || importBoundary.index === undefined) throw new Error("generated Android Gradle imports are missing");
  const importEnd = importBoundary.index + importBoundary[0].length;
  patched = patched.slice(0, importEnd) + signingPrelude + patched.slice(importEnd);
} else {
  const preludeStart = patched.indexOf(signingMarker);
  const preludeEndMarker = "// RENOVEL_LOCAL_SIGNING_END";
  const preludeEnd = patched.indexOf(preludeEndMarker, preludeStart);
  if (preludeStart < 0 || preludeEnd < preludeStart) throw new Error("local signing prelude is incomplete");
  const end = preludeEnd + preludeEndMarker.length;
  patched = patched.slice(0, preludeStart) + signingPrelude.trimEnd() + patched.slice(end);
}

const androidOpen = patched.indexOf("android {");
if (androidOpen < 0) throw new Error("generated Android Gradle android block is missing");
const signingConfigMarker = "// RENOVEL_LOCAL_SIGNING_CONFIG";
if (!patched.includes(signingConfigMarker)) {
  const signingConfig = `${signingConfigMarker}
    signingConfigs {
        create("renovelLocal") {
            storeFile = renovelSigningStore
            storePassword = renovelSigningPassword
            keyAlias = renovelSigningAlias
            keyPassword = renovelSigningKeyPassword
        }
    }
`;
  patched = patched.slice(0, androidOpen + "android {".length) + "\n" + signingConfig + patched.slice(androidOpen + "android {".length);
}

// Both variants must use the same project-local signer. This preserves the
// app-private database across an internal Debug -> Release upgrade while the
// production keystore remains independently configurable through env vars.
const localSigning = 'signingConfig = signingConfigs.getByName("renovelLocal")';
const debugBlockStart = patched.indexOf('getByName("debug")');
const releaseBlockStart = patched.indexOf('getByName("release")', debugBlockStart);
const compileStart = patched.indexOf("    compileOptions", releaseBlockStart);
if (debugBlockStart < 0 || releaseBlockStart < 0 || compileStart <= releaseBlockStart) {
  throw new Error("generated Android Gradle build type blocks are missing");
}
const normalizeBuildType = (block) => {
  const withoutSigning = block.replace(/\r?\n\s*signingConfig = signingConfigs\.getByName\("(?:debug|renovelLocal)"\)\s*/gu, "\n");
  return withoutSigning.replace(/\{/u, `{\n            ${localSigning}`);
};
const debugBlock = normalizeBuildType(patched.slice(debugBlockStart, releaseBlockStart));
const releaseBlockWithSigning = normalizeBuildType(patched.slice(releaseBlockStart, compileStart));
patched = patched.slice(0, debugBlockStart) + debugBlock + releaseBlockWithSigning + patched.slice(compileStart);

// sherpa's build script cannot discover Tauri's JNI directory from our nested
// Cargo workspace. Copy the two runtime dependencies after each Rust build,
// before AGP's existing mergeJniLibFolders dependency runs (also on clean builds).
const speechStart = "// RENOVEL_SPEECH_RUNTIME_BEGIN";
const speechEnd = "// RENOVEL_SPEECH_RUNTIME_END";
const speechRuntime = `${speechStart}
// Extract compressed native libraries to the app's library directory. This
// also keeps lightweight downloads small while preserving 16 KiB ELF alignment.
android { packaging { jniLibs.useLegacyPackaging = true } }
for (profile in listOf("debug", "release")) {
    val variant = profile.replaceFirstChar { it.uppercase() }
    val speechCopy = tasks.register<Copy>("copyRenovelSpeech" + variant) {
        dependsOn("rustBuildArm64" + variant)
        from(file("../../../../../../target/aarch64-linux-android/" + profile))
        include("libsherpa-onnx-c-api.so", "libonnxruntime.so")
        into(file("src/main/jniLibs/arm64-v8a"))
    }
    tasks.matching { it.name == "mergeArm64" + variant + "JniLibFolders" || it.name == "mergeUniversal" + variant + "JniLibFolders" }.configureEach {
        dependsOn(speechCopy)
    }
}
${speechEnd}`;
const existingSpeech = patched.indexOf(speechStart);
if (existingSpeech >= 0) {
  const end = patched.indexOf(speechEnd, existingSpeech);
  if (end < existingSpeech) throw new Error("speech runtime Gradle block is incomplete");
  patched = patched.slice(0, existingSpeech) + speechRuntime + patched.slice(end + speechEnd.length);
} else {
  patched += `\n${speechRuntime}\n`;
}

await writeFile(gradlePath, patched, "utf8");
await installReleaseNetworkSecurity(path.dirname(gradlePath));
await syncUiAssets();
