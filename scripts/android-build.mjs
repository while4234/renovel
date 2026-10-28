import { copyFile, mkdir, readFile, rm, symlink, writeFile, lstat, access } from "node:fs/promises";
import { readdirSync } from "node:fs";
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const toolchains = path.join(root, ".codex", "toolchains");
const sdk = path.join(toolchains, "android-sdk");
const androidProject = path.join(root, "apps", "native", "src-tauri", "gen", "android");
const gradleFile = path.join(androidProject, "app", "build.gradle.kts");
const signerSource = path.join(toolchains, "android-user", "debug.keystore");
const signerTarget = path.join(toolchains, "renovel-debug.keystore");

const args = process.argv.slice(2);
const debug = args.includes("--debug");
const targetIndex = args.indexOf("--target");
const target = targetIndex >= 0 && args[targetIndex + 1] ? args[targetIndex + 1] : "aarch64";
if (target !== "aarch64") throw new Error("当前本地验收只允许 --target aarch64");

function localEnvironment() {
  const env = { ...process.env };
  env.RENOVEL_ROOT ??= root;
  env.RENOVEL_TOOLCHAINS ??= toolchains;
  env.TEMP = path.join(toolchains, "tmp");
  env.TMP = env.TEMP;
  env.CARGO_HOME = path.join(toolchains, "cargo-home");
  env.RUSTUP_HOME = path.join(toolchains, "rustup-home");
  env.ANDROID_HOME = sdk;
  env.ANDROID_SDK_ROOT = sdk;
  env.GRADLE_USER_HOME = path.join(toolchains, "gradle-home");
  env.ANDROID_USER_HOME = path.join(toolchains, "android-user");
  env.ANDROID_EMULATOR_HOME = path.join(env.ANDROID_USER_HOME, "emulator");
  env.ANDROID_AVD_HOME = path.join(toolchains, "android-avd");
  env.npm_config_cache = path.join(toolchains, "npm-cache");
  env.RENOVEL_RUST_TOOLCHAIN ??= "stable-x86_64-pc-windows-msvc";
  env.RUSTUP_TOOLCHAIN ??= env.RENOVEL_RUST_TOOLCHAIN;
  const ndkRoot = path.join(sdk, "ndk");
  env.NDK_HOME = findNewestDirectory(ndkRoot) ?? env.NDK_HOME;
  if (env.NDK_HOME) {
    env.ANDROID_NDK_HOME ??= env.NDK_HOME;
    env.ANDROID_NDK_ROOT ??= env.NDK_HOME;
  }
  const ndkHostTag = process.platform === "win32"
    ? "windows-x86_64"
    : process.platform === "darwin"
      ? "darwin-x86_64"
      : "linux-x86_64";
  const ndkBin = env.NDK_HOME
    ? path.join(env.NDK_HOME, "toolchains", "llvm", "prebuilt", ndkHostTag, "bin")
    : undefined;
  const bin = [
    ...(ndkBin ? [ndkBin] : []),
    path.join(env.CARGO_HOME, "bin"),
    path.join(sdk, "cmdline-tools", "latest", "bin"),
    path.join(sdk, "platform-tools"),
    path.join(sdk, "emulator"),
  ];
  env.Path = `${bin.join(path.delimiter)}${path.delimiter}${env.Path ?? env.PATH ?? ""}`;
  env.PATH = env.Path;
  if (ndkBin) {
    const toolSuffix = process.platform === "win32" ? ".cmd" : "";
    const clang = path.join(ndkBin, `aarch64-linux-android24-clang${toolSuffix}`);
    const clangxx = path.join(ndkBin, `aarch64-linux-android24-clang++${toolSuffix}`);
    // Empty environment variables are common in CI shells and must not mask
    // the project-local NDK toolchain discovered above.
    if (!env.CC_aarch64_linux_android) env.CC_aarch64_linux_android = clang;
    if (!env.CXX_aarch64_linux_android) env.CXX_aarch64_linux_android = clangxx;
    if (!env.AR_aarch64_linux_android) env.AR_aarch64_linux_android = path.join(ndkBin, `llvm-ar${process.platform === "win32" ? ".exe" : ""}`);
    if (!env.CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER) env.CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = clang;
  }
  return env;
}

