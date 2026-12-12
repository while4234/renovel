import { readFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { digest, github, repository, sourceDigest, androidVersionCode, draftReleaseId, publicationCiState, windowsUpgradeAccepted, androidAcceptanceSkipped } from "./update-release-lib.mjs";
import { giteeToken, prepareGiteeRelease, publishGiteeRelease, giteeAssetUrl, verifyAnonymousFile } from "./update-release-gitee.mjs";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const version = JSON.parse(readFileSync(path.join(root, "package.json"), "utf8")).version;
const output = path.join(root, "artifacts/private/updates", version);
const receipt = JSON.parse(readFileSync(path.join(output, "local-receipt.json"), "utf8"));
const acceptancePath = process.argv[2];
if (!acceptancePath) throw new Error("Usage: npm run release:publish -- <native-acceptance-receipt.json>");
const acceptance = JSON.parse(readFileSync(path.resolve(root, acceptancePath), "utf8"));
const allowWindowsUpgradeSkip = process.argv.includes("--allow-windows-upgrade-skip");
const allowAndroidAcceptanceSkip = process.argv.includes("--allow-android-acceptance-skip");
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
const androidAcceptanceNotRun = androidAcceptanceSkipped(acceptance, { allowUserAuthorizedSkip: allowAndroidAcceptanceSkip });
if (androidEmulatorAccepted && digest(readFileSync(path.resolve(root, acceptance.androidUiBuild.artifact))) !== acceptance.androidUiBuild.sha256) {
  throw new Error("Android emulator acceptance APK differs from its recorded artifact");
}
const source = sourceDigest(root);
if (receipt.version !== version || receipt.sourceDigest !== source) throw new Error("Source changed after packaging; rebuild/reaccept/repackage before publishing");
if (acceptance.windowsSha256 !== receipt.windowsSha256 || acceptance.androidSha256 !== receipt.androidSha256 || acceptance.windowsNative !== "passed" || !(androidLayoutAccepted || androidEmulatorAccepted || androidAcceptanceNotRun) || !windowsUpgradeAccepted(acceptance, { allowUserAuthorizedSkip: allowWindowsUpgradeSkip }) || acceptance.sourceDigest !== source) throw new Error("Native upgrade and layout acceptance receipts do not match the release");
if (acceptance.windowsUpgrade === "not_run") console.log("Windows upgrade acceptance skipped under explicit user authorization; installer was not installed.");
if (androidAcceptanceNotRun) console.log("Android acceptance skipped under explicit user authorization; signed package checks remain required.");
if (execFileSync("git", ["status", "--porcelain"], { cwd: root, encoding: "utf8" }).trim()) throw new Error("Commit intended changes before publishing");
const head = execFileSync("git", ["rev-parse", "HEAD"], { cwd: root, encoding: "utf8" }).trim();
const runs = JSON.parse(github(["run", "list", "--repo", "while4234/renovel", "--commit", head, "--workflow", "ci.yml", "--json", "status,conclusion,headSha", "--limit", "10"], root));
const ciState = publicationCiState({ runs, head, checkCi: acceptance.checkCi, allowPending: process.argv.includes("--publish-before-ci") });
if (ciState === "pending") console.log(`Publishing before CI completes; finish local and exact-commit checks after publication: ${head}`);
const existing = JSON.parse(github(["release", "list", "--repo", repository, "--json", "tagName,isDraft,isPrerelease", "--limit", "100"], root));
const tag = `v${version}`;
const alreadyPublished = existing.some(release => release.tagName === tag && !release.isDraft);
if (existing.some(release => release.tagName === tag && release.isPrerelease)) throw new Error("The GitHub tag belongs to a preview release");
for (const release of existing.filter(r => !r.isDraft && !r.isPrerelease && /^v\d+\.\d+\.\d+$/.test(r.tagName))) if (androidVersionCode(release.tagName.slice(1)) > androidVersionCode(version)) throw new Error("Release must not be older than a published stable version");
for (const file of receipt.files) if (digest(readFileSync(path.join(output, file.name))) !== file.sha256) throw new Error(`Release asset changed: ${file.name}`);
const token = giteeToken(root);
if (!existing.some(release => release.tagName === tag)) github(["release", "create", tag, "--repo", repository, "--draft", "--title", `RENovel ${version}`, "--notes-file", path.join(output, "RELEASE_NOTES.md")], root);
if (!alreadyPublished) github(["release", "upload", tag, "--repo", repository, "--clobber", ...receipt.files.map(file => path.join(output, file.name))], root);
// GitHub's tag endpoint only resolves published releases. List authenticated
// drafts, then verify by ID before making any release public.
const releasePages = JSON.parse(github(["api", "--paginate", "--slurp", `repos/${repository}/releases?per_page=100`], root));
const releaseId = alreadyPublished ? releasePages.flat().find(release => release.tag_name === tag)?.id : draftReleaseId(releasePages.flat(), tag);
const uploaded = JSON.parse(github(["api", `repos/${repository}/releases/${releaseId}`], root));
for (const file of receipt.files) {
  const asset = uploaded.assets.find(asset => asset.name === file.name);
  if (!asset || asset.state !== "uploaded" || asset.digest !== `sha256:${file.sha256}`) throw new Error(`Uploaded asset failed verification: ${file.name}`);
}
// Gitee has previews, not private release drafts. Upload and anonymously verify
// every attachment while prerelease=true; clients explicitly ignore previews.
const giteeRelease = await prepareGiteeRelease(token, receipt, output);
if (!alreadyPublished) github(["release", "edit", tag, "--repo", repository, "--draft=false", "--latest"], root);
await publishGiteeRelease(token, giteeRelease);
for (const file of receipt.files) {
  const url = `https://github.com/${repository}/releases/download/${tag}/${file.name}`;
  await verifyAnonymousFile(url, file.sha256, ["github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com"]);
  await verifyAnonymousFile(giteeAssetUrl(version, file.name), file.sha256, ["gitee.com", "foruda.gitee.com"]);
}
for (const file of ["latest.json", "android-latest.json"]) {
  const response = await fetch(`https://github.com/${repository}/releases/latest/download/${file}`);
  if (!response.ok || (await response.json()).version !== version) throw new Error(`Latest endpoint does not resolve to ${version}`);
}
const giteePublic = await fetch("https://gitee.com/api/v5/repos/RondleLiu/renovel-releases/releases?per_page=20", { signal: AbortSignal.timeout(30_000) });
if (!giteePublic.ok || !(await giteePublic.json()).some(release => release.tag_name === tag && release.prerelease === false)) throw new Error("Gitee stable discovery endpoint does not contain the published release");
console.log(`Published and verified GitHub and Gitee: ${tag}`);
