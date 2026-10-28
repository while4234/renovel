import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import path from "node:path";
import { createHash } from "node:crypto";
import { androidVersionCode, giteeRepository } from "./update-release-lib.mjs";

const apiBase = `https://gitee.com/api/v5/repos/${giteeRepository}`;
const maxAttachmentBytes = 100 * 1024 * 1024;

export function giteeToken(root) {
  if (process.env.GITEE_TOKEN?.trim()) return process.env.GITEE_TOKEN.trim();
  if (process.platform !== "win32") throw new Error("Set GITEE_TOKEN for local release publishing");
  const env = Object.fromEntries(Object.entries(process.env).filter(([key]) => key.toLowerCase() !== "psmodulepath"));
  try {
    return execFileSync("powershell.exe", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", path.join(root, "scripts/update-release-auth.ps1"), "-ReadToken"], {
      env, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], windowsHide: true,
    }).trim();
  } catch { throw new Error("Run npm run release:auth:gitee to authorize local Gitee publishing"); }
}

export async function giteeRequest(token, route = "", { method = "GET", fields, file } = {}) {
  if (!route.startsWith("/") && route !== "") throw new Error("Gitee API path must be repository-relative");
  let body;
  if (file) {
    const bytes = readFileSync(file);
    if (bytes.length > maxAttachmentBytes) throw new Error("Gitee free attachments must be smaller than 100 MB");
    body = new FormData(); body.set("file", new Blob([bytes]), path.basename(file));
  } else if (fields) body = new URLSearchParams(Object.entries(fields).map(([key, value]) => [key, String(value)]));
  let response;
  try {
    response = await fetch(apiBase + route, { method, body, redirect: "error", headers: { Authorization: `Bearer ${token}` }, signal: AbortSignal.timeout(file ? 300_000 : 30_000) });
  } catch { throw new Error(`Gitee ${method} connection failed; credential and response body omitted`); }
  if (!response.ok) throw new Error(`Gitee ${method} failed (HTTP ${response.status}); credential and response body omitted`);
  if (response.status === 204) return null;
  return response.json();
}

export async function listGitee(token, route) {
  const result = [];
  for (let page = 1; ; page++) {
    const batch = await giteeRequest(token, `${route}?per_page=100&page=${page}`);
    if (!Array.isArray(batch)) throw new Error("Invalid Gitee list response");
    result.push(...batch);
    if (batch.length < 100) return result;
  }
}

export function giteeAssetUrl(version, name) {
  androidVersionCode(version);
  if (!/^[\w.-]+$/.test(name)) throw new Error("Invalid Gitee asset name");
  return `https://gitee.com/${giteeRepository}/releases/download/v${version}/${name}`;
}

export async function verifyAnonymousFile(url, expectedHash, allowedHosts) {
  let response;
  for (let redirect = 0; redirect <= 5; redirect++) {
    const parsed = new URL(url);
    if (parsed.protocol !== "https:" || parsed.username || parsed.password || parsed.port || !allowedHosts.includes(parsed.hostname)) throw new Error("Untrusted release download redirect");
    response = await fetch(parsed, { redirect: "manual", signal: AbortSignal.timeout(300_000) });
    if (![301, 302, 303, 307, 308].includes(response.status)) break;
    const location = response.headers.get("location"); await response.body?.cancel();
    if (!location) throw new Error("Release download redirect is missing its location");
    url = new URL(location, parsed).href;
  }
  if (!response?.ok) throw new Error(`Anonymous release download failed (HTTP ${response?.status})`);
  const hash = createHash("sha256"); let size = 0;
  for await (const chunk of response.body) {
    size += chunk.length; if (size > maxAttachmentBytes) throw new Error("Release download exceeds attachment limit"); hash.update(chunk);
  }
  if (hash.digest("hex") !== expectedHash) throw new Error("Anonymous release download hash differs from accepted artifact");
}

export function assertGiteeReleaseOrder(releases, version) {
  for (const release of releases.filter(r => r.prerelease === false && /^v\d+\.\d+\.\d+$/.test(r.tag_name))) {
    if (androidVersionCode(release.tag_name.slice(1)) > androidVersionCode(version)) throw new Error("Gitee already has a newer stable release");
  }
}

export async function prepareGiteeRelease(token, receipt, output) {
  const releases = await listGitee(token, "/releases");
  assertGiteeReleaseOrder(releases, receipt.version);
  const tag = `v${receipt.version}`;
  let release = releases.find(r => r.tag_name === tag);
  const notes = readFileSync(path.join(output, "RELEASE_NOTES.md"), "utf8");
  if (!release) release = await giteeRequest(token, "/releases", { method: "POST", fields: { tag_name: tag, name: `RENovel ${receipt.version}`, body: notes, prerelease: true, target_commitish: "master" } });
  if (!Number.isSafeInteger(release.id) || release.id < 1 || release.tag_name !== tag) throw new Error("Invalid Gitee release identity");
  const attachments = await listGitee(token, `/releases/${release.id}/attach_files`);
  for (const file of receipt.files) {
    const previous = attachments.find(asset => asset.name === file.name);
    if (previous) {
      try { await verifyAnonymousFile(giteeAssetUrl(receipt.version, file.name), file.sha256, ["gitee.com", "foruda.gitee.com"]); continue; }
      catch { if (release.prerelease !== true) throw new Error(`Published Gitee asset differs or is unavailable: ${file.name}; stable files will not be replaced`); }
      await giteeRequest(token, `/releases/${release.id}/attach_files/${previous.id}`, { method: "DELETE" });
    } else if (release.prerelease !== true) throw new Error(`Stable Gitee release is incomplete: ${file.name}`);
    await giteeRequest(token, `/releases/${release.id}/attach_files`, { method: "POST", file: path.join(output, file.name) });
    await verifyAnonymousFile(giteeAssetUrl(receipt.version, file.name), file.sha256, ["gitee.com", "foruda.gitee.com"]);
    console.log(`Gitee attachment verified: ${file.name}`);
  }
  return { id: release.id, tag, notes, prerelease: release.prerelease };
}

export async function publishGiteeRelease(token, release) {
  if (release.prerelease === false) return;
  await giteeRequest(token, `/releases/${release.id}`, { method: "PATCH", fields: {
    tag_name: release.tag, name: `RENovel ${release.tag.slice(1)}`, body: release.notes, prerelease: false,
  } });
}
