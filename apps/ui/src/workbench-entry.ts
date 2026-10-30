/** Preserve supported Workbench deep links when entering through its host. */
export function workbenchEntry(hash: string, webImport = false): string {
  const allowed = /^#\/(?:projects(?:\?view=(?:settings|sync))?|settings|model-management|prompt-management)$/;
  const version = webImport ? "20261030-web-parity" : "20261027-merge-config";
  const route = webImport && hash === "#/settings" ? "#/projects?view=settings" : hash;
  return "/workbench/index.html?v=" + version + (allowed.test(route) ? route : "");
}
