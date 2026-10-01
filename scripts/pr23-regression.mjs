/**
 * PR-23 provider-free regression, content, security, and license gate.
 *
 * The Rust integration test owns the durable fault matrix.  This script keeps
 * the neutral fixture and repository hygiene checks runnable from a clean
 * Windows checkout and emits a small repeatable profile instead of inventing
 * a performance threshold.
 */
import { createHash } from "node:crypto";
import { execFileSync, spawnSync } from "node:child_process";
import { readFileSync, statSync } from "node:fs";
import path from "node:path";
import process from "node:process";
import { performance } from "node:perf_hooks";

const root = path.resolve(import.meta.dirname, "..");

function read(relativePath) {
  return readFileSync(path.join(root, relativePath), "utf8");
}

function parseFence(relativePath, language) {
  const source = read(relativePath);
  const marker = `\`\`\`${language}`;
  const markerStart = source.indexOf(marker);
  if (markerStart < 0) throw new Error(`${relativePath}: missing ${marker} fence`);
  const bodyStart = source.indexOf("\n", markerStart);
  const bodyEnd = source.indexOf("\`\`\`", bodyStart + 1);
  if (bodyStart < 0 || bodyEnd < 0) throw new Error(`${relativePath}: incomplete code fence`);
  return source.slice(bodyStart + 1, bodyEnd).replace(/^\r?\n|\r?\n$/g, "");
}

function sha256(value) {
  return createHash("sha256").update(value).digest("hex");
}

function checkNeutralFixture() {
  const text = parseFence("docs/rebuild-plan/fixtures/novel-10-chapters.txt", "text");
  const chapters = [...text.matchAll(/^第(\d+)章(?:\s|$)/gm)].map((match) => Number(match[1]));
  const expected = Array.from({ length: 10 }, (_, index) => index + 1);
  if (JSON.stringify(chapters) !== JSON.stringify(expected)) {
    throw new Error(`neutral fixture chapter sequence is ${JSON.stringify(chapters)}`);
  }
  if (text.length === 0 || !text.includes("第一卷") || !text.includes("第二卷")) {
    throw new Error("neutral fixture lost volume context");
  }
  return { chapters: chapters.length, bytes: Buffer.byteLength(text), sha256: sha256(text) };
}

function checkPatchFixture() {
  const fixture = JSON.parse(parseFence("docs/rebuild-plan/fixtures/patch-invariants.json", "json"));
  const source = Buffer.from(fixture.original, "utf8");
  const expected = Buffer.from(fixture.expected, "utf8");
  if (sha256(source) !== fixture.sourceSha256) throw new Error("patch source hash changed");
  if (fixture.windows.length !== 1) throw new Error("patch fixture must contain one window");
  const [window] = fixture.windows;
  const originalSlice = source.subarray(window.startByte, window.endByte);
  const before = source.subarray(0, window.startByte);
  const after = source.subarray(window.endByte);
  const rebuilt = Buffer.concat([before, Buffer.from(window.replacement, "utf8"), after]);
  if (!rebuilt.equals(expected)) throw new Error("patch fixture replacement is not reproducible");
  if (!expected.subarray(0, before.length).equals(before)) throw new Error("bytes before window changed");
  if (!expected.subarray(expected.length - after.length).equals(after)) throw new Error("bytes after window changed");
  if (sha256(originalSlice) !== window.expectedOriginalHash) throw new Error("window hash changed");
  return { originalBytes: source.length, rewrittenBytes: expected.length, outsideBytes: before.length + after.length };
}

function checkExportArithmetic() {
  const fixture = JSON.parse(parseFence("docs/rebuild-plan/fixtures/export-statistics.golden.json", "json"));
  for (const entry of fixture.cases) {
    const expectedDelta = entry.outputCount - entry.sameScopeOriginalCount;
    if (expectedDelta !== entry.netAdded) throw new Error(`export delta mismatch for ${entry.mode}`);
    const expectedRate = entry.sameScopeOriginalCount === 0
      ? null
      : expectedDelta / entry.sameScopeOriginalCount;
    if (expectedRate === null ? entry.growthRate !== null : Math.abs(expectedRate - entry.growthRate) > 1e-12) {
      throw new Error(`export rate mismatch for ${entry.mode}`);
    }
  }
  return fixture.cases.length;
}

function trackedFiles() {
  const result = spawnSync("git", ["ls-files", "-z"], { cwd: root, encoding: "buffer" });
  if (result.status !== 0) throw new Error(`git ls-files failed: ${result.stderr?.toString() ?? "unknown error"}`);
  return result.stdout.toString("utf8").split("\0").filter(Boolean);
}

