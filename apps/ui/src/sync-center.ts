/**
 * Source marker for the static workbench synchronization extension.
 *
 * The legacy workbench is shipped as a prebuilt asset in public/workbench;
 * sync-center.js is the browser-side implementation loaded by that asset.
 * Keeping this small typed module in the source tree gives the extension a
 * stable ownership point and lets UI checks verify the public command names.
 */
export const SYNC_CENTER_ROUTE = "#/projects?view=sync";
export const SYNC_CENTER_LABEL = "同步中心";
export const SYNC_SCOPES = ["project_templates", "models", "projects"] as const;
export const SYNC_DEFAULT_SCOPES = ["projects"] as const;
export type SyncScope = typeof SYNC_SCOPES[number];
