import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { voiceArchive, writePackageReceipt } from "./listening-package.mjs";
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const args = process.argv.slice(2), platform = args[0];
if (!["windows", "android"].includes(platform)) throw new Error("Expected windows or android target");
const flavor = args.includes("--full") ? "full" : "lite";
// Never inherit a full flavor from an earlier shell or silently include local weights.
const env = { ...process.env, RENOVEL_PACKAGE_FLAVOR: flavor, RENOVEL_BUNDLED_VOICE: flavor === "full" ? await voiceArchive(root) : "" };
const command = platform === "android" ? process.execPath : process.platform === "win32" ? "npx.cmd" : "npx";
const commandArgs = platform === "android" ? ["scripts/android-build.mjs", ...args.filter(arg => arg === "--debug")] : ["tauri", "build", "--config", "apps/native/src-tauri/tauri.conf.json", "--features", "custom-protocol", "--no-sign", "--ci", ...(args.includes("--no-bundle") ? ["--no-bundle"] : [])];
const result = spawnSync(command, commandArgs, { cwd: root, env, stdio: "inherit", shell: process.platform === "win32" && command.endsWith(".cmd") });
if (result.error) throw result.error;
if (result.status !== 0) process.exit(result.status ?? 1);
if (!args.includes("--debug")) writePackageReceipt(root, platform, flavor);
