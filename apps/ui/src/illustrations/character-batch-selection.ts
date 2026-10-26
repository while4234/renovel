import type { BatchCharacterOption, GenerationMode, StyleId } from "./types";

export const CHARACTER_BATCH_PAGE_SIZE = 10;
export function parseAppearanceThreshold(value: string): number | null {
  const text = value.trim();
  if (!/^\d{1,3}(?:\.\d{1,2})?$/.test(text)) return null;
  const [whole, fraction = ""] = text.split(".");
  const basisPoints = Number(whole) * 100 + Number(fraction.padEnd(2, "0"));
  return basisPoints <= 10_000 ? basisPoints : null;
}
export function characterHasStyle(row: BatchCharacterOption, style: StyleId): boolean {
  return row.portraits.some(asset => asset.originStyleGroup === style);
}
export function pendingCharacterStyles(row: BatchCharacterOption, styles: StyleId[], skipExisting: boolean): StyleId[] {
  return styles.filter(style => !skipExisting || !characterHasStyle(row, style));
}
export function characterUnavailableReason(row: BatchCharacterOption, mode: GenerationMode, styles: StyleId[], skipExisting: boolean): string {
  if (mode === "image_to_image") {
    if (!row.portraits.length) return "没有可用立绘，请先上传或生成";
    return row.activeStyleIds.includes(null) ? "图生图任务进行中或待核查" : "";
  }
  return pendingCharacterStyles(row, styles, skipExisting).some(style => row.activeStyleIds.includes(style)) ? "所选风格有任务进行中或待核查" : "";
}
export function selectByAppearance(rows: BatchCharacterOption[], basisPoints: number, eligible: (row: BatchCharacterOption) => boolean): Set<string> {
  return new Set(rows.filter(row => eligible(row) && row.character.summarizedChapters > 0
    && row.character.appearanceChapters * 10_000 >= basisPoints * row.character.summarizedChapters).map(row => row.character.id));
}
export function characterBatchSummary(rows: BatchCharacterOption[], selected: Set<string>, mode: GenerationMode, styles: StyleId[], skipExisting: boolean) {
  const chosen = rows.filter(row => selected.has(row.character.id));
  const total = chosen.length * (mode === "text_to_image" ? styles.length : 1);
  const skipped = mode === "text_to_image" ? chosen.reduce((count, row) => count + styles.length - pendingCharacterStyles(row, styles, skipExisting).length, 0) : 0;
  const skippedCharacters = mode === "text_to_image" && styles.length ? chosen.filter(row => !pendingCharacterStyles(row, styles, skipExisting).length).length : 0;
  return { characters: chosen.length, total, skipped, skippedCharacters, pending: total - skipped };
}
export function reconcileCharacterReferences(rows: BatchCharacterOption[], previous: Record<string, string>): Record<string, string> {
  return Object.fromEntries(rows.map(row => {
    const existing = previous[row.character.id];
    const primary = row.character.primaryPortraitAssetId;
    return [row.character.id, row.portraits.some(asset => asset.id === existing) ? existing : row.portraits.some(asset => asset.id === primary) ? primary! : ""];
  }));
}
