import type { Workspace } from "./types";

export interface SceneAssetTarget {
  projectId: string;
  batchId: string;
  chapterId: string;
  sceneId: string;
  assetId: string;
  scrollTop: number;
}

export function locateSceneAsset(workspace: Workspace, target: SceneAssetTarget) {
  const scene = workspace.scenes.find(item => item.id === target.sceneId && item.source.chapterId === target.chapterId);
  if (!scene) throw new Error("此场景已不存在，请刷新生成进度后重试。");
  const asset = workspace.assets.find(item => item.id === target.assetId && item.projectId === target.projectId && item.purpose === "scene" && item.targetId === scene.id);
  if (!asset) throw new Error("此插图已不存在或尚未读取成功，请刷新后重试。");
  const chapterScenes = workspace.scenes.filter(item => item.source.chapterId === target.chapterId);
  return { scene, scenePage: Math.floor(chapterScenes.findIndex(item => item.id === scene.id) / 5) + 1 };
}