function findNewestDirectory(directory) {
  try {
    const entries = readdirSync(directory, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map((entry) => entry.name)
      .sort((left, right) => right.localeCompare(left, undefined, { numeric: true }));
    return entries[0] ? path.join(directory, entries[0]) : undefined;
  } catch {
    return undefined;
  }
}

async function ensureDirectories(env) {
  await mkdir(env.TEMP, { recursive: true });
  await mkdir(env.GRADLE_USER_HOME, { recursive: true });
  await mkdir(path.dirname(signerTarget), { recursive: true });
}

async function ensureGradleMemorySettings() {
  const file = path.join(androidProject, "gradle.properties");
  let properties = await readFile(file, "utf8");
  // AGP/R8 with the current Tauri Android libraries exceeds Gradle's small
  // default metaspace ceiling. Keep this reproducible after project init.
  if (!/^org\.gradle\.jvmargs=/m.test(properties)) {
    properties += "\norg.gradle.jvmargs=-Xmx2048m -XX:MaxMetaspaceSize=1024m\n";
  }
  if (!/^org\.gradle\.workers\.max=/m.test(properties)) properties += "org.gradle.workers.max=2\n";
  await writeFile(file, properties);
}

async function sha256(file) {
  const hash = createHash("sha256");
  hash.update(await readFile(file));
  return hash.digest("hex").toUpperCase();
}

function findZipEntry(buffer, entryName) {
  const endOfCentralDirectory = 0x06054b50;
  const centralDirectoryEntry = 0x02014b50;
  const minimumEndOffset = Math.max(0, buffer.length - 0xffff - 22);
  let endOffset = -1;
  for (let offset = buffer.length - 22; offset >= minimumEndOffset; offset -= 1) {
    if (buffer.readUInt32LE(offset) === endOfCentralDirectory) {
      endOffset = offset;
      break;
    }
  }
  if (endOffset < 0) return null;

  const entryCount = buffer.readUInt16LE(endOffset + 10);
  const directoryOffset = buffer.readUInt32LE(endOffset + 16);
  let offset = directoryOffset;
  for (let index = 0; index < entryCount; index += 1) {
    if (buffer.readUInt32LE(offset) !== centralDirectoryEntry) return null;
    const compressedSize = buffer.readUInt32LE(offset + 20);
    const uncompressedSize = buffer.readUInt32LE(offset + 24);
    const nameLength = buffer.readUInt16LE(offset + 28);
    const extraLength = buffer.readUInt16LE(offset + 30);
    const commentLength = buffer.readUInt16LE(offset + 32);
    const name = buffer.toString("utf8", offset + 46, offset + 46 + nameLength);
    if (name === entryName) return { compressedSize, uncompressedSize };
    offset += 46 + nameLength + extraLength + commentLength;
  }
  return null;
}

async function ensureSigner(env) {
  const explicitStore = env.RENOVEL_ANDROID_SIGNING_STORE;
  const store = explicitStore ? path.resolve(explicitStore) : signerTarget;
  if (!explicitStore) {
    await access(signerSource).catch(() => {
      throw new Error(`项目内 legacy Debug 签名不存在：${signerSource}`);
    });
    try {
      const sourceHash = await sha256(signerSource);
      const targetHash = await sha256(signerTarget);
      if (sourceHash !== targetHash) {
        throw new Error(`固定签名已发生变化：${signerTarget} 不再等于 legacy signer`);
      }
    } catch (error) {
      if (error?.code !== "ENOENT") throw error;
      await copyFile(signerSource, signerTarget);
    }
    env.RENOVEL_ANDROID_SIGNING_STORE = signerTarget;
    env.RENOVEL_ANDROID_SIGNING_STORE_PASSWORD ??= "android";
    env.RENOVEL_ANDROID_SIGNING_KEY_ALIAS ??= "androiddebugkey";
    env.RENOVEL_ANDROID_SIGNING_KEY_PASSWORD ??= "android";
  } else {
    env.RENOVEL_ANDROID_SIGNING_STORE = store;
  }
  await access(env.RENOVEL_ANDROID_SIGNING_STORE).catch(() => {
    throw new Error(`Android 签名文件不存在：${env.RENOVEL_ANDROID_SIGNING_STORE}`);
  });
  if (!env.RENOVEL_ANDROID_SIGNING_STORE_PASSWORD || !env.RENOVEL_ANDROID_SIGNING_KEY_ALIAS || !env.RENOVEL_ANDROID_SIGNING_KEY_PASSWORD) {
    throw new Error("自定义 Android 签名必须设置 STORE_PASSWORD、KEY_ALIAS、KEY_PASSWORD 环境变量");
  }
  console.log(`Android signer: ${env.RENOVEL_ANDROID_SIGNING_STORE}`);
  console.log(`Android signer SHA-256: ${await sha256(env.RENOVEL_ANDROID_SIGNING_STORE)}`);
}

async function checkSymlinkCapability(env) {
  const directory = path.join(env.TEMP, "renovel-tauri-symlink-check");
  const targetPath = path.join(directory, "target.txt");
  const linkPath = path.join(directory, "link.txt");
  await rm(directory, { recursive: true, force: true });
  await mkdir(directory, { recursive: true });
  await writeFile(targetPath, "renovel");
  try {
    await symlink(targetPath, linkPath, "file");
    const stats = await lstat(linkPath);
    if (!stats.isSymbolicLink()) throw new Error("filesystem created a non-symbolic link");
  } catch (error) {
    throw new Error([
      "Windows 未允许创建符号链接，标准 Tauri Android 构建会在 jniLibs 步骤失败。",
      "请在设置→系统→开发者选项打开开发人员模式，或授予当前用户 SeCreateSymbolicLinkPrivilege，重新登录后再试。",
      `原始错误：${error instanceof Error ? error.message : String(error)}`,
    ].join("\n"));
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
}

function run(command, commandArgs, env) {
  console.log(`> ${command} ${commandArgs.join(" ")}`);
  // Windows batch shims (npx.cmd and apksigner.bat) require cmd.exe when
  // launched from Node; native executables remain shell-free.
  const shell = process.platform === "win32" && /\.(?:cmd|bat)$/iu.test(command);
  const result = spawnSync(command, commandArgs, { cwd: root, env, stdio: "inherit", shell });
  if (result.error) throw result.error;
  if (result.status !== 0) throw new Error(`${command} exited with ${result.status}`);
}

async function ensureAndroidProject(env) {
  try {
    await access(gradleFile);
  } catch {
    run(process.platform === "win32" ? "npx.cmd" : "npx", ["tauri", "android", "init", "--ci", "--skip-targets-install"], env);
  }
  await access(gradleFile).catch(() => { throw new Error(`Tauri Android 工程未生成：${gradleFile}`); });
}

async function patchAndroidGradle(env) {
  env.RENOVEL_ANDROID_SIGNING_STORE = path.resolve(env.RENOVEL_ANDROID_SIGNING_STORE);
  run(process.execPath, [path.join(root, "scripts", "patch-android-release.mjs")], env);
  const source = await readFile(gradleFile, "utf8");
  if (!source.includes("RENOVEL_LOCAL_SIGNING_CONFIG") || !source.includes('signingConfigs.getByName("renovelLocal")')) {
    throw new Error("Android Gradle 未写入固定项目签名配置");
  }
  if (/getByName\("release"\)[\s\S]*?usesCleartextTraffic.*?true/u.test(source)) {
    throw new Error("Release Gradle 仍含 broad cleartext true 覆盖");
  }
  if (source.includes("C:\\\\Users\\")) {
    throw new Error("Android Gradle 引用了 C 盘用户路径");
  }
}

function findApk() {
  const variant = debug ? "debug" : "release";
  const apk = path.join(androidProject, "app", "build", "outputs", "apk", "arm64", variant, `app-arm64-${variant}.apk`);
  return apk;
}

async function verifyArtifact(env) {
  const apk = findApk();
  await access(apk).catch(() => { throw new Error(`Tauri 未生成预期 APK：${apk}`); });
  const bytes = await readFile(apk);
  const size = bytes.byteLength;
  console.log(`Android APK: ${apk}`);
  console.log(`Android APK size: ${size.toLocaleString()} bytes`);
  console.log(`Android APK SHA-256: ${await sha256(apk)}`);
  const nativeLibrary = path.join(
    root,
    "target",
    "aarch64-linux-android",
    "release",
    "librenovel_native.so",
  );
  const nativeSize = (await readFile(nativeLibrary).catch(() => null))?.byteLength ?? 0;
  const nativeEntry = findZipEntry(bytes, "lib/arm64-v8a/librenovel_native.so");
  if (nativeSize < 1_000_000 || !nativeEntry || nativeEntry.uncompressedSize !== nativeSize) {
    throw new Error([
      "Android APK 缺少完整的 arm64 Rust 原生库，拒绝交付不完整 APK。",
      `expected=${nativeSize.toLocaleString()} bytes`,
      `actual=${nativeEntry?.uncompressedSize?.toLocaleString() ?? "missing"} bytes`,
    ].join(" "));
  }
  console.log(`Android native library: ${nativeEntry.uncompressedSize.toLocaleString()} bytes`);
  const buildToolsRoot = path.join(sdk, "build-tools");
  const apksigner = path.join(buildToolsRoot, findNewestDirectory(buildToolsRoot)?.split(path.sep).at(-1) ?? "", process.platform === "win32" ? "apksigner.bat" : "apksigner");
  if (await access(apksigner).then(() => true, () => false)) {
    run(apksigner, ["verify", "--verbose", "--print-certs", apk], env);
  }
  const mergedManifest = path.join(androidProject, "app", "build", "intermediates", "merged_manifests", debug ? "arm64Debug" : "arm64Release", debug ? "processArm64DebugManifest" : "processArm64ReleaseManifest", "AndroidManifest.xml");
  const manifest = await readFile(mergedManifest, "utf8");
  if (!manifest.includes('package="com.while4234.renovel"')) throw new Error("APK applicationId 不是稳定的 com.while4234.renovel");
  if (!debug && manifest.includes('android:usesCleartextTraffic="true"')) throw new Error("Release manifest 启用了 broad cleartext traffic");
  if (!debug && !manifest.includes('android:networkSecurityConfig="@xml/renovel_network_security_config"')) {
    throw new Error("Release manifest 缺少本机 Rust API 网络策略，Android 7–16 会拒绝请求");
  }
}

const env = localEnvironment();
await ensureDirectories(env);
await checkSymlinkCapability(env);
await ensureSigner(env);
await ensureAndroidProject(env);
await patchAndroidGradle(env);
await ensureGradleMemorySettings();
const command = process.platform === "win32" ? "npx.cmd" : "npx";
const features = args.includes("--ui-acceptance") ? "custom-protocol,emulator-ui" : "custom-protocol";
const buildArgs = ["tauri", "android", "build", "--features", features, "--apk", "--split-per-abi", "--target", target, "--ci"];
if (debug) buildArgs.push("--debug");
run(command, buildArgs, env);
await verifyArtifact(env);
