import { createHash, createPublicKey, verify } from "node:crypto";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";

export const repository = "while4234/renovel-releases";
export const giteeRepository = "RondleLiu/renovel-releases";
export const applicationId = "com.while4234.renovel";
export const androidSigner = "9bd96c4a9f3540c540e7049b98f6d49dbe4644ec97f1ffc241f299074b819fb7";
export const digest = bytes => createHash("sha256").update(bytes).digest("hex");

export function publicationCiState({ runs, head, checkCi, allowPending = false }) {
  if (checkCi !== "passed" && !(allowPending && checkCi === "pending")) throw new Error("Local CI must pass or be explicitly pending for post-publication validation");
  const exactRuns = runs.filter(run => run.headSha === head);
  const completed = exactRuns.find(run => run.status === "completed");
  if (completed && completed.conclusion !== "success") throw new Error("The exact source commit has a failed remote CI result");
  if (exactRuns[0]?.status === "completed" && completed?.conclusion === "success" && checkCi === "passed") return "passed";
  if (allowPending) return "pending";
  throw new Error("The exact source commit must pass remote CI before publication");
}

export function windowsUpgradeAccepted(acceptance, { allowUserAuthorizedSkip = false } = {}) {
  return acceptance.windowsUpgrade === "passed" || (
    allowUserAuthorizedSkip
    && acceptance.windowsUpgrade === "not_run"
    && acceptance.windowsUpgradeSkipReason === "user_requested_no_installer_install"
  );
}

export function androidAcceptanceSkipped(acceptance, { allowUserAuthorizedSkip = false } = {}) {
  return allowUserAuthorizedSkip
    && acceptance.androidNative === "not_run"
    && acceptance.androidAcceptanceSkipReason === "user_confirmed_desktop_test_sufficient";
}

export function draftReleaseId(releases, tag) {
  const release = releases.find(item => item.tag_name === tag);
  if (!release || release.draft !== true || !Number.isSafeInteger(release.id) || release.id < 1) throw new Error("Expected an uploaded draft release for this tag");
  return release.id;
}

export function androidVersionCode(version) {
  if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(version)) throw new Error("Use a stable major.minor.patch version");
  const [major, minor, patch] = version.split(".").map(Number);
  if (major > 2000 || minor > 999 || patch > 999) throw new Error("Version exceeds Android versionCode range");
  return major * 1_000_000 + minor * 1_000 + patch;
}

export function verifyUpdaterSignature(bytes, signature, publicKey, version) {
  const keyLines = Buffer.from(publicKey.trim(), "base64").toString("utf8").trim().split(/\r?\n/);
  const key = Buffer.from(keyLines[1] ?? "", "base64");
  const lines = Buffer.from(signature.trim(), "base64").toString("utf8").trim().split(/\r?\n/);
  const packet = Buffer.from(lines[1] ?? "", "base64");
  if (key.length !== 42 || packet.length !== 74 || !packet.subarray(2, 10).equals(key.subarray(2, 10)) || !lines[2]?.startsWith("trusted comment: ")) throw new Error("Invalid updater signature/key identity");
  const algorithm = packet.subarray(0, 2).toString("ascii");
  if (!["Ed", "ED"].includes(algorithm)) throw new Error("Unsupported updater signature algorithm");
  const message = algorithm === "ED" ? createHash("blake2b512").update(bytes).digest() : bytes;
  const edKey = createPublicKey({ key: Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]), format: "der", type: "spki" });
  const trusted = lines[2].slice("trusted comment: ".length);
  if (!verify(null, message, edKey, packet.subarray(10)) || !verify(null, Buffer.concat([packet.subarray(10), Buffer.from(trusted)]), edKey, Buffer.from(lines[3] ?? "", "base64"))) throw new Error("Updater signature verification failed");
  if (!trusted.split("\t").includes(`version:${version}`)) throw new Error("Updater signature does not bind the release version");
}

export function manifests({ version, notes, publishedAt, windows, android }) {
  androidVersionCode(version);
  const base = `https://github.com/${repository}/releases/download/v${version}/`;
  const mirror = `https://gitee.com/${giteeRepository}/releases/download/v${version}/`;
  const common = { version, notes, pub_date: publishedAt };
  for (const artifact of [windows, android]) {
    if (!/^[\w.-]+$/.test(artifact.name) || artifact.size < 1 || artifact.size > 512 * 1024 * 1024 || !/^[a-f0-9]{64}$/.test(artifact.sha256)) throw new Error("Invalid release artifact");
  }
  if (!windows.signature) throw new Error("A Windows updater signature is required");
  return {
    windows: { ...common, platforms: { "windows-x86_64": { url: base + windows.name, mirrors: { gitee: mirror + windows.name }, signature: windows.signature, size: windows.size, sha256: windows.sha256 } } },
    android: { ...common, appId: applicationId, versionCode: androidVersionCode(version), url: base + android.name, mirrors: { gitee: mirror + android.name }, size: android.size, sha256: android.sha256 },
  };
}

export function sourceDigest(root) {
  const files = execFileSync("git", ["ls-files", "-z", "--cached", "--others", "--exclude-standard"], { cwd: root, encoding: "utf8" }).split("\0")
    .filter(file => /^(apps|crates|packages|contracts|scripts)\//.test(file) || /^(Cargo\.(toml|lock)|package(-lock)?\.json|\.nvmrc)$/.test(file));
  const hash = createHash("sha256");
  for (const file of [...new Set(files)].sort()) { hash.update(file); hash.update("\0"); hash.update(readFileSync(path.join(root, file))); }
  return hash.digest("hex");
}

export function github(args, root) {
  // Publishing is local and uses the user's CLI keyring. Inherited application
  // tokens must not override the account the user explicitly logged into.
  const env = { ...process.env }; delete env.GITHUB_TOKEN; delete env.GH_TOKEN;
  return execFileSync("gh", args, { cwd: root, env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).trim();
}
