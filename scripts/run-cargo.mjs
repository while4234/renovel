import { spawnSync } from "node:child_process";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const defaultToolchain = process.platform === "win32"
  ? "stable-x86_64-pc-windows-msvc"
  : "stable";
// Prefer an explicit project-local override, otherwise let the caller's PATH
// select Cargo.  Do not encode a developer's home directory in a repository
// script: it is not portable and defeats .codex/toolchains/env.ps1.
const cargo = process.env.CARGO ?? "cargo";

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
