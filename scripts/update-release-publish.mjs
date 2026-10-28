import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { digest, github, repository, sourceDigest, androidVersionCode } from "./update-release-lib.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const version = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8")).version;
const output = path.join(root, "artifacts/private/updates", version);
const receipt = JSON.parse(readFileSync(path.join(output, "local-receipt.json"), "utf8"));
const acceptancePath = process.argv[2];
if (!acceptancePath) throw new Error("Usage: npm run release:publish -- <native-acceptance-receipt.json>");
const acceptance = JSON.parse(readFileSync(path.resolve(root, acceptancePath), "utf8"));
const androidLayoutAccepted = acceptance.androidNative === "passed" || (
  process.argv.includes("--allow-android-layout-fallback") && acceptance.androidLayout === "passed"
  && ["desktop-emulation", "browser-emulation"].includes(acceptance.androidLayoutMethod)
  && acceptance.androidNative === "blocked" && acceptance.androidFallbackAuthorized === true
);
const androidEmulatorAccepted = process.argv.includes("--allow-android-ui-acceptance")
  && acceptance.androidNative === "blocked" && acceptance.androidLayout === "passed"
  && acceptance.androidLayoutMethod === "emulator-ui-build" && acceptance.androidFallbackAuthorized === true
  && acceptance.androidUiBuild?.speechDisabled === true && acceptance.androidUiBuild?.installEntry === "passed"
  && /^[a-f0-9]{64}$/.test(acceptance.androidUiBuild?.sha256 ?? "");
if (androidEmulatorAccepted && digest(readFileSync(path.resolve(root, acceptance.androidUiBuild.artifact))) !== acceptance.androidUiBuild.sha256) {
  throw new Error("Android emulator acceptance APK differs from its recorded artifact");
}
const source = sourceDigest(root);
if (receipt.version !== version || receipt.sourceDigest !== source) throw new Error("Source changed after packaging; rebuild/reaccept/repackage before publishing");
if (acceptance.windowsSha256 !== receipt.windowsSha256 || acceptance.androidSha256 !== receipt.androidSha256 || acceptance.windowsNative !== "passed" || !(androidLayoutAccepted || androidEmulatorAccepted) || acceptance.windowsUpgrade !== "passed" || acceptance.checkCi !== "passed" || acceptance.sourceDigest !== source) throw new Error("Native upgrade, layout and CI acceptance receipts do not match the release");
if (execFileSync("git", ["status", "--porcelain"], { cwd: root, encoding: "utf8" }).trim()) throw new Error("Commit intended changes before publishing");
const head = execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
const runs = JSON.parse(github(["run", "list", "--repo", "while4234/renovel", "--commit", head, "--workflow", "ci.yml", "--json", "status,conclusion,headSha", "--limit", "10"], root));
if (!runs.some(run => run.headSha === head && run.status === "completed" && run.conclusion === "success")) throw new Error("The exact source commit must pass remote CI before publication");
const existing = JSON.parse(github(["release", "list", "--repo", repository, "--json", "tagName,isDraft,isPrerelease", "--limit", "100"], root));
const tag = `v${version}`;
if (existing.some(release => release.tagName === tag && !release.isDraft)) throw new Error("This version is already published; publish a higher version instead of replacing files");
for (const release of existing.filter(r => !r.isDraft && !r.isPrerelease && /^v\d+\.\d+\.\d+$/.test(r.tagName))) if (androidVersionCode(release.tagName.slice(1)) >= androidVersionCode(version)) throw new Error("Release must be newer than every published stable version");
for (const file of receipt.files) if (digest(readFileSync(path.join(output, file.name))) !== file.sha256) throw new Error(`Release asset changed: ${file.name}`);
if (!existing.some(release => release.tagName === tag)) github(["release", "create", tag, "--repo", repository, "--draft", "--title", `RENovel ${version}`, "--notes-file", path.join(output, "RELEASE_NOTES.md")], root);
github(["release", "upload", tag, "--repo", repository, "--clobber", ...receipt.files.map(file => path.join(output, file.name))], root);
const uploaded = JSON.parse(github(["api", `repos/${repository}/releases/tags/${tag}`], root));
for (const file of receipt.files) {
  const asset = uploaded.assets.find(asset => asset.name === file.name);
  if (!asset || asset.state !== "uploaded" || asset.digest !== `sha256:${file.sha256}`) throw new Error(`Uploaded asset failed verification: ${file.name}`);
}
github(["release", "edit", tag, "--repo", repository, "--draft=false", "--latest"], root);
for (const file of receipt.files) {
  const url = `https://github.com/${repository}/releases/download/${tag}/${file.name}`;
  const response = await fetch(url, { signal: AbortSignal.timeout(300_000) });
  if (!response.ok || digest(Buffer.from(await response.arrayBuffer())) !== file.sha256) throw new Error(`Published download verification failed: ${file.name}`);
}
for (const file of ["latest.json", "android-latest.json"]) {
  const response = await fetch(`https://github.com/${repository}/releases/latest/download/${file}`);
  if (!response.ok || (await response.json()).version !== version) throw new Error(`Latest endpoint does not resolve to ${version}`);
}
console.log(`Published and verified https://github.com/${repository}/releases/tag/${tag}`);
