import { readdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const assetsDir = path.join(root, "apps/ui/public/workbench/assets");

function replaceOnce(source, original, replacement, label) {
  const originalCount = source.split(original).length - 1;
  const replacementCount = source.split(replacement).length - 1;
  if (originalCount === 0 && replacementCount === 1) return source;
  if (originalCount !== 1 || replacementCount !== 0) {
    throw new Error(`${label}: expected one original or patched anchor, found ${originalCount}/${replacementCount}`);
  }
  return source.replace(original, replacement);
}

export function patchLegacyProjectStoreSource(source) {
  const original = 'e().clearProjectState(r)}else t.success||(this.error=t.error?.message||"删除项目失败")}catch(t){this.error=t instanceof Error?t.message:"删除项目失败"}finally{this.loading=!1}},clearError()';
  const replacement = 'e().clearProjectState(r);return!0}else this.error=t.error?.message||"删除项目失败"}catch(t){this.error=t instanceof Error?t.message:"删除项目失败"}finally{this.loading=!1}return!1},clearError()';
  return replaceOnce(source, original, replacement, "project deletion result");
}

export function patchLegacyProjectListSource(source) {
  return replaceOnce(source,
    'onOk:async()=>{await g.deleteProject(e.id),vt.success("已删除")}',
    'onOk:async()=>{const deleted=await g.deleteProject(e.id);deleted?vt.success("已删除"):vt.error(g.error||"删除项目失败")}',
    "project deletion feedback");
}

export function patchLegacyWizardSource(source) {
  const guarded = replaceOnce(source,
    'u=async()=>{T.value=!0;try{const h=i.modelId;',
    'u=async()=>{if(T.value)return;T.value=!0;try{const h=i.modelId;',
    "wizard creation in flight guard");
  return replaceOnce(guarded,
    'La={key:0,class:"creating-overlay"}',
    'La={key:0,class:"creating-overlay",role:"status","aria-live":"polite","aria-busy":"true"}',
    "wizard creating status");
}

export async function patchLegacyProjectLoading(directory = assetsDir) {
  const files = await readdir(directory);
  const patches = [
    [/^project-[^/]+\.js$/, patchLegacyProjectStoreSource],
    [/^ProjectList-[^/]+\.js$/, patchLegacyProjectListSource],
    [/^Wizard-[^/]+\.js$/, patchLegacyWizardSource],
  ];
  for (const [pattern, patch] of patches) {
    const matching = files.filter(file => pattern.test(file));
    if (matching.length !== 1) throw new Error(`project loading patch expected one ${pattern} bundle, found ${matching.length}`);
    const filePath = path.join(directory, matching[0]);
    const source = await readFile(filePath, "utf8");
    const patched = patch(source);
    if (patched !== source) await writeFile(filePath, patched, "utf8");
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await patchLegacyProjectLoading();
}
