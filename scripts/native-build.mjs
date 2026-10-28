import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { voiceArchive, writePackageReceipt } from "./listening-package.mjs";
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2), platform = args[0];
if (!["windows", "android"].includes(platform)) throw new Error("Expected windows or android target");
const flavor = args.includes("--full") ? "full" : "lite";
const uiAcceptance = args.includes("--ui-acceptance");
if (uiAcceptance && (platform !== "android" || flavor !== "lite")) throw new Error("UI acceptance is available only for Android LITE builds");
// Never inherit a full flavor from an earlier shell or silently include local weights.
const env = { ...process.env, RENOVEL_PACKAGE_FLAVOR: flavor, RENOVEL_BUNDLED_VOICE: flavor === "full" ? await voiceArchive(root) : "" };
if (platform === "windows" && !args.includes("--no-bundle")) {
  const localKey = path.join(root, ".codex", "update-signing", "updater.key");
  if (!env.TAURI_SIGNING_PRIVATE_KEY && existsSync(localKey)) env.TAURI_SIGNING_PRIVATE_KEY = localKey;
  if (!env.TAURI_SIGNING_PRIVATE_KEY) throw new Error("Windows updater signing key is required; restore the existing private key before packaging.");
  env.TAURI_SIGNING_PRIVATE_KEY_PASSWORD ??= "";
}
const command = platform === "android" ? process.execPath : process.platform === "win32" ? "npx.cmd" : "npx";
const commandArgs = platform === "android" ? ["scripts/android-build.mjs", ...args.filter(arg => arg === "--debug" || arg === "--ui-acceptance")] : ["tauri", "build", "--config", "apps/native/src-tauri/tauri.conf.json", "--features", "custom-protocol", "--ci", ...(args.includes("--no-bundle") ? ["--no-bundle"] : [])];
const result = spawnSync(command, commandArgs, { cwd: root, env, stdio: "inherit", shell: process.platform === "win32" && command.endsWith(".cmd") });
if (result.error) throw result.error;
if (result.status !== 0) process.exit(result.status ?? 1);
if (!args.includes("--debug") && !uiAcceptance) writePackageReceipt(root, platform, flavor);
if (uiAcceptance) console.log("EMULATOR UI ACCEPTANCE ONLY: do not distribute this APK; rebuild the production Android package before release.");
