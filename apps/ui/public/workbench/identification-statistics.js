// The compact chapter index carries counts for every chapter. Detail hydration
// must not change the result, and old revisions must never be added together.
function parseReason(value) {
  try {
    let reason = typeof value === "string" ? JSON.parse(value) : value;
    if (Array.isArray(reason)) reason = reason[0]?.rewriteSuggestion;
    if (typeof reason === "string") reason = JSON.parse(reason);
    return reason && typeof reason === "object" && !Array.isArray(reason) ? reason : {};
  } catch {
    return {};
  }
}

function categoryId(entry) {
  return String(entry?.categoryId ?? entry?.category_id ?? entry?.id ?? "").trim();
}

function categoryName(entry) {
  return String(entry?.categoryName ?? entry?.category_name ?? entry?.name ?? entry?.label ?? "").trim();
}

function reasonCategoryNames(reason) {
  const names = new Map();
  const map = reason.categoryMap ?? reason.category_map;
  if (map && typeof map === "object" && !Array.isArray(map)) {
    for (const [id, name] of Object.entries(map)) {
      const normalized = typeof name === "object" && name !== null
        ? categoryName(name)
        : String(name ?? "").trim();
      if (normalized && normalized !== String(id).trim()) names.set(String(id).trim(), normalized);
    }
  }
  if (Array.isArray(reason.categories)) {
    for (const category of reason.categories) {
      const id = categoryId(category);
      const name = categoryName(category);
      if (id && name) names.set(id, name);
    }
  }
  const markers = Array.isArray(reason.markers) ? reason.markers : [];
  const scenes = Array.isArray(reason.scenes) ? reason.scenes : [];
  for (const scene of [...markers, ...scenes]) {
    const id = categoryId(scene) || categoryId(scene?.source);
    const name = categoryName(scene);
    if (id && name && name !== id && !names.has(id)) names.set(id, name);
  }
  return names;
}

export function identificationStatistics(chapters, resolveName = (id) => id) {
  const categories = new Map();
  for (const chapter of chapters) {
    if (!chapter.needsRewrite || chapter.stageStatus?.[3]?.ignored) continue;
    const reason = parseReason(chapter.rewriteReason);
    const mappedNames = reasonCategoryNames(reason);
    let counts = chapter.sceneCategoryCounts;
    if (!Array.isArray(counts)) {
      const markers = Array.isArray(reason.markers) ? reason.markers : [];
      const scenes = Array.isArray(reason.scenes) ? reason.scenes : [];
      counts = [...markers, ...scenes].map(scene => ({
        categoryId: categoryId(scene) || categoryId(scene?.source),
        categoryName: categoryName(scene), count: 1,
      }));
    }
    for (const entry of counts) {
      const count = Number(entry.count);
      if (!Number.isSafeInteger(count) || count <= 0) continue;
      const id = categoryId(entry);
      const explicitName = categoryName(entry);
      const name = (explicitName && explicitName !== id ? explicitName : "")
        || mappedNames.get(id)
        || resolveName(id)
        || explicitName
        || id
        || "未知类别";
      categories.set(name, (categories.get(name) || 0) + count);
    }
  }
  const entries = [...categories].sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
  return { categories: Object.fromEntries(entries), total: entries.reduce((sum, [, count]) => sum + count, 0) };
}
