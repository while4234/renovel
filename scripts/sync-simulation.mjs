import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const cargo = process.platform === "win32" ? "cargo.exe" : "cargo";
const result = spawnSync(
  cargo,
  ["test", "-p", "renovel-server", "sync::tests::two_native_hosts_pair_and_sync_both_directions", "--offline", "--", "--nocapture"],
  { cwd: root, stdio: "inherit", windowsHide: true },
);
if (result.error) throw result.error;
if (result.status !== 0) process.exit(result.status ?? 1);
console.log("RENovel sync simulation passed: Desktop ↔ Android, real TCP + pairing + Noise + manifest apply.");