function checkSecrets() {
  const findings = [];
  const privateKey = /-----BEGIN (?:[A-Z0-9]+ )?PRIVATE KEY-----/;
  const providerKey = /\b(?:sk|rk|pk|ghp|github_pat|xox[baprs])-[A-Za-z0-9]{20,}\b/;
  const assignedCredential = /\b(?:api[_-]?key|access[_-]?token|client[_-]?secret)\b\s*[:=]\s*["'`][A-Za-z0-9+/=_-]{24,}["'`]/i;
  const tracked = trackedFiles();
  for (const relativePath of tracked) {
    const absolutePath = path.join(root, relativePath);
    let stat;
    try { stat = statSync(absolutePath); } catch { continue; }
    if (!stat.isFile() || stat.size > 5 * 1024 * 1024) continue;
    const bytes = readFileSync(absolutePath);
    if (bytes.includes(0)) continue;
    const source = bytes.toString("utf8");
    for (const [name, pattern] of [["private key", privateKey], ["provider key", providerKey], ["credential assignment", assignedCredential]]) {
      if (pattern.test(source)) findings.push(`${relativePath}: ${name}`);
    }
  }
  if (tracked.some((file) => /(^|\\|\/)(?:\.env(?:\.|$)|.*\.(?:pem|key|p12|pfx))$/i.test(file))) {
    findings.push("tracked credential-like filename");
  }
  if (findings.length > 0) throw new Error(`secret scan findings: ${findings.join(", ")}`);
  return tracked.length;
}

function checkCargoLicenses() {
  const metadata = execFileSync(process.env.CARGO ?? "cargo", ["metadata", "--format-version", "1", "--locked"], {
    cwd: root,
    encoding: "utf8",
    env: { ...process.env, CARGO_TERM_COLOR: "never" },
    maxBuffer: 32 * 1024 * 1024,
  });
  const packages = JSON.parse(metadata).packages ?? [];
  const missing = packages
    .filter((pkg) => !pkg.license && !pkg.license_file)
    .map((pkg) => `${pkg.name}@${pkg.version}`);
  if (missing.length > 0) throw new Error(`Cargo packages without license metadata: ${missing.join(", ")}`);
  return packages.length;
}

function checkNpmLicenses() {
  const lock = JSON.parse(read("package-lock.json"));
  const missing = [];
  for (const [name, entry] of Object.entries(lock.packages ?? {})) {
    if (!name.startsWith("node_modules/")) continue;
    if (entry.license || entry.licenses) continue;
    // npm's lockfile omits metadata for workspace links; inspect their own
    // manifests so the check still covers private first-party packages.
    const workspace = name.slice("node_modules/".length);
    const candidates = [
      path.join(root, "node_modules", workspace, "package.json"),
      path.join(root, workspace, "package.json"),
    ];
    const manifest = candidates.find((candidate) => {
      try { return statSync(candidate).isFile(); } catch { return false; }
    });
    if (!manifest || !(JSON.parse(readFileSync(manifest, "utf8")).license)) missing.push(name);
  }
  if (missing.length > 0) throw new Error(`npm packages without license metadata: ${missing.join(", ")}`);
  const npmCommand = process.platform === "win32" ? (process.env.ComSpec ?? "cmd.exe") : "npm";
  const npmArgs = process.platform === "win32"
    ? ["/d", "/s", "/c", "npm.cmd ls --json --all --omit=optional"]
    : ["ls", "--json", "--all", "--omit=optional"];
  const npmLs = spawnSync(npmCommand, npmArgs, {
    cwd: root,
    encoding: "utf8",
    maxBuffer: 16 * 1024 * 1024,
  });
  if (npmLs.status !== 0) {
    throw new Error(`npm dependency tree failed: ${npmLs.error?.message ?? npmLs.stderr ?? npmLs.stdout ?? "unknown error"}`);
  }
  return Object.keys(lock.packages ?? {}).filter((name) => name.startsWith("node_modules/")).length;
}

function profileFixture(text) {
  const samples = [];
  for (let index = 0; index < 15; index += 1) {
    const start = performance.now();
    // Hashing the immutable fixture is a deterministic proxy for the byte
    // boundary work exercised by ingestion/split/export guards.
    sha256(text);
    samples.push(performance.now() - start);
  }
  samples.sort((left, right) => left - right);
  return samples[Math.ceil(samples.length * 0.95) - 1];
}

const neutral = checkNeutralFixture();
const patch = checkPatchFixture();
const exportCases = checkExportArithmetic();
const trackedCount = checkSecrets();
const cargoPackages = checkCargoLicenses();
const npmPackages = checkNpmLicenses();
const profileP95Ms = profileFixture(parseFence("docs/rebuild-plan/fixtures/novel-10-chapters.txt", "text"));

console.log(JSON.stringify({
  fixture: neutral,
  patch,
  exportCases,
  trackedFiles: trackedCount,
  cargoPackages,
  npmPackages,
  profile: { operation: "neutral-fixture-sha256", samples: 15, p95Ms: Number(profileP95Ms.toFixed(3)) },
  secrets: "PASS",
  licenses: "PASS",
}, null, 2));
