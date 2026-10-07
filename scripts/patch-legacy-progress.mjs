import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const assetPath = path.join(root, "apps", "ui", "public", "workbench", "assets", "Progress-DLX7DR-T.js");
const cssAssetPath = path.join(root, "apps", "ui", "public", "workbench", "assets", "Progress-BU3DqSiX.css");
const source = await readFile(assetPath, "utf8");

const patches = [
  {
    name: "merge output reader marker",
    original: 'w("div",gn,[E.value?',
    replacement: 'w("div",{class:"stage-container","data-renovel-reading-view":"merge"},[E.value?',
  },
  {
    name: "quality-aware rewrite buttons",
    original: "Ee=S(()=>g.value?.currentStage||k.EXTRACT_BOOK),wt=S(()=>a.value?Ve(a.value):null),Et=S(()=>{if(a.value!==Ee.value||u.value||g.value?.status===Y.COMPLETED)return!1;const M=Ve(a.value);return!(M.percentage===100&&M.total>0)}),It=S(()=>u.value),St=S(()=>!a.value||u.value||a.value>=k.MERGE_BOOK?!1:a.value<Ee.value||a.value===Ee.value&&g.value?.status===Y.COMPLETED),bt=S(()=>{",
    replacement: "Ee=S(()=>g.value?.currentStage||k.EXTRACT_BOOK),wt=S(()=>a.value?Ve(a.value):null),Rt=S(()=>a.value===k.REWRITE&&Re.value.some(fe=>fe.needsRewrite&&isQualityTooShort(g.value,fe))),Et=S(()=>{if(a.value!==Ee.value||u.value||g.value?.status===Y.COMPLETED)return!1;const M=Ve(a.value);return Rt.value||!(M.percentage===100&&M.total>0)}),It=S(()=>u.value),St=S(()=>{if(!a.value||u.value||a.value>=k.MERGE_BOOK||Rt.value)return!1;const M=Ve(a.value);return a.value<Ee.value||a.value===Ee.value&&(g.value?.status===Y.COMPLETED||M.percentage===100&&M.total>0)}),bt=S(()=>{",
  },
  {
    name: "merge-stage rollback visibility",
    original: "bt=S(()=>{if(!a.value||u.value||a.value>=k.MERGE_BOOK)return!1;const V=g.value?.status===Y.COMPLETED&&(g.value?.currentStage??k.COMPLETED)===k.COMPLETED?k.MERGE_BOOK:Ee.value;return a.value<V})",
    replacement: "bt=S(()=>{if(!a.value||u.value)return!1;const V=g.value?.status===Y.COMPLETED&&(g.value?.currentStage??k.COMPLETED)===k.COMPLETED?k.MERGE_BOOK:Ee.value;return a.value===k.MERGE_BOOK&&V===k.MERGE_BOOK||a.value<V})",
  },
  {
    name: "merge-stage rollback target",
    original: 'W=()=>{a.value&&Pe.confirm({title:"确认重新执行",content:`确定要从阶段 ${a.value} 重新开始吗？这将清除后续阶段的所有数据。`,okText:"确定",cancelText:"取消",onOk:async()=>{try{await E.gotoStage(l.value,a.value,!0),await E.fetchStatus(l.value),z.success("已重置到指定阶段")}catch(M){z.error("操作失败: "+(M instanceof Error?M.message:"未知错误"))}}})}',
    replacement: 'W=()=>{const M=a.value===k.MERGE_BOOK?k.REWRITE:a.value,V=["","书籍拆分","内容总结","识别待处理","AI改写","合并输出"][M]||`阶段 ${M}`;M&&Pe.confirm({title:`确认回退到${V}`,content:`确定要回退到${V}重新执行吗？这将清除该阶段之后的数据。`,okText:"确认回退",cancelText:"取消",onOk:async()=>{try{await E.gotoStage(l.value,M,!0),await E.fetchStatus(l.value),z.success(`已回退到${V}`)}catch(ae){z.error("操作失败: "+(ae instanceof Error?ae.message:"未知错误"))}}})}',
  },
  {
    name: "visible rollback button label",
    original: 'c.showRestartButton?(p(),ee(T,{key:0,content:"回到当前阶段",position:"top","popup-delay":500},{default:X(()=>[e("button",{class:"action-btn warning",onClick:I[2]||(I[2]=R=>N.$emit("restart"))},[D(A(ct),{size:16})])]),_:1})):U("",!0)',
    replacement: 'c.showRestartButton?(p(),ee(T,{key:0,content:c.selectedStage===k.MERGE_BOOK?"回退到AI改写":"回退到此阶段",position:"top","popup-delay":500},{default:X(()=>[e("button",{class:"action-btn-main warning","aria-label":c.selectedStage===k.MERGE_BOOK?"回退到AI改写":"回退到此阶段",onClick:I[2]||(I[2]=R=>N.$emit("restart"))},[D(A(ct),{size:14}),e("span",null,c.selectedStage===k.MERGE_BOOK?"回退到AI改写":"回退到此阶段",1)],8,["aria-label"])]),_:1},8,["content"])):U("",!0)',
  },
];

let patched = source;
let changed = false;
for (const patch of patches) {
  if (patched.includes(patch.replacement)) continue;
  if (!patched.includes(patch.original)) {
    throw new Error(`legacy Progress asset is not at the expected revision (${patch.name})`);
  }
  patched = patched.replace(patch.original, patch.replacement);
  changed = true;
}

if (changed) await writeFile(assetPath, patched, "utf8");

// Vite lazy-loads the legacy progress CSS after mobile.css. The parity rules
// appended to this chunk therefore need an explicit portrait override: the
// fixed desktop flex basis can otherwise let the timeline spill into the
// chapter-navigation header on narrow Android screens. Keep this patch here
// so every UI build reproduces the same mobile layout without touching the
// shared mobile compatibility layer.
const mobileTimelineMarker = "/* RENovel Android portrait progress timeline */";
let css = await readFile(cssAssetPath, "utf8");
if (!css.includes(mobileTimelineMarker)) {
  if (!css.includes(".progress-stage-indicator[data-v-926598be]")) {
    throw new Error("legacy Progress CSS is not at the expected revision (portrait timeline)");
  }

  css += `

${mobileTimelineMarker}
@media (max-width: 768px) {
  .pipeline-header[data-v-f1c28e26] {
    flex: 0 0 auto !important;
    height: auto !important;
    min-height: 0 !important;
  }

  .stage-indicator-compact[data-v-f1c28e26] {
    box-sizing: border-box !important;
    width: 100% !important;
    max-width: 100% !important;
    min-width: 0 !important;
  }

  .progress-stage-indicator[data-v-926598be] {
    box-sizing: border-box !important;
    width: 100% !important;
    height: 64px !important;
    min-height: 64px !important;
  }

  .stages-wrapper[data-v-926598be] {
    height: 64px !important;
  }
}
`;
  await writeFile(cssAssetPath, css, "utf8");
}
