import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync, renameSync } from "node:fs";
import { inflateRawSync } from "node:zlib";
import path from "node:path";
export const digest = bytes => createHash("sha256").update(bytes).digest("hex");
export function catalog(root) { return JSON.parse(readFileSync(path.join(root, "contracts/tts-catalog.json"), "utf8")); }
export async function voiceArchive(root) {
  const model = catalog(root)[0];
  const directory = path.join(root, ".codex/tts-downloads"); mkdirSync(directory, { recursive: true });
  const file = path.join(directory, `${model.id}.tar.bz2`);
  if (existsSync(file) && digest(readFileSync(file)) === model.sha256) return file;
  const response = await fetch(model.url, { signal: AbortSignal.timeout(1_800_000) });
  if (!response.ok) throw new Error(`Default voice download failed: ${response.status}`);
  const bytes = Buffer.from(await response.arrayBuffer());
  if (bytes.length !== model.downloadBytes || digest(bytes) !== model.sha256) throw new Error("Default voice checksum mismatch");
  writeFileSync(`${file}.tmp`, bytes); renameSync(`${file}.tmp`, file); return file;
}
export function verifyNativeVoice(root, binary, flavor) {
  if (binary.includes(Buffer.from("RENOVEL_EMULATOR_UI_ONLY"))) throw new Error("Emulator UI acceptance builds cannot be used as release packages");
  const marker = Buffer.from(`RENOVEL_LISTENING_PACKAGE_${flavor.toUpperCase()}_V1`);
  if (binary.indexOf(marker) < 0) throw new Error(`Native package does not identify itself as ${flavor}`);
  const other = flavor === "full" ? "lite" : "full";
  if (binary.includes(Buffer.from(`RENOVEL_LISTENING_PACKAGE_${other.toUpperCase()}_V1`))) throw new Error("Mixed package markers");
  const model = catalog(root)[0];
  const archive = path.join(root, ".codex/tts-downloads", `${model.id}.tar.bz2`);
  if (existsSync(archive)) {
    const bytes = readFileSync(archive);
    const position = binary.indexOf(bytes.subarray(0, 128));
    if (flavor === "lite" && position >= 0) throw new Error("Lite package contains model weights");
    if (flavor === "full" && (position < 0 || digest(binary.subarray(position, position + model.downloadBytes)) !== model.sha256)) throw new Error("Full package is missing the verified default model");
  } else if (flavor === "full") throw new Error("Default voice archive is required to verify a full package");
  return { flavor, engine: "sherpa-onnx 2.0.1", defaultModel: flavor === "full" ? { id: model.id, revision: model.revision, sha256: model.sha256 } : null };
}
export function apkNativeLibrary(apk) {
  // Central-directory offsets remain correct for APKs signed with v2/v3 blocks.
  let eocd = -1;
  for (let cursor = apk.length - 22; cursor >= Math.max(0, apk.length - 65557); cursor--) if (apk.readUInt32LE(cursor) === 0x06054b50) { eocd = cursor; break; }
  if (eocd < 0) throw new Error("Invalid APK directory");
  let offset = apk.readUInt32LE(eocd + 16), native;
  const libraries = new Set();
  let hasNotices = false;
  for (let count = 0; count < apk.readUInt16LE(eocd + 10); count++) {
    if (apk.readUInt32LE(offset) !== 0x02014b50) throw new Error("Invalid APK entry");
    const compressed = apk.readUInt32LE(offset + 20), nameSize = apk.readUInt16LE(offset + 28), extra = apk.readUInt16LE(offset + 30), comment = apk.readUInt16LE(offset + 32);
    const name = apk.toString("utf8", offset + 46, offset + 46 + nameSize);
    if (name === "assets/licenses/listening.txt") hasNotices = true;
    if (/\.(onnx|tar\.bz2)$|voices\.bin$/i.test(name)) throw new Error(`Unmanaged model asset in APK: ${name}`);
    if (name.startsWith("lib/arm64-v8a/")) libraries.add(name.split("/").at(-1));
    if (name === "lib/arm64-v8a/librenovel_native.so") {
      const local = apk.readUInt32LE(offset + 42), start = local + 30 + apk.readUInt16LE(local + 26) + apk.readUInt16LE(local + 28);
      const bytes = apk.subarray(start, start + compressed);
      native = apk.readUInt16LE(offset + 10) === 0 ? bytes : inflateRawSync(bytes);
    }
    offset += 46 + nameSize + extra + comment;
  }
  for (const name of ["librenovel_native.so", "libsherpa-onnx-c-api.so", "libonnxruntime.so"]) if (!libraries.has(name)) throw new Error(`Missing offline runtime ${name}`);
  if (!hasNotices) throw new Error("Missing offline runtime/model license notices");
  if (!native) throw new Error("Missing native library");
  return native;
}
export function writePackageReceipt(root, platform, flavor) {
  const file = platform === "windows" ? "target/release/renovel-native.exe" : "apps/native/src-tauri/gen/android/app/build/outputs/apk/arm64/release/app-arm64-release.apk";
  const bytes = readFileSync(path.join(root, file));
  const packageInfo = verifyNativeVoice(root, platform === "windows" ? bytes : apkNativeLibrary(bytes), flavor);
  const receipt = { platform, ...packageInfo, artifact: file, sha256: digest(bytes), bytes: bytes.length };
  const receiptFile = path.join(root, "target", `listening-package-${platform}.json`); writeFileSync(receiptFile, JSON.stringify(receipt, null, 2) + "\n");
  console.log(JSON.stringify(receipt, null, 2)); return receipt;
}
