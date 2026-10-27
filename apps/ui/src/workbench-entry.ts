/** Preserve supported Workbench deep links when entering through its host. */
export function workbenchEntry(hash: string): string {
  const allowed = /^#\/(?:projects(?:\?view=(?:settings|sync))?|settings|model-management|prompt-management)$/;
  return "/workbench/index.html?v=20261027-merge-config" + (allowed.test(hash) ? hash : "");
}
