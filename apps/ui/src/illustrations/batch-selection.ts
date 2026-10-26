import type { BatchSceneOption, GenerationMode, SceneCategoryCatalog } from "./types";

export interface RandomSelectionRules { count: number; priorityIds: string[]; templateId: string | null; skipIllustratedChapters: boolean }
export interface SelectionSummary { chapters: number; scenes: number; insufficient: number; skipped: number; illustrated: number }
export const EMPTY_CATEGORY_CATALOG: SceneCategoryCatalog = { templateId: null, categories: [] };

export function parseSceneCount(input: string): number | null {
  if (!/^\d+$/.test(input.trim())) return null;
  const count = Number(input);
  return Number.isSafeInteger(count) && count > 0 ? count : null;
}

export function isBatchSceneSelectable(row: BatchSceneOption, mode: GenerationMode): boolean {
  return !row.locked && !row.hasAsset && !row.scene.reviewRequired
    && (mode === "image_to_image" ? row.imageToImageSelectable && row.eligibleCharacterIds.length > 0 : row.textToImageSelectable);
}

function chapterRows(rows: BatchSceneOption[], mode: GenerationMode, skipIllustratedChapters: boolean) {
  const chapters = new Map<string, BatchSceneOption[]>();
  const seen = new Set<string>();
  for (const row of rows) {
    const chapterId = row.scene.source.chapterId;
    if (!chapters.has(chapterId)) chapters.set(chapterId, []);
    if (!seen.has(row.scene.id) && isBatchSceneSelectable(row, mode)) chapters.get(chapterId)!.push(row);
    seen.add(row.scene.id);
  }
  const illustrated = new Set(rows.filter(row => skipIllustratedChapters && row.hasAsset).map(row => row.scene.source.chapterId));
  for (const chapterId of illustrated) chapters.delete(chapterId);
  return { chapters, illustrated: illustrated.size };
}

export function selectionSummary(rows: BatchSceneOption[], mode: GenerationMode, count: number, skipIllustratedChapters = false): SelectionSummary {
  const { chapters, illustrated } = chapterRows(rows, mode, skipIllustratedChapters);
  const result: SelectionSummary = { chapters: 0, scenes: 0, insufficient: 0, skipped: 0, illustrated };
  for (const available of chapters.values()) {
    if (!available.length) { result.skipped++; continue; }
    result.chapters++;
    result.scenes += Math.min(count, available.length);
    if (available.length < count) result.insufficient++;
  }
  return result;
}

function sample(rows: BatchSceneOption[], count: number, random: () => number): BatchSceneOption[] {
  const pool = [...rows];
  for (let i = 0; i < Math.min(count, pool.length); i++) {
    const index = i + Math.floor(random() * (pool.length - i));
    [pool[i], pool[index]] = [pool[index], pool[i]];
  }
  return pool.slice(0, count);
}

export function selectRandomScenes(rows: BatchSceneOption[], mode: GenerationMode, rules: RandomSelectionRules, random = Math.random): { ids: Set<string>; summary: SelectionSummary } {
  if (!Number.isSafeInteger(rules.count) || rules.count < 1) throw new Error("每章场景数量必须为正整数");
  const ids = new Set<string>();
  for (const available of chapterRows(rows, mode, rules.skipIllustratedChapters).chapters.values()) {
    let remaining = Math.min(rules.count, available.length);
    for (const categoryId of [...new Set(rules.priorityIds), null]) {
      if (!remaining) break;
      const pool = available.filter(row => !ids.has(row.scene.id) && (categoryId === null || row.scene.categoryId === categoryId));
      const chosen = sample(pool, remaining, random);
      chosen.forEach(row => ids.add(row.scene.id));
      remaining -= chosen.length;
    }
  }
  return { ids, summary: selectionSummary(rows, mode, rules.count, rules.skipIllustratedChapters) };
}

export function reconcileRandomRules(rules: RandomSelectionRules, catalog: SceneCategoryCatalog): { rules: RandomSelectionRules; notice: string } {
  const changedTemplate = rules.templateId !== catalog.templateId;
  const priorityIds = changedTemplate ? [] : [...new Set(rules.priorityIds)].filter(id => catalog.categories.some(category => category.id === id));
  return { rules: { ...rules, templateId: catalog.templateId, priorityIds }, notice: rules.priorityIds.length && changedTemplate
    ? "总结模板已更换，已清空旧优先级，保留每章数量。"
    : priorityIds.length !== rules.priorityIds.length ? "已移除总结模板中不存在的优先类别。" : "" };
}

const sessionRules = new Map<string, RandomSelectionRules>();
const preferenceKey = (projectId: string) => `renovel.illustrations.random-selection.v1.${projectId}`;
export function loadRandomRules(projectId: string): RandomSelectionRules {
  const fallback = sessionRules.get(projectId) ?? { count: 1, priorityIds: [], templateId: null, skipIllustratedChapters: false };
  try {
    const value = JSON.parse(localStorage.getItem(preferenceKey(projectId)) ?? "null");
    if (!value || !Number.isSafeInteger(value.count) || value.count < 1 || !Array.isArray(value.priorityIds)) return fallback;
    return { count: value.count, priorityIds: value.priorityIds.filter((id: unknown): id is string => typeof id === "string"), templateId: typeof value.templateId === "string" ? value.templateId : null, skipIllustratedChapters: value.skipIllustratedChapters === true };
  } catch { return fallback; }
}
export function saveRandomRules(projectId: string, rules: RandomSelectionRules): void {
  sessionRules.set(projectId, rules);
  try { localStorage.setItem(preferenceKey(projectId), JSON.stringify(rules)); }
  catch { /* Keep the successfully applied rules for this session. */ }
}

export function sceneParticipants(rows: BatchSceneOption[], selected: Set<string>, previous: Record<string, string[]>): Record<string, string[]> {
  const next = { ...previous };
  for (const row of rows) {
    if (!selected.has(row.scene.id)) continue;
    const retained = previous[row.scene.id]?.filter(id => row.eligibleCharacterIds.includes(id));
    next[row.scene.id] = retained?.length ? retained : [...row.eligibleCharacterIds];
  }
  return next;
}
