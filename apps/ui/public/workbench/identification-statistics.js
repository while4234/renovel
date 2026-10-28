// The compact chapter index carries counts for every chapter. Detail hydration
// must not change the result, and old revisions must never be added together.
export function identificationStatistics(chapters, resolveName = (id) => id) {
  const categories = new Map();
  for (const chapter of chapters) {
    if (!chapter.needsRewrite || chapter.stageStatus?.[3]?.ignored) continue;
    let counts = chapter.sceneCategoryCounts;
    if (!Array.isArray(counts)) {
      try {
        let reason = chapter.rewriteReason;
        if (typeof reason === "string") reason = JSON.parse(reason);
        if (Array.isArray(reason)) reason = reason[0]?.rewriteSuggestion;
        if (typeof reason === "string") reason = JSON.parse(reason);
        counts = (reason?.markers || reason?.scenes || []).map(scene => ({
          categoryId: scene.categoryId || scene.source?.categoryId || "",
          categoryName: scene.categoryName || "", count: 1,
        }));
      } catch { counts = []; }
    }
    for (const entry of counts) {
      const count = Number(entry.count);
      if (!Number.isSafeInteger(count) || count <= 0) continue;
      const name = entry.categoryName || resolveName(entry.categoryId) || entry.categoryId || "未知类别";
      categories.set(name, (categories.get(name) || 0) + count);
    }
  }
  const entries = [...categories].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  return { categories: Object.fromEntries(entries), total: entries.reduce((sum, [, count]) => sum + count, 0) };
}
