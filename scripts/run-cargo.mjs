import { existsSync } from "node:fs";
import { spawnSync } from "node:child_process";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const defaultToolchain = process.platform === "win32"
  ? "stable-x86_64-pc-windows-msvc"
  : "stable";
const candidates = [
  process.env.CARGO,
  process.platform === "win32"
    ? "C:\\Users\\Hi\\.rustup\\toolchains\\stable-x86_64-pc-windows-msvc\\bin\\cargo.exe"
    : null,
  process.platform === "win32" ? "C:\\Users\\Hi\\.cargo\\bin\\cargo.exe" : null,
  "cargo",
].filter(Boolean);
const cargo = candidates.find((candidate) => candidate === "cargo" || existsSync(candidate));
if (!cargo) {
  console.error("cargo executable not found; set CARGO to an absolute path");
  process.exit(127);
}

const result = spawnSync(cargo, process.argv.slice(2), {
  cwd: root,
  env: {
    ...process.env,
    RUSTUP_TOOLCHAIN: process.env.RENOVEL_RUST_TOOLCHAIN ?? defaultToolchain,
  },
  stdio: "inherit",
  shell: false,
});
if (result.error) {
  console.error(result.error.message);
  process.exit(1);
}
process.exit(result.status ?? 1);
