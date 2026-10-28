import type { BatchSceneOption, CharacterIndexEntry, GenerationMode, SceneCategoryCatalog } from "./types";

export interface RandomSelectionRules {
  count: number;
  maxTotal: number;
  requiredCharacterIds: string[];
  priorityIds: string[];
  templateId: string | null;
  skipIllustratedChapters: boolean;
}
export interface SelectionSummary { chapters: number; scenes: number; insufficient: number; skipped: number; illustrated: number }
export const EMPTY_CATEGORY_CATALOG: SceneCategoryCatalog = { templateId: null, categories: [] };
export const DEFAULT_RANDOM_MAX_TOTAL = 10;

export function parseSceneCount(input: string): number | null {
  if (!/^\d+$/.test(input.trim())) return null;
  const count = Number(input);
  return Number.isSafeInteger(count) && count > 0 ? count : null;
}

export function isBatchSceneSelectable(row: BatchSceneOption, mode: GenerationMode): boolean {
  return !row.locked && !row.hasAsset && !row.scene.reviewRequired
    && (mode === "image_to_image" ? row.imageToImageSelectable && row.eligibleCharacterIds.length > 0 : row.textToImageSelectable);
}

export function sortRequiredCharacters(characters: CharacterIndexEntry[]): CharacterIndexEntry[] {
  return [...characters].sort((left, right) => right.appearanceProbability - left.appearanceProbability
    || left.firstChapterOrder - right.firstChapterOrder || left.name.localeCompare(right.name, "zh-CN"));
}

export function missingRequiredCharacters(rules: RandomSelectionRules, characters: CharacterIndexEntry[]): string[] {
  const ids = new Set(characters.map(character => character.id));
  return rules.requiredCharacterIds.filter(id => !ids.has(id));
}

function chapterRows(rows: BatchSceneOption[], mode: GenerationMode, rules: RandomSelectionRules) {
  const chapters = new Map<string, BatchSceneOption[]>();
  const seen = new Set<string>();
  for (const row of [...rows].sort((left, right) => left.scene.chapterOrder - right.scene.chapterOrder)) {
    const chapterId = row.scene.source.chapterId;
    if (!chapters.has(chapterId)) chapters.set(chapterId, []);
    if (!seen.has(row.scene.id) && isBatchSceneSelectable(row, mode)
      && rules.requiredCharacterIds.every(id => row.scene.candidateCharacterIds?.includes(id))) chapters.get(chapterId)!.push(row);
    seen.add(row.scene.id);
  }
  const illustrated = new Set(rows.filter(row => rules.skipIllustratedChapters && row.hasAsset).map(row => row.scene.source.chapterId));
  for (const chapterId of illustrated) chapters.delete(chapterId);
  return { chapters, illustrated: illustrated.size };
}

function planSelection(rows: BatchSceneOption[], mode: GenerationMode, rules: RandomSelectionRules) {
  const { count, maxTotal } = rules;
  if (!Number.isSafeInteger(count) || count < 1) throw new Error("每章场景数量必须为正整数");
  if (!Number.isSafeInteger(maxTotal) || maxTotal < 1) throw new Error("本次最多生成图片数必须为正整数");
  const { chapters, illustrated } = chapterRows(rows, mode, rules);
  const summary: SelectionSummary = { chapters: 0, scenes: 0, insufficient: 0, skipped: 0, illustrated };
  const selections: { available: BatchSceneOption[]; count: number }[] = [];
  for (const available of chapters.values()) {
    if (summary.scenes >= maxTotal) break;
    if (!available.length) { summary.skipped++; continue; }
    const quota = Math.min(count, maxTotal - summary.scenes);
    const selectedCount = Math.min(quota, available.length);
    selections.push({ available, count: selectedCount });
    summary.chapters++;
    summary.scenes += selectedCount;
    if (available.length < quota) summary.insufficient++;
  }
  return { selections, summary };
}

export function selectionSummary(rows: BatchSceneOption[], mode: GenerationMode, rules: RandomSelectionRules): SelectionSummary {
  return planSelection(rows, mode, rules).summary;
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
  const { selections, summary } = planSelection(rows, mode, rules);
  const ids = new Set<string>();
  for (const { available, count } of selections) {
    let remaining = count;
    for (const categoryId of [...new Set(rules.priorityIds), null]) {
      if (!remaining) break;
      const pool = available.filter(row => !ids.has(row.scene.id) && (categoryId === null || row.scene.categoryId === categoryId));
      const chosen = sample(pool, remaining, random);
      chosen.forEach(row => ids.add(row.scene.id));
      remaining -= chosen.length;
    }
  }
  return { ids, summary };
}

export function reconcileRandomRules(rules: RandomSelectionRules, catalog: SceneCategoryCatalog): { rules: RandomSelectionRules; notice: string } {
  const changedTemplate = rules.templateId !== catalog.templateId;
  const priorityIds = changedTemplate ? [] : [...new Set(rules.priorityIds)].filter(id => catalog.categories.some(category => category.id === id));
  return { rules: { ...rules, templateId: catalog.templateId, priorityIds }, notice: rules.priorityIds.length && changedTemplate
    ? "总结模板已更换，已清空旧优先级，保留每章数量和本次总数上限。"
    : priorityIds.length !== rules.priorityIds.length ? "已移除总结模板中不存在的优先类别。" : "" };
}

const sessionRules = new Map<string, RandomSelectionRules>();
const preferenceKey = (projectId: string) => `renovel.illustrations.random-selection.v1.${projectId}`;
export function loadRandomRules(projectId: string): RandomSelectionRules {
  const fallback = sessionRules.get(projectId) ?? { count: 1, maxTotal: DEFAULT_RANDOM_MAX_TOTAL, requiredCharacterIds: [], priorityIds: [], templateId: null, skipIllustratedChapters: false };
  try { return deserializeRandomRules(localStorage.getItem(preferenceKey(projectId)), fallback); }
  catch { return fallback; }
}
export function deserializeRandomRules(serialized: string | null, fallback: RandomSelectionRules): RandomSelectionRules {
  try {
    const value = JSON.parse(serialized ?? "null");
    if (!value || !Number.isSafeInteger(value.count) || value.count < 1 || !Array.isArray(value.priorityIds)) return fallback;
    return { count: value.count, maxTotal: Number.isSafeInteger(value.maxTotal) && value.maxTotal > 0 ? value.maxTotal : DEFAULT_RANDOM_MAX_TOTAL,
      requiredCharacterIds: Array.isArray(value.requiredCharacterIds) ? [...new Set(value.requiredCharacterIds.filter((id: unknown): id is string => typeof id === "string" && id.length > 0))] as string[] : [],
      priorityIds: value.priorityIds.filter((id: unknown): id is string => typeof id === "string"), templateId: typeof value.templateId === "string" ? value.templateId : null, skipIllustratedChapters: value.skipIllustratedChapters === true };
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
