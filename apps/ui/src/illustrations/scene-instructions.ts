import type { Scene } from "./types";

// The legacy wire field is a drawing draft, never the identified source evidence.
export function savedSceneInstructions(scene?: Scene): string {
  return scene?.draft?.description ?? "";
}

function storageKey(projectId: string, sceneId: string): string {
  return `renovel.illustrations.scene-instructions.v1.${encodeURIComponent(projectId)}.${encodeURIComponent(sceneId)}`;
}

export function loadSceneInstructions(projectId: string, scene?: Scene): string {
  if (!scene) return "";
  try {
    const stored = JSON.parse(localStorage.getItem(storageKey(projectId, scene.id)) ?? "null");
    if (typeof stored?.userInstructions === "string") return stored.userInstructions;
  } catch { /* The persisted server draft remains available without browser storage. */ }
  return savedSceneInstructions(scene);
}

export function cacheSceneInstructions(projectId: string, scene: Scene, userInstructions: string): void {
  try {
    const key = storageKey(projectId, scene.id);
    if (userInstructions === savedSceneInstructions(scene)) localStorage.removeItem(key);
    else localStorage.setItem(key, JSON.stringify({ userInstructions }));
  } catch { /* The current panel and workspace retain the unsaved draft in memory. */ }
}
