import packageMetadata from "../package.json";

/** Preserve supported Workbench deep links when entering through its host. */
export function workbenchEntry(hash: string, webImport = false): string {
  const allowed = /^#\/(?:projects(?:\?view=(?:settings|sync))?|settings|model-management|prompt-management)$/;
  const version = `${packageMetadata.version}-${webImport ? "web" : "native"}`;
  const route = webImport && hash === "#/settings" ? "#/projects?view=settings" : hash;
  return "/workbench/index.html?v=" + version + (allowed.test(route) ? route : "");
}
