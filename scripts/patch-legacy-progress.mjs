import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const assetPath = path.join(root, "apps", "ui", "public", "workbench", "assets", "Progress-DLX7DR-T.js");
const source = await readFile(assetPath, "utf8");

const original = "Ee=S(()=>g.value?.currentStage||k.EXTRACT_BOOK),wt=S(()=>a.value?Ve(a.value):null),Et=S(()=>{if(a.value!==Ee.value||u.value||g.value?.status===Y.COMPLETED)return!1;const M=Ve(a.value);return!(M.percentage===100&&M.total>0)}),It=S(()=>u.value),St=S(()=>!a.value||u.value||a.value>=k.MERGE_BOOK?!1:a.value<Ee.value||a.value===Ee.value&&g.value?.status===Y.COMPLETED),bt=S(()=>{";
const replacement = "Ee=S(()=>g.value?.currentStage||k.EXTRACT_BOOK),wt=S(()=>a.value?Ve(a.value):null),Rt=S(()=>a.value===k.REWRITE&&Re.value.some(fe=>fe.needsRewrite&&isQualityTooShort(g.value,fe))),Et=S(()=>{if(a.value!==Ee.value||u.value||g.value?.status===Y.COMPLETED)return!1;const M=Ve(a.value);return Rt.value||!(M.percentage===100&&M.total>0)}),It=S(()=>u.value),St=S(()=>{if(!a.value||u.value||a.value>=k.MERGE_BOOK||Rt.value)return!1;const M=Ve(a.value);return a.value<Ee.value||a.value===Ee.value&&(g.value?.status===Y.COMPLETED||M.percentage===100&&M.total>0)}),bt=S(()=>{";

if (source.includes(replacement)) process.exit(0);
if (!source.includes(original)) {
  throw new Error("legacy Progress asset is not at the expected revision");
}
const patched = source.replace(original, replacement);
if (patched === source) throw new Error("legacy Progress asset patch made no change");
await writeFile(assetPath, patched, "utf8");
