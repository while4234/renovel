import { spawn } from "node:child_process";
import { setTimeout as delay } from "node:timers/promises";
import process from "node:process";

const port = 43_219;
const bind = `127.0.0.1:${port}`;
const defaultToolchain = process.platform === "win32"
  ? "stable-x86_64-pc-windows-msvc"
  : "stable";
// Resolve Cargo from the caller's project-local toolchain/PATH.  A machine-
// specific absolute fallback makes the smoke test fail on every other
// checkout and can accidentally bypass the toolchain selected by env.ps1.
const cargo = process.env.CARGO ?? "cargo";
const server = spawn(cargo, ["run", "-p", "renovel-server"], {
  env: {
    ...process.env,
    RENOVEL_BIND: bind,
    RUSTUP_TOOLCHAIN: process.env.RENOVEL_RUST_TOOLCHAIN ?? defaultToolchain,
  },
  stdio: ["ignore", "pipe", "pipe"],
});
let output = "";
server.stdout.on("data", (chunk) => { output += chunk; });
server.stderr.on("data", (chunk) => { output += chunk; });

try {
  let response;
  for (let attempt = 0; attempt < 60; attempt += 1) {
    try {
      response = await fetch(`http://${bind}/api/health`);
      break;
    } catch {
      await delay(250);
    }
  }
  if (!response || !response.ok) {
    throw new Error(`server did not become healthy\n${output}`);
  }
  const payload = await response.json();
  if (payload.status !== "ok" || payload.host !== "web" || payload.contractVersion !== "runtime.v1") {
    throw new Error(`unexpected health payload: ${JSON.stringify(payload)}`);
  }
} finally {
  if (server.exitCode === null) {
    server.kill();
    await new Promise((resolve) => server.once("exit", resolve));
  }
}
