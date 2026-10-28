import type { IllustrationBatch } from "./types";

type BatchCounts = { purpose?: string; total: number; skipped?: number; succeeded: number; failed: number; cancelled: number };

export function generationProgress(batch: BatchCounts) {
  const total = Math.max(0, batch.total - (batch.purpose === "character" ? batch.skipped ?? 0 : 0));
  const processed = batch.succeeded + batch.failed + batch.cancelled;
  return { total, processed, remaining: Math.max(0, total - processed) };
}

export function generatedCharacterItems(batch: IllustrationBatch | null) {
  return (batch?.characterItems ?? []).filter(item => item.status !== "skipped");
}
