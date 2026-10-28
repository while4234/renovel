/**
 * Build a local, provider-free PR-24 release evidence bundle.
 *
 * The bundle is intentionally written below artifacts/private (ignored by
 * Git). The source-controlled manifest/checksum instructions remain in
 * docs/release; this command records the exact files, byte lengths and
 * SHA-256 values produced by the current checkout without publishing them.
 */
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { digest, verifyNativeVoice, apkNativeLibrary } from "./listening-package.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const version = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8")).version;
const strict = process.argv.includes("--strict");
if (strict) {
  for (const platform of ["windows", "android"]) {
    const receipt = JSON.parse(readFileSync(path.join(root, "target", `listening-package-${platform}.json`), "utf8"));
    const bytes = readFileSync(path.join(root, receipt.artifact));
    if (digest(bytes) !== receipt.sha256) throw new Error(`${platform} package changed since flavor verification`);
    verifyNativeVoice(root, platform === "windows" ? bytes : apkNativeLibrary(bytes), receipt.flavor);
  }
}
const output = path.resolve(
  process.env.PR24_RELEASE_DIR ?? path.join(root, "artifacts", "private", `renovel-${version}`),
);
const generatedRoot = path.join(root, "artifacts", "private");
const outputWithinGenerated = path.relative(generatedRoot, output);
if (!outputWithinGenerated || outputWithinGenerated.startsWith("..") || path.isAbsolute(outputWithinGenerated)) {
  throw new Error("PR24_RELEASE_DIR must be a child directory of artifacts/private");
}

function sha256(file) {
  return createHash("sha256").update(readFileSync(file)).digest("hex");
}

function relative(file) {
  return path.relative(output, file).split(path.sep).join("/");
}

function walk(directory) {
  const entries = [];
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    const file = path.join(directory, entry.name);
    if (entry.isDirectory()) entries.push(...walk(file));
    else if (entry.isFile()) entries.push(file);
  }
  return entries.sort();
}

function copyFile(source, destination, platform, kind, required = true) {
  if (!existsSync(source)) {
    if (required && strict) throw new Error(`missing required ${kind}: ${source}`);
    return null;
  }
  mkdirSync(path.dirname(destination), { recursive: true });
  cpSync(source, destination);
  return { platform, kind, source: path.relative(root, source).split(path.sep).join("/"), path: relative(destination) };
}

function copyDirectory(source, destination, platform, kind) {
  if (!existsSync(source)) {
    if (strict) throw new Error(`missing required ${kind}: ${source}`);
    return null;
  }
  cpSync(source, destination, { recursive: true });
  return { platform, kind, source: path.relative(root, source).split(path.sep).join("/"), path: relative(destination) };
}

rmSync(output, { recursive: true, force: true });
mkdirSync(output, { recursive: true });

const artifacts = [];
const webServer = copyFile(
  path.join(root, "target", "release", "renovel-server.exe"),
  path.join(output, "web", "renovel-server.exe"),
  "windows-web",
  "axum-server",
);
if (webServer) artifacts.push(webServer);
const webUi = copyDirectory(
  path.join(root, "apps", "ui", "dist"),
  path.join(output, "web", "ui"),
  "windows-web",
  "vite-ui",
);
if (webUi) artifacts.push(webUi);
for (const config of ["docs/deployment/web.env.example", "docs/deployment/web.nginx.example.conf"]) {
  const copied = copyFile(path.join(root, config), path.join(output, "web", path.basename(config)), "windows-web", "deployment-config");
  if (copied) artifacts.push(copied);
}

const desktop = copyFile(
  path.join(root, "target", "release", "renovel-native.exe"),
  path.join(output, "windows-desktop", "renovel-native.exe"),
  "windows-desktop",
  "native-executable",
);
if (desktop) artifacts.push(desktop);

const androidCandidates = [
  path.join(root, "apps", "native", "src-tauri", "gen", "android", "app", "build", "outputs", "apk", "arm64", "release", "app-arm64-release.apk"),
  path.join(root, "apps", "native", "src-tauri", "gen", "android", "app", "build", "outputs", "apk", "arm64", "debug", "app-arm64-debug.apk"),
];
const android = androidCandidates.find(existsSync);
const androidArtifact = copyFile(
  android ?? androidCandidates[0],
  path.join(output, "android", "renovel-arm64.apk"),
  "android",
  "arm64-apk",
  true,
);
if (androidArtifact) artifacts.push(androidArtifact);

if (artifacts.length === 0) throw new Error("no release artifacts were found; run the build checks first");

const files = walk(output).map((file) => ({
  path: relative(file),
  bytes: statSync(file).size,
  sha256: sha256(file),
}));
const checksums = files.map((file) => `${file.sha256}  ${file.path}`).join("\n") + "\n";
writeFileSync(path.join(output, "SHA256SUMS.txt"), checksums, "utf8");

let commit = "unknown";
let sourceWorktreeDirty = true;
try {
  commit = execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
  sourceWorktreeDirty = Boolean(execFileSync("git", ["status", "--porcelain"], { cwd: root, encoding: "utf8" }).trim());
} catch {
  // A source archive without .git can still produce a useful artifact bundle.
}
const manifest = {
  product: "RENovel",
  version,
  sourceCommit: commit,
  sourceWorktreeDirty,
  generatedAt: new Date().toISOString(),
  output: path.relative(root, output).split(path.sep).join("/"),
  artifacts,
  files,
  support: {
    windowsWeb: "packaged; acceptance evidence in docs/pr/PR-24-report.md",
    windowsDesktop: "packaged; acceptance evidence in docs/pr/PR-24-report.md",
    android: androidArtifact ? "retained direct APK; not rebuilt by this command" : "not-built",
    macOS: "deferred",
    linux: "deferred",
    iOS: "deferred",
  },
};
writeFileSync(path.join(output, "manifest.json"), `${JSON.stringify(manifest, null, 2)}\n`, "utf8");

console.log(JSON.stringify({ output: manifest.output, sourceCommit: commit, sourceWorktreeDirty, files, support: manifest.support }, null, 2));
