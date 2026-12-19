import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const assetPath = path.join(root, "apps", "ui", "public", "workbench", "assets", "Progress-DLX7DR-T.js");
const cssAssetPath = path.join(root, "apps", "ui", "public", "workbench", "assets", "Progress-BU3DqSiX.css");
const pipelineAssetPath = path.join(root, "apps", "ui", "public", "workbench", "assets", "pipeline-CB9O-Iho.js");
const projectAssetPath = path.join(root, "apps", "ui", "public", "workbench", "assets", "project-CxYZdS6r.js");
const projectDialogAssetPath = path.join(root, "apps", "ui", "public", "workbench", "assets", "ProjectEditDialog-HBPVTwhR.js");
const source = await readFile(assetPath, "utf8");

const patches = [
  {
    name: "quality retry uses persisted status without compact text",
    alreadyPatched: 'function isQualityTooShort(c,r){if(!r)return!1;const h=r.stageStatus?.[4],m=String(h?.qualityStatus||r.qualityStatus||"").toLowerCase();if(m)return m==="too_short";if(!r.rewrittenContent)return!1;',
    original: 'function isQualityTooShort(c,r){if(!r||!r.rewrittenContent)return!1;const h=r.stageStatus?.[4],m=String(h?.qualityStatus||"").toLowerCase();if(m)return m==="too_short";',
    replacement: 'function isQualityTooShort(c,r){if(!r)return!1;const h=r.stageStatus?.[4],m=String(h?.qualityStatus||r.qualityStatus||"").toLowerCase();if(m)return m==="too_short";if(!r.rewrittenContent)return!1;',
  },
  {
    name: "quality retry uses the 70 percent threshold",
    alreadyPatched: 'return t<Math.ceil(e*.7)}',
    original: 'return t<e}',
    replacement: 'return t<Math.ceil(e*.7)}',
  },
  {
    name: "rewrite statistics use compact publication metadata",
    alreadyPatched: 'status===x.COMPLETED&&(!!g.rewrittenContent||g.rewriteTextAvailable===!0):!1',
    alreadyPatchedAlternatives: ['status===x.COMPLETED&&(!!Be.rewrittenContent||Be.rewriteTextAvailable===!0):!1'],
    original: 'status===x.COMPLETED&&!!g.rewrittenContent:!1',
    replacement: 'status===x.COMPLETED&&(!!g.rewrittenContent||g.rewriteTextAvailable===!0):!1',
  },
  {
    name: "automatic paused stages remain navigable",
    alreadyPatched: 'h.project?.defaultMode==="auto"&&a.value!==Y.RUNNING&&s.value>=k.SUMMARIZE&&u.stage<k.MERGE_BOOK',
    original: 'h.isRunning||s.value>=u.stage:!1}',
    replacement: 'h.isRunning||s.value>=u.stage||h.project?.defaultMode==="auto"&&a.value!==Y.RUNNING&&s.value>=k.SUMMARIZE&&u.stage<k.MERGE_BOOK:!1}',
  },
  {
    name: "rewrite action follows selected stage",
    alreadyPatched: 'n=S(()=>r.isManualMode||r.selectedStage===k.REWRITE||r.currentStage===k.REWRITE)',
    original: 'n=S(()=>r.isManualMode?!0:r.currentStage===k.REWRITE)',
    replacement: 'n=S(()=>r.isManualMode||r.selectedStage===k.REWRITE||r.currentStage===k.REWRITE)',
  },
  {
    name: "merge output reader marker",
    alreadyPatched: 'data-renovel-reading-view:"merge"',
    original: 'w("div",gn,[E.value?',
    replacement: 'w("div",{class:"stage-container","data-renovel-reading-view":"merge"},[E.value?',
  },
  {
    name: "quality-aware rewrite buttons",
    alreadyPatched: "Rt=S(()=>a.value===k.REWRITE&&Re.value.some(fe=>fe.needsRewrite&&isQualityTooShort(g.value,fe)))",
    original: "Ee=S(()=>g.value?.currentStage||k.EXTRACT_BOOK),wt=S(()=>a.value?Ve(a.value):null),Et=S(()=>{if(a.value!==Ee.value||u.value||g.value?.status===Y.COMPLETED)return!1;const M=Ve(a.value);return!(M.percentage===100&&M.total>0)}),It=S(()=>u.value),St=S(()=>!a.value||u.value||a.value>=k.MERGE_BOOK?!1:a.value<Ee.value||a.value===Ee.value&&g.value?.status===Y.COMPLETED),bt=S(()=>{",
    replacement: "Ee=S(()=>g.value?.currentStage||k.EXTRACT_BOOK),wt=S(()=>a.value?Ve(a.value):null),Rt=S(()=>a.value===k.REWRITE&&Re.value.some(fe=>fe.needsRewrite&&isQualityTooShort(g.value,fe))),Et=S(()=>{if(a.value!==Ee.value||u.value||g.value?.status===Y.COMPLETED)return!1;const M=Ve(a.value);return Rt.value||!(M.percentage===100&&M.total>0)}),It=S(()=>u.value),St=S(()=>{if(!a.value||u.value||a.value>=k.MERGE_BOOK||Rt.value)return!1;const M=Ve(a.value);return a.value<Ee.value||a.value===Ee.value&&(g.value?.status===Y.COMPLETED||M.percentage===100&&M.total>0)}),bt=S(()=>{",
  },
  {
    name: "rewrite batch counts terminal failures",
    alreadyPatched: 'case k.REWRITE:{const fe=ae.filter(Be=>Be.needsRewrite),pe=fe.filter(Be=>{const qe=',
    original: 'case k.REWRITE:{const fe=ae.filter(Be=>Be.needsRewrite),pe=fe.filter(Be=>Be.stageStatus?.[k.REWRITE]?.status===x.COMPLETED).length;ue=pe;const Ce=fe.length;const activeTitles=E.activeChapterTitlesByProject?.[l.value]||[];ce=activeTitles.length?`${pe}/${Ce} · ${activeTitles.join("、")}`:`${pe}/${Ce}`;const Rt=Ce>0?Math.round(pe/Ce*100):0;return{completed:pe,total:Ce,percentage:Rt,label:ce}}case k.MERGE_BOOK:',
    replacement: 'case k.REWRITE:{const fe=ae.filter(Be=>Be.needsRewrite),pe=fe.filter(Be=>{const qe=Be.stageStatus?.[k.REWRITE]?.status;return qe===x.COMPLETED||qe===x.ERROR||qe==="failed"||qe==="cancelled"||qe==="stale"}).length;ue=pe;const Ce=fe.length;const activeTitles=E.activeChapterTitlesByProject?.[l.value]||[];ce=activeTitles.length?`${pe}/${Ce} · ${activeTitles.join("、")}`:`${pe}/${Ce}`;const Rt=Ce>0?Math.round(pe/Ce*100):0;return{completed:pe,total:Ce,percentage:Rt,label:ce}}case k.MERGE_BOOK:',
  },
  {
    name: "rewrite terminal failures allow merge",
    alreadyPatched: "Wt=S(()=>a.value===k.REWRITE&&Re.value.filter(fe=>fe.needsRewrite).every(",
    original: 'Ee=S(()=>g.value?.currentStage||k.EXTRACT_BOOK),wt=S(()=>a.value?Ve(a.value):null),Rt=S(()=>a.value===k.REWRITE&&Re.value.some(fe=>fe.needsRewrite&&isQualityTooShort(g.value,fe))),Et=S(()=>{if(a.value!==Ee.value||u.value||g.value?.status===Y.COMPLETED)return!1;const M=Ve(a.value);return Rt.value||!(M.percentage===100&&M.total>0)}),It=S(()=>u.value),St=S(()=>{if(!a.value||u.value||a.value>=k.MERGE_BOOK||Rt.value)return!1;const M=Ve(a.value);return a.value<Ee.value||a.value===Ee.value&&(g.value?.status===Y.COMPLETED||M.percentage===100&&M.total>0)}),bt=S(()=>{',
    replacement: 'Ee=S(()=>g.value?.currentStage||k.EXTRACT_BOOK),wt=S(()=>a.value?Ve(a.value):null),Rt=S(()=>a.value===k.REWRITE&&Re.value.some(fe=>fe.needsRewrite&&isQualityTooShort(g.value,fe))),Wt=S(()=>a.value===k.REWRITE&&Re.value.filter(fe=>fe.needsRewrite).every(fe=>{const pe=fe.stageStatus?.[4]?.status;return pe===x.COMPLETED||pe===x.ERROR||pe==="failed"||pe==="cancelled"||pe==="stale"})),Et=S(()=>{if(a.value!==Ee.value||u.value||g.value?.status===Y.COMPLETED)return!1;const M=Ve(a.value);return !Wt.value&&!(M.percentage===100&&M.total>0)}),It=S(()=>u.value),St=S(()=>{if(!a.value||u.value||a.value>=k.MERGE_BOOK)return!1;const M=Ve(a.value);return a.value<Ee.value||a.value===Ee.value&&(g.value?.status===Y.COMPLETED||M.percentage===100&&M.total>0||Wt.value)}),bt=S(()=>{',
  },
  {
    name: "separate technical failure count from quality-short count",
    alreadyPatched: "!isQualityTooShort(h.currentProject,g)&&g.stageStatus?.[4]?.status===x.ERROR",
    alreadyPatchedAlternatives: ["!isQualityTooShort(h.currentProject,Be)&&Be.stageStatus?.[4]?.status===x.ERROR"],
    original: "t=S(()=>h.currentChapters.filter(g=>g.needsRewrite?g.stageStatus?.[4]?.status===x.ERROR:!1).length)",
    replacement: "t=S(()=>h.currentChapters.filter(g=>g.needsRewrite&&!isQualityTooShort(h.currentProject,g)&&g.stageStatus?.[4]?.status===x.ERROR).length)",
  },
  {
    name: "merge-stage rollback visibility",
    alreadyPatched: "a.value===k.MERGE_BOOK&&V===k.MERGE_BOOK||a.value<V",
    original: "bt=S(()=>{if(!a.value||u.value||a.value>=k.MERGE_BOOK)return!1;const V=g.value?.status===Y.COMPLETED&&(g.value?.currentStage??k.COMPLETED)===k.COMPLETED?k.MERGE_BOOK:Ee.value;return a.value<V})",
    replacement: "bt=S(()=>{if(!a.value||u.value)return!1;const V=g.value?.status===Y.COMPLETED&&(g.value?.currentStage??k.COMPLETED)===k.COMPLETED?k.MERGE_BOOK:Ee.value;return a.value===k.MERGE_BOOK&&V===k.MERGE_BOOK||a.value<V})",
  },
  {
    name: "merge-stage rollback target",
    alreadyPatched: "const M=a.value===k.MERGE_BOOK?k.REWRITE",
    original: 'W=()=>{a.value&&Pe.confirm({title:"确认重新执行",content:`确定要从阶段 ${a.value} 重新开始吗？这将清除后续阶段的所有数据。`,okText:"确定",cancelText:"取消",onOk:async()=>{try{await E.gotoStage(l.value,a.value,!0),await E.fetchStatus(l.value),z.success("已重置到指定阶段")}catch(M){z.error("操作失败: "+(M instanceof Error?M.message:"未知错误"))}}})}',
    replacement: 'W=()=>{const M=a.value===k.MERGE_BOOK?k.REWRITE:a.value,V=["","书籍拆分","内容总结","识别待处理","AI改写","合并输出"][M]||`阶段 ${M}`;M&&Pe.confirm({title:`确认回退到${V}`,content:`确定要回退到${V}重新执行吗？这将清除该阶段之后的数据。`,okText:"确认回退",cancelText:"取消",onOk:async()=>{try{await E.gotoStage(l.value,M,!0),await E.fetchStatus(l.value),z.success(`已回退到${V}`)}catch(ae){z.error("操作失败: "+(ae instanceof Error?ae.message:"未知错误"))}}})}',
  },
  {
    name: "visible rollback button label",
    alreadyPatched: 'class:"action-btn-main warning"',
    original: 'c.showRestartButton?(p(),ee(T,{key:0,content:"回到当前阶段",position:"top","popup-delay":500},{default:X(()=>[e("button",{class:"action-btn warning",onClick:I[2]||(I[2]=R=>N.$emit("restart"))},[D(A(ct),{size:16})])]),_:1})):U("",!0)',
    replacement: 'c.showRestartButton?(p(),ee(T,{key:0,content:c.selectedStage===k.MERGE_BOOK?"回退到AI改写":"回退到此阶段",position:"top","popup-delay":500},{default:X(()=>[e("button",{class:"action-btn-main warning","aria-label":c.selectedStage===k.MERGE_BOOK?"回退到AI改写":"回退到此阶段",onClick:I[2]||(I[2]=R=>N.$emit("restart"))},[D(A(ct),{size:14}),e("span",null,c.selectedStage===k.MERGE_BOOK?"回退到AI改写":"回退到此阶段",1)],8,["aria-label"])]),_:1},8,["content"])):U("",!0)',
  },
  {
    name: "running action is pause",
    alreadyPatched: 'I[11]||(I[11]=e("span",null,"暂停"',
    original: 'I[11]||(I[11]=e("span",null,"停止"',
    replacement: 'I[11]||(I[11]=e("span",null,"暂停"',
  },
  {
    name: "automatic mode hides continue",
    alreadyPatched: '"show-continue-button":!h.value&&g.value?.defaultMode==="semi-auto"&&St.value',
    original: '"show-continue-button":!h.value&&St.value',
    replacement: '"show-continue-button":!h.value&&g.value?.defaultMode==="semi-auto"&&St.value',
  },
  {
    name: "automatic mode start only at initial stage",
    alreadyPatched: '"show-start-button":!h.value&&(g.value?.defaultMode==="auto"?(!u.value&&a.value===Ee.value&&Ee.value>=k.SUMMARIZE&&Ee.value<k.MERGE_BOOK):Et.value)',
    original: '"show-start-button":!h.value&&(g.value?.defaultMode==="auto"?(!u.value&&a.value===k.SUMMARIZE&&Ee.value===k.SUMMARIZE):Et.value)',
    replacement: '"show-start-button":!h.value&&(g.value?.defaultMode==="auto"?(!u.value&&a.value===Ee.value&&Ee.value>=k.SUMMARIZE&&Ee.value<k.MERGE_BOOK):Et.value)',
  },
  {
    name: "automatic mode keeps pause during retry",
    alreadyPatched: '"show-stop-button":!h.value&&(It.value||g.value?.defaultMode==="auto"',
    original: '"show-stop-button":!h.value&&It.value',
    replacement: '"show-stop-button":!h.value&&(It.value||g.value?.defaultMode==="auto"&&u.value)',
  },
  {
    name: "semi automatic continue starts identification",
    alreadyPatched: 'if(M===k.IDENTIFY&&g.value?.defaultMode==="semi-auto"){a.value=k.IDENTIFY,j.value=!0',
    legacyPatched: 'if(M===k.IDENTIFY&&g.value?.defaultMode==="semi-auto"){await E.start(l.value,"semi-auto"),await E.fetchStatus(l.value);const V=g.value?.currentStage||k.SUMMARIZE;a.value=V<k.IDENTIFY?k.SUMMARIZE:V,j.value=!0;return}',
    legacyReplacement: 'if(M===k.IDENTIFY&&g.value?.defaultMode==="semi-auto"){a.value=k.IDENTIFY,j.value=!0;await E.start(l.value,"semi-auto",{continueToIdentification:!0}),await E.fetchStatus(l.value);return}',
    original: 'B=async()=>{if(!a.value)return;const M=a.value+1;M<=k.MERGE_BOOK&&(a.value<=Ee.value&&(await E.gotoStage(l.value,M,!1),await m.updateProject(l.value,{status:Y.PENDING})),a.value=M,j.value=!0),M===k.IDENTIFY&&g.value?.defaultMode==="semi-auto"&&await E.start(l.value,"semi-auto"),await E.fetchStatus(l.value)}',
    replacement: 'B=async()=>{if(!a.value)return;const M=a.value+1;if(M===k.IDENTIFY&&g.value?.defaultMode==="semi-auto"){a.value=k.IDENTIFY,j.value=!0;await E.start(l.value,"semi-auto",{continueToIdentification:!0}),await E.fetchStatus(l.value);return}M<=k.MERGE_BOOK&&(a.value<=Ee.value&&(await E.gotoStage(l.value,M,!1),await m.updateProject(l.value,{status:Y.PENDING})),a.value=M,j.value=!0),await E.fetchStatus(l.value)}',
  },
  {
    name: "merge stage indicator stays clickable while reading",
    alreadyPatched: "return u?u.stage===k.MERGE_BOOK?!0:",
    original: "return u?a.value===Y.COMPLETED&&s.value===k.COMPLETED?!0:n.value===-1?!1:h.isRunning||s.value>=u.stage:!1",
    replacement: "return u?u.stage===k.MERGE_BOOK?!0:a.value===Y.COMPLETED&&s.value===k.COMPLETED?!0:n.value===-1?!1:h.isRunning||s.value>=u.stage:!1",
  },
  {
    name: "merge stage metadata uses chapter list",
    alreadyPatched: "Stage metadata is already included in list_chapters",
    original: "for(const I of N){const T=await Z(\"get_chapter_stage_status\",{id:I.id,projectId:r.projectId,stage:k.MERGE_BOOK});T.success&&T.data&&(I.stageStatus=T.data);const R=await Z(\"get_chapter_stage_status\",{id:I.id,projectId:r.projectId,stage:k.REWRITE});R.success&&R.data&&(I.stage4Status=R.data)}",
    replacement: "/* Stage metadata is already included in list_chapters; do not re-read every chapter serially. */",
  },
  {
    name: "merge stage watcher refreshes selected chapter",
    alreadyPatched: "readerSequence",
    original: "o(j)||P(!0))}),Se(()=>{r.projectId&&(L(),m.initEventListeners()",
    replacement: "o(j)||P(!0))},{immediate:!0}),Se(()=>{r.projectId&&(L(),m.initEventListeners()",
  },
  {
    name: "chapter navigation exposes chapter id",
    alreadyPatched: 'zn=["onClick","data-chapter-id"]',
    original: 'zn=["onClick"]',
    replacement: 'zn=["onClick","data-chapter-id"]',
  },
  {
    name: "chapter navigation row exposes chapter id",
    alreadyPatched: 'onClick:J=>P(W),"data-chapter-id":W.id',
    original: "onClick:J=>P(W)}",
    replacement: 'onClick:J=>P(W),"data-chapter-id":W.id}',
  },
];

let patched = source;
let changed = false;
for (const patch of patches) {
  const alreadyPatchedMarkers = [patch.alreadyPatched, ...(patch.alreadyPatchedAlternatives ?? [])].filter(Boolean);
  if (patched.includes(patch.replacement) || alreadyPatchedMarkers.some((marker) => patched.includes(marker))) continue;
  if (patch.legacyPatched && patched.includes(patch.legacyPatched)) {
    patched = patched.replace(patch.legacyPatched, patch.legacyReplacement ?? patch.replacement);
    changed = true;
    continue;
  }
  if (!patched.includes(patch.original)) {
    throw new Error(`legacy Progress asset is not at the expected revision (${patch.name})`);
  }
  patched = patched.replace(patch.original, patch.replacement);
  changed = true;
}

// Migrate the already-patched Continue handler as well. The broad
// `alreadyPatched` guard above intentionally recognizes the old stage-entry
// shape, so this focused pass carries the explicit action marker into older
// checked-in bundles.
const continueIdentificationCall = 'await E.start(l.value,"semi-auto"),await E.fetchStatus(l.value)';
const markedContinueIdentificationCall = 'await E.start(l.value,"semi-auto",{continueToIdentification:!0}),await E.fetchStatus(l.value)';
if (patched.includes(continueIdentificationCall) && !patched.includes(markedContinueIdentificationCall)) {
  patched = patched.replace(continueIdentificationCall, markedContinueIdentificationCall);
  changed = true;
}

// The identification footer used the rewrite intent (`needsRewrite`) as its
// pending count. That field is only known after scene identification and made
// a running batch report `0 章待处理` even while hundreds of chapters were in
// the identification queue. Count the stage-3 read model instead and include
// the active chapter titles in the same live status line as summary.
const identifyFooterPendingMarker = 'case k.IDENTIFY:{ue=ae.filter(pe=>pe.stageStatus?.[k.IDENTIFY]?.status===x.COMPLETED).length,ce=`${ae.filter(pe=>pe.needsRewrite).length}章待处理`;break}';
const identifyFooterPendingReplacement = 'case k.IDENTIFY:{ue=ae.filter(pe=>pe.stageStatus?.[k.IDENTIFY]?.status===x.COMPLETED).length;const activeTitles=E.activeChapterTitlesByProject?.[l.value]||[],pendingCount=ae.filter(pe=>{const status=pe.stageStatus?.[k.IDENTIFY]?.status;return status!==x.COMPLETED&&status!==x.ERROR}).length;ce=activeTitles.length?`${pendingCount}章待处理 · ${activeTitles.join("、")}`:`${pendingCount}章待处理`;break}';
if (patched.includes(identifyFooterPendingMarker)) {
  patched = patched.replace(identifyFooterPendingMarker, identifyFooterPendingReplacement);
  changed = true;
}

// Repair the first version of the identify-stage patch, which used a function
// declaration inside the setup `const` chain and therefore produced invalid
// JavaScript. Keep this migration idempotent for already patched checkouts.
if (patched.includes(',async function skip(){')) {
  patched = patched.replace(',async function skip(){', ',skip=async()=>{');
  changed = true;
}

// The legacy bundle has no source tree in this repository, so keep the two
// summary-stage action buttons in this reproducible patch. The bridge command
// persists the selected IDs and advances the project to rewrite while leaving
// their original text untouched.
if (!patched.includes('skip_summary_failures')) {
  const retryStart = patched.indexOf('async function g(){if(h.currentProject?.id)try{const _=await Z("retry_failed"');
  const exportStart = retryStart < 0 ? -1 : patched.indexOf('async function u(){', retryStart);
  if (retryStart < 0 || exportStart < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (summary skip handler)");
  }
  const skipHandler = 'async function skip(){if(h.currentProject?.id)try{const _=await Z("skip_summary_failures",{projectId:h.currentProject.id});_.success?(z.success("已跳过失败章节，已进入改写阶段"),h.getChapters(h.currentProject.id)):z.error(_.error?.message||"跳过失败章节失败")}catch(_){z.error("跳过失败章节失败: "+(_ instanceof Error?_.message:"未知错误"))}}';
  patched = `${patched.slice(0, exportStart)}${skipHandler}${patched.slice(exportStart)}`;

  const summaryActionMarker = ')):U("",!0),l.value?(p(),w("div",Eo';
  const summaryActionIndex = patched.indexOf(summaryActionMarker, retryStart);
  if (summaryActionIndex < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (summary skip button)");
  }
  const skipButton = ')):U("",!0),i.value>0?(p(),w("div",{key:4,class:"action-section skip-summary-action"},[e("button",{class:"action-btn warning",disabled:!t.value||f.value,onClick:skip},[D(A($e),{size:14}),e("span",null,"跳过失败章节")],8,["disabled"])])):U("",!0),l.value?(p(),w("div",Eo';
  patched = `${patched.slice(0, summaryActionIndex)}${skipButton}${patched.slice(summaryActionIndex + summaryActionMarker.length)}`;

  const identifyStart = patched.indexOf('Bo=ie({__name:"StagePanelIdentify"');
  const identifyEnd = identifyStart < 0 ? -1 : patched.indexOf('}),zo=le(Bo', identifyStart);
  if (identifyStart < 0 || identifyEnd < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (identify skip button)");
  }
  let identify = patched.slice(identifyStart, identifyEnd);
  const identifyComputedMarker = 'i=S(()=>r.currentChapters.filter(t=>t.stageStatus?.[3]?.status!==x.COMPLETED).map(t=>({id:t.id,title:t.title,status:t.stageStatus?.[3]?.status||x.PENDING,errorInfo:t.stageStatus?.[3]?.errorInfo||""}))),E=S(()=>';
  const identifyComputedReplacement = 'i=S(()=>r.currentChapters.filter(t=>t.stageStatus?.[3]?.status!==x.COMPLETED).map(t=>({id:t.id,title:t.title,status:t.stageStatus?.[3]?.status||x.PENDING,errorInfo:t.stageStatus?.[3]?.errorInfo||""}))),o=S(()=>r.currentProject?.status===Y.RUNNING),async function skip(){if(!r.currentProject?.id||i.value.length===0)return;try{const t=await Z("skip_summary_failures",{projectId:r.currentProject.id,chapterIds:i.value.map(s=>s.id)});t.success?(z.success("已跳过失败章节，已进入改写阶段"),r.getChapters(r.currentProject.id)):z.error(t.error?.message||"跳过失败章节失败")}catch(t){z.error("跳过失败章节失败: "+(t instanceof Error?t.message:"未知错误"))}},E=S(()=>';
  if (!identify.includes(identifyComputedMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (identify skip handler)");
  }
  identify = identify.replace(identifyComputedMarker, identifyComputedReplacement);
  const identifyActionMarker = '])):U("",!0),Object.keys(E.value).length>0?';
  const identifyActionIndex = identify.indexOf(identifyActionMarker);
  if (identifyActionIndex < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (identify skip button)");
  }
  const identifyButton = '])):U("",!0),i.value.length>0?(p(),w("div",{key:4,class:"action-section"},[e("button",{class:"action-btn warning",disabled:o.value,onClick:skip},[D(A($e),{size:14}),e("span",null,"跳过失败章节")],8,["disabled"])])):U("",!0),Object.keys(E.value).length>0?';
  identify = `${identify.slice(0, identifyActionIndex)}${identifyButton}${identify.slice(identifyActionIndex + identifyActionMarker.length)}`;
  patched = `${patched.slice(0, identifyStart)}${identify}${patched.slice(identifyEnd)}`;
  changed = true;
}

// Semi-automatic identification is an explicit Continue action. Older
// bundles contained a stage-entry watcher that called start_pipeline as soon
// as the stage-3 panel was hydrated, which made a native restart skip the
// review gate and could start a second large polling loop. Remove that watcher
// from existing generated assets so the build remains a safe migration for
// already checked-in legacy bundles.
const semiAutomaticIdentificationMarker = "RENOVEL semi-automatic identification stage entry";
if (patched.includes(semiAutomaticIdentificationMarker)) {
  const markerIndex = patched.indexOf(semiAutomaticIdentificationMarker);
  const watcherStart = patched.lastIndexOf(",q(()=>", markerIndex);
  const watcherEndMarker = "},{immediate:!0})";
  const watcherEnd = patched.indexOf(watcherEndMarker, markerIndex);
  if (watcherStart < 0 || watcherEnd < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (semi-automatic identification removal)");
  }
  patched = `${patched.slice(0, watcherStart)}${patched.slice(watcherEnd + watcherEndMarker.length)}`;
  changed = true;
}

const oldSkipSuccessMessage = "已跳过失败章节，已进入改写阶段";
const newSkipSuccessMessage = "已跳过失败章节，正在继续后续阶段";
if (patched.includes(oldSkipSuccessMessage)) {
  patched = patched.replaceAll(oldSkipSuccessMessage, newSkipSuccessMessage);
  changed = true;
}

// The identify panel used to inherit summary's retry action, which left
// failed scene-identification chapters visible only as generic unfinished
// rows. Keep the retry lane and its count in the identify statistics so a
// user can recover the failed chapters from the stage they are reviewing.
const identifyPanelMarker = 'Bo=ie({__name:"StagePanelIdentify"';
const identifyPanelStart = patched.indexOf(identifyPanelMarker);
const identifyPanelEnd = identifyPanelStart < 0 ? -1 : patched.indexOf('}),zo=le(Bo', identifyPanelStart);
if (identifyPanelStart < 0 || identifyPanelEnd < 0) {
  throw new Error("legacy Progress asset is not at the expected revision (identify retry lane)");
}
let identifyPanel = patched.slice(identifyPanelStart, identifyPanelEnd);
const identifyCountsMarker = 'i=S(()=>r.currentChapters.filter(t=>t.stageStatus?.[3]?.status!==x.COMPLETED).map(t=>({id:t.id,title:t.title,status:t.stageStatus?.[3]?.status||x.PENDING,errorInfo:t.stageStatus?.[3]?.errorInfo||""}))),o=S(()=>';
const identifyCountsReplacement = 'i=S(()=>r.currentChapters.filter(t=>t.stageStatus?.[3]?.status!==x.COMPLETED).map(t=>({id:t.id,title:t.title,status:t.stageStatus?.[3]?.status||x.PENDING,errorInfo:t.stageStatus?.[3]?.errorInfo||""}))),f=S(()=>r.currentChapters.filter(t=>t.stageStatus?.[3]?.status===x.ERROR).map(t=>({id:t.id,title:t.title,errorInfo:t.stageStatus?.[3]?.errorInfo||""}))),o=S(()=>';
if (!identifyPanel.includes('f=S(()=>r.currentChapters.filter(t=>t.stageStatus?.[3]?.status===x.ERROR)')) {
  if (!identifyPanel.includes(identifyCountsMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (identify retry count)");
  }
  identifyPanel = identifyPanel.replace(identifyCountsMarker, identifyCountsReplacement);
  const identifyRetryMarker = 'o=S(()=>r.currentProject?.status===Y.RUNNING),skip=async()=>';
  const identifyRetryReplacement = 'o=S(()=>r.currentProject?.status===Y.RUNNING),retry=async()=>{if(!r.currentProject?.id||f.value.length===0)return;try{const t=await Z("retry_failed",{projectId:r.currentProject.id,chapterIds:f.value.map(s=>s.id),identificationOnly:!0});t.success?(z.success("已开始重试识别失败章节"),r.getChapters(r.currentProject.id)):z.error(t.error?.message||"重试识别失败")}catch(t){z.error("重试识别失败: "+(t instanceof Error?t.message:"未知错误"))}},skip=async()=>';
  if (!identifyPanel.includes(identifyRetryMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (identify retry handler)");
  }
  identifyPanel = identifyPanel.replace(identifyRetryMarker, identifyRetryReplacement);
  const identifyStatsMarker = 'e("div",To,[e("div",Ro,[e("span",Mo,O(h.value),1),s[0]||(s[0]=e("span",{class:"stat-label"},"待改写",-1))]),e("div",Oo,[e("span",Do,O(m.value-h.value),1),s[1]||(s[1]=e("span",{class:"stat-label"},"保留原文",-1))])])';
  const identifyStatsReplacement = 'e("div",To,[e("div",Ro,[e("span",Mo,O(h.value),1),s[0]||(s[0]=e("span",{class:"stat-label"},"待改写",-1))]),e("div",Oo,[e("span",Do,O(m.value-h.value),1),s[1]||(s[1]=e("span",{class:"stat-label"},"保留原文",-1))]),e("div",{class:te(["stat-item",{error:f.value.length>0}])},[e("span",Do,O(f.value.length),1),s[4]||(s[4]=e("span",{class:"stat-label"},"失败",-1))],2)])';
  if (!identifyPanel.includes(identifyStatsMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (identify failure statistic)");
  }
  identifyPanel = identifyPanel.replace(identifyStatsMarker, identifyStatsReplacement);
  const identifyActionMarker = '])):U("",!0),i.value.length>0?(p(),w("div",{key:4,class:"action-section"},';
  const identifyActionReplacement = '])):U("",!0),f.value.length>0?(p(),w("div",{key:4,class:"action-section"},[e("button",{class:"action-btn danger",disabled:o.value,onClick:retry},[D(A($e),{size:14}),e("span",null,"重试失败章节")],8,[])])):U("",!0),i.value.length>0?(p(),w("div",{key:5,class:"action-section"},';
  if (!identifyPanel.includes(identifyActionMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (identify retry button)");
  }
  identifyPanel = identifyPanel.replace(identifyActionMarker, identifyActionReplacement);
  patched = `${patched.slice(0, identifyPanelStart)}${identifyPanel}${patched.slice(identifyPanelEnd)}`;
  changed = true;
}

// Semi-automatic identification must expose the same actionable Start button
// after Continue advances into stage 3. The old child guard hid it whenever
// the selected stage was identification, leaving only a passive status row.
const identifyStartGuard = 'c.showStartButton&&!(o.value&&d.value)';
if (patched.includes(identifyStartGuard)) {
  patched = patched.replace(identifyStartGuard, 'c.showStartButton');
  changed = true;
}
const identifyRetryPatchFlags = 'onClick:retry},[D(A($e),{size:14}),e("span",null,"重试失败章节")],8,[]';
if (patched.includes(identifyRetryPatchFlags)) {
  patched = patched.replace(identifyRetryPatchFlags, 'onClick:retry},[D(A($e),{size:14}),e("span",null,"重试失败章节")],8,["disabled"]');
  changed = true;
}

// Keep the shared summary panel coherent when a legacy build resolves stage 3
// through it: use identification wording, filter its failure list to stage 3,
// and carry the explicit identification retry intent to the bridge.
const summaryPanelMarker = 'So=ie({__name:"StagePanelSummary"';
const summaryPanelStart = patched.indexOf(summaryPanelMarker);
const summaryPanelEnd = summaryPanelStart < 0 ? -1 : patched.indexOf('}),bo=le(So', summaryPanelStart);
if (summaryPanelStart < 0 || summaryPanelEnd < 0) {
  throw new Error("legacy Progress asset is not at the expected revision (summary identify parity)");
}
let summaryPanel = patched.slice(summaryPanelStart, summaryPanelEnd);
const summaryMixedFailure = 'v=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.ERROR||_.stageStatus?.[3]?.status===x.ERROR).map(_=>({id:_.id,title:_.title,stage:_.stageStatus?.[2]?.status===x.ERROR?2:3,message:(_.stageStatus?.[2]?.status===x.ERROR?_.stageStatus?.[2]:_.stageStatus?.[3])?.errorInfo||""}))),i=S(()=>v.value.length),o=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.COMPLETED&&_.stageStatus?.[3]?.status===x.COMPLETED&&!!_.summary).length)';
const summaryStage2Only = 'v=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.ERROR).map(_=>({id:_.id,title:_.title,stage:2,message:_.stageStatus?.[2]?.errorInfo||""}))),i=S(()=>v.value.length),pending=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status!==x.COMPLETED&&_.stageStatus?.[2]?.status!==x.ERROR).length),o=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.COMPLETED&&!!_.summary).length)';
if (summaryPanel.includes(summaryMixedFailure)) {
  summaryPanel = summaryPanel.replace(summaryMixedFailure, summaryStage2Only);
  summaryPanel = summaryPanel.replace('i.value>0?(p(),w("div",yo', '(i.value>0||pending.value>0)?(p(),w("div",yo');
  summaryPanel = summaryPanel.replace('"重试失败章节"', 'pending.value>0&&i.value===0?"继续处理未完成章节":"重试失败章节"');
  changed = true;
}
const summaryStage3FailurePattern = 'v=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.ERROR||_.stageStatus?.[3]?.status===x.ERROR).map(_=>({id:_.id,title:_.title,stage:_.stageStatus?.[2]?.status===x.ERROR?2:3,message:(_.stageStatus?.[2]?.status===x.ERROR?_.stageStatus?.[2]:_.stageStatus?.[3])?.errorInfo||""}))),i=S(()=>v.value.length),o=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.COMPLETED&&_.stageStatus?.[3]?.status===x.COMPLETED&&!!_.summary).length)';
if (summaryPanel.includes(summaryStage3FailurePattern)) {
  summaryPanel = summaryPanel.replace(summaryStage3FailurePattern, summaryStage2Only);
  summaryPanel = summaryPanel.replace('i.value>0?(p(),w("div",yo', '(i.value>0||pending.value>0)?(p(),w("div",yo');
  summaryPanel = summaryPanel.replace('"重试失败章节"', 'pending.value>0&&i.value===0?"继续处理未完成章节":"重试失败章节"');
  patched = `${patched.slice(0, summaryPanelStart)}${summaryPanel}${patched.slice(summaryPanelEnd)}`;
  changed = true;
}
const summaryVisibleMixedPattern = 'v=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.ERROR||_.stageStatus?.[3]?.status===x.ERROR).map(_=>({id:_.id,title:_.title,stage:_.stageStatus?.[2]?.status===x.ERROR?2:3,message:(_.stageStatus?.[2]?.status===x.ERROR?_.stageStatus?.[2]:_.stageStatus?.[3])?.errorInfo||""}))),visibleFailures=S(()=>identifyView.value?v.value.filter(_=>_.stage===3):v.value),i=S(()=>visibleFailures.value.length),o=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.COMPLETED&&_.stageStatus?.[3]?.status===x.COMPLETED&&!!_.summary).length)';
if (summaryPanel.includes(summaryVisibleMixedPattern)) {
  summaryPanel = summaryPanel.replace(summaryVisibleMixedPattern, 'v=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.ERROR).map(_=>({id:_.id,title:_.title,stage:2,message:_.stageStatus?.[2]?.errorInfo||""}))),pending=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status!==x.COMPLETED&&_.stageStatus?.[2]?.status!==x.ERROR).length),i=S(()=>v.value.length),o=S(()=>n.value.filter(_=>_.stageStatus?.[2]?.status===x.COMPLETED&&!!_.summary).length)');
  summaryPanel = summaryPanel.replace('(i.value>0||pending.value>0)?(p(),w("div",yo', '(i.value>0||pending.value>0)?(p(),w("div",yo');
  summaryPanel = summaryPanel.replace('"重试失败章节"', 'pending.value>0&&i.value===0?"继续处理未完成章节":"重试失败章节"');
  patched = `${patched.slice(0, summaryPanelStart)}${summaryPanel}${patched.slice(summaryPanelEnd)}`;
  changed = true;
}
const summaryPendingActionMarker = 'i.value>0?(p(),w("div",yo,[D(F,{content:"请点击右下角「回到当前阶段」"';
if (summaryPanel.includes(summaryPendingActionMarker)) {
  summaryPanel = summaryPanel.replace(summaryPendingActionMarker, '(i.value>0||pending.value>0)?(p(),w("div",yo,[D(F,{content:"请点击右下角「回到当前阶段」"');
  patched = `${patched.slice(0, summaryPanelStart)}${summaryPanel}${patched.slice(summaryPanelEnd)}`;
  changed = true;
}

// Some checked-in legacy bundles already contain the stage-aware identify
// title but missed the computed list that the render function consumes. That
// leaves `visibleFailures` undefined, so the failure list and recovery
// actions disappear as soon as the summary panel renders after a restart.
// Keep this migration idempotent and define the list before its count.
if (summaryPanel.includes('de(visibleFailures.value') && !summaryPanel.includes('visibleFailures=S(()=>')) {
  const visibleFailureCountMarker = 'i=S(()=>v.value.length),o=S(()=>';
  const visibleFailureCountReplacement = 'visibleFailures=S(()=>identifyView.value?v.value.filter(_=>_.stage===3):v.value),i=S(()=>visibleFailures.value.length),o=S(()=>';
  if (!summaryPanel.includes(visibleFailureCountMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (summary failure visibility)");
  }
  summaryPanel = summaryPanel.replace(visibleFailureCountMarker, visibleFailureCountReplacement);
  patched = `${patched.slice(0, summaryPanelStart)}${summaryPanel}${patched.slice(summaryPanelEnd)}`;
}

// StageDetailSummary uses one retry action for both summary and scene
// identification. Render a stage-aware label so a summary error does not
// misleadingly offer a scene-location repair.
const summaryRetryLabel = 'u[3]||(u[3]=re(" 修复场景定位 ",-1))';
const dynamicRetryLabel = 'e("span",{class:"renovel-summary-retry-label"},a.value?" 修复章节总结 ":" 修复场景定位 ")';
if (patched.includes(summaryRetryLabel)) {
  patched = patched.replaceAll(summaryRetryLabel, dynamicRetryLabel);
  changed = true;
}
if (!summaryPanel.includes('identifyView=S(()=>')) {
  const summaryModeMarker = 't=S(()=>r.currentStage===k.SUMMARIZE||r.currentStage===k.IDENTIFY),s=_=>';
  const summaryModeReplacement = 't=S(()=>r.currentStage===k.SUMMARIZE||r.currentStage===k.IDENTIFY),identifyView=S(()=>r.currentStage===k.IDENTIFY||r.selectedStage===k.IDENTIFY),s=_=>';
  if (!summaryPanel.includes(summaryModeMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (summary identify mode)");
  }
  summaryPanel = summaryPanel.replace(summaryModeMarker, summaryModeReplacement);
  const summaryVisibleMarker = 'i=S(()=>v.value.length),o=S(()=>';
  const summaryVisibleReplacement = 'visibleFailures=S(()=>identifyView.value?v.value.filter(_=>_.stage===3):v.value),i=S(()=>visibleFailures.value.length),o=S(()=>';
  if (!summaryPanel.includes(summaryVisibleMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (summary identify failures)");
  }
  summaryPanel = summaryPanel.replace(summaryVisibleMarker, summaryVisibleReplacement);
  summaryPanel = summaryPanel.replace('Z("retry_failed",{projectId:h.currentProject.id,summaryOnly:!0})', 'Z("retry_failed",{projectId:h.currentProject.id,summaryOnly:!0,identificationOnly:identifyView.value})');
  summaryPanel = summaryPanel.replace('"总结统计"', 'identifyView.value?"识别统计":"总结统计"');
  summaryPanel = summaryPanel.replace('P[7]||(P[7]=e("div",{class:"panel-header"},[e("h3",{class:"panel-title"},identifyView.value?"识别统计":"总结统计")],-1))', 'e("div",{class:"panel-header"},[e("h3",{class:"panel-title"},identifyView.value?"识别统计":"总结统计")])');
  summaryPanel = summaryPanel.replace('de(v.value,', 'de(visibleFailures.value,');
  patched = `${patched.slice(0, summaryPanelStart)}${summaryPanel}${patched.slice(summaryPanelEnd)}`;
  changed = true;
}
const hoistedSummaryIdentifyTitle = 'P[7]||(P[7]=e("div",{class:"panel-header"},[e("h3",{class:"panel-title"},identifyView.value?"识别统计":"总结统计")],-1))';
if (patched.includes(hoistedSummaryIdentifyTitle)) {
  patched = patched.replace(hoistedSummaryIdentifyTitle, 'e("div",{class:"panel-header"},[e("h3",{class:"panel-title"},identifyView.value?"识别统计":"总结统计")])');
  changed = true;
}
const identifyFailureStatCache = 's[4]||(s[4]=e("span",{class:"stat-label"},"失败",-1))';
if (patched.includes(identifyFailureStatCache)) {
  patched = patched.replace(identifyFailureStatCache, 's[5]||(s[5]=e("span",{class:"stat-label"},"失败",-1))');
  changed = true;
}

// Normalize the shared summary panel after the compatibility migrations above.
// Older generated bundles mixed stage-2 and stage-3 failures, then rendered a
// `visibleFailures` variable that was never declared.  Keep one stage-aware
// source of truth so a cold restart exposes the same retry lane as a live run.
{
  const panelStart = patched.indexOf(summaryPanelMarker);
  const panelEnd = panelStart < 0 ? -1 : patched.indexOf('}),bo=le(So', panelStart);
  if (panelStart < 0 || panelEnd < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (summary panel normalization)");
  }
  let panel = patched.slice(panelStart, panelEnd);
  const setupStart = panel.indexOf('t=S(()=>');
  const setupEnd = panel.indexOf('function $', setupStart);
  const stageAwareSetup = 't=S(()=>{const P=r.selectedStage??r.currentStage;return P===k.SUMMARIZE||P===k.IDENTIFY}),identifyView=S(()=>{const P=r.selectedStage??r.currentStage;return P===k.IDENTIFY}),activeStage=S(()=>identifyView.value?k.IDENTIFY:k.SUMMARIZE),s=_=>{const P=_.stageStatus||{};for(let L=1;L<=activeStage.value;L++)if(P[L]?.ignored)return!0;return _.ignored===!0},n=S(()=>h.currentChapters.filter(_=>!s(_))),a=S(()=>n.value.length),v=S(()=>n.value.filter(_=>_.stageStatus?.[activeStage.value]?.status===x.ERROR).map(_=>({id:_.id,title:_.title,stage:activeStage.value,message:_.stageStatus?.[activeStage.value]?.errorInfo||""}))),pending=S(()=>n.value.filter(_=>{const P=_.stageStatus?.[activeStage.value]?.status;return P!==x.COMPLETED&&P!==x.ERROR}).length),visibleFailures=S(()=>v.value),i=S(()=>visibleFailures.value.length),o=S(()=>n.value.filter(_=>_.stageStatus?.[activeStage.value]?.status===x.COMPLETED&&(activeStage.value===k.IDENTIFY||!!_.summary)).length),d=S(()=>a.value===0?0:Math.round(o.value/a.value*100)),f=S(()=>h.currentProject?.status===Y.RUNNING),l=S(()=>{const _=h.currentProject;if(!_)return!1;if(_.status===Y.COMPLETED)return!0;const P=(_.currentStage||0)>activeStage.value,L=a.value>0&&o.value===a.value;return P||L});';
  if (setupStart < 0 || setupEnd < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (summary panel setup)");
  }
  if (!panel.includes('activeStage=S(()=>identifyView.value?k.IDENTIFY:k.SUMMARIZE)')) {
    panel = `${panel.slice(0, setupStart)}${stageAwareSetup}${panel.slice(setupEnd)}`;
    changed = true;
  }
  const progressLabel = 'P[2]||(P[2]=e("span",{class:"progress-label"},"总结进度",-1))';
  if (panel.includes(progressLabel)) {
    panel = panel.replace(progressLabel, 'e("span",{class:"progress-label"},identifyView.value?"识别进度":"总结进度")');
    changed = true;
  }
  if (panel.includes('v.value.length>0?(p(),w("div",{key:3,class:"failure-list"')) {
    panel = panel.replace('v.value.length>0?(p(),w("div",{key:3,class:"failure-list"', 'visibleFailures.value.length>0?(p(),w("div",{key:3,class:"failure-list"');
    changed = true;
  }
  const skipAction = 'i.value>0?(p(),w("div",{key:4,class:"action-section skip-summary-action"';
  if (panel.includes(skipAction)) {
    panel = panel.replace(skipAction, 'i.value>0&&!identifyView.value?(p(),w("div",{key:4,class:"action-section skip-summary-action"');
    changed = true;
  }
  const retryLabel = 'P[3]||(P[3]=e("span",null,pending.value>0&&i.value===0?"继续处理未完成章节":"重试失败章节",-1))';
  if (panel.includes(retryLabel)) {
    panel = panel.replace(retryLabel, 'e("span",null,identifyView.value?(pending.value>0&&i.value===0?"继续处理未完成识别章节":"重试识别失败章节"):(pending.value>0&&i.value===0?"继续处理未完成章节":"重试失败章节"))');
    changed = true;
  }
  if (panel !== patched.slice(panelStart, panelEnd)) {
    patched = `${patched.slice(0, panelStart)}${panel}${patched.slice(panelEnd)}`;
  }
}

// StageDetailSummary must inspect and retry the stage the user is viewing.
// Passing identificationOnly is essential: without it a scene-location retry
// re-enters the summary lane and immediately fails before the model is called.
{
  const detailMarker = 'Ar=ie({__name:"StageDetailSummary"';
  const detailStart = patched.indexOf(detailMarker);
  const detailEnd = detailStart < 0 ? -1 : patched.indexOf('}),jr=le(Ar', detailStart);
  if (detailStart < 0 || detailEnd < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (summary detail normalization)");
  }
  let detail = patched.slice(detailStart, detailEnd);
  const setupStart = detail.indexOf('E=S(()=>');
  const setupEnd = detail.indexOf(',$=async', setupStart);
  const stageAwareSetup = 'E=S(()=>{const g=r.selectedStage??r.currentStage;return g===k.SUMMARIZE||g===k.IDENTIFY}),identifyView=S(()=>{const g=r.selectedStage??r.currentStage;return g===k.IDENTIFY}),t=S(()=>{if(!r.selectedChapter?.summary)return null;try{return JSON.parse(r.selectedChapter.summary)}catch{return null}}),s=S(()=>{if(!r.selectedChapter?.rewriteReason)return null;try{const g=r.selectedChapter.rewriteReason;if(Array.isArray(g)&&g.length>0){const b=g[0];if(b.rewriteSuggestion){const y=typeof b.rewriteSuggestion=="string"?JSON.parse(b.rewriteSuggestion):b.rewriteSuggestion;return y.markers?.length&&y.type!=="unknown"?y:null}}const u=g;if(typeof u=="object"&&u!==null&&!Array.isArray(u))return u.markers?.length&&u.type!=="unknown"?u:null;if(typeof u=="string"){const b=JSON.parse(u);return b.markers?.length&&b.type!=="unknown"?b:null}return null}catch{return null}}),activeStage=S(()=>identifyView.value?k.IDENTIFY:k.SUMMARIZE),n=S(()=>r.selectedChapter?.stageStatus?.[activeStage.value]?.status||x.PENDING),a=S(()=>n.value===x.ERROR),i=S(()=>{const g=r.selectedChapter?.stageStatus?.[activeStage.value]?.errorInfo;if(g)return typeof g=="string"?g:g.message||(identifyView.value?"场景识别过程中发生错误":"总结过程中发生错误");const u=r.selectedChapter?.errorInfo;return u?typeof u=="string"?u:u.message||(identifyView.value?"场景识别过程中发生错误":"总结过程中发生错误"):(identifyView.value?"场景识别过程中发生错误":"总结过程中发生错误")}),o=S(()=>{const g=r.selectedChapter?.stageStatus?.[activeStage.value]?.errorInfo??r.selectedChapter?.errorInfo;return !g||typeof g=="string"?"":g.code||""}),d=g=>g<1e3?`${g}字`:`${(g/1e3).toFixed(1)}k字`,f=g=>{const u=g.match(/^([^（(]+)/);return u?u[1].trim():g},l=g=>{const u=g.match(/[（(](.+)[）)]/);return u?u[1].trim():""}'
  if (setupStart < 0 || setupEnd < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (summary detail setup)");
  }
  if (!detail.includes('activeStage=S(()=>identifyView.value?k.IDENTIFY:k.SUMMARIZE)')) {
    detail = `${detail.slice(0, setupStart)}${stageAwareSetup}${detail.slice(setupEnd)}`;
    changed = true;
  }
  const plainRegenerate = 'Z("regenerate_summary",{projectId:r.projectId,chapterIds:[g.id]})';
  const conditionalRegenerate = 'Z("regenerate_summary",{projectId:r.projectId,chapterIds:[g.id],...(identifyView.value?{identificationOnly:!0}:{})})';
  const stageRegenerate = 'Z("regenerate_summary",{projectId:r.projectId,chapterIds:[g.id],identificationOnly:identifyView.value})';
  if (detail.includes(plainRegenerate)) {
    detail = detail.replace(plainRegenerate, stageRegenerate);
    changed = true;
  }
  if (detail.includes(conditionalRegenerate)) {
    detail = detail.replace(conditionalRegenerate, stageRegenerate);
    changed = true;
  }
  if (detail.includes('a.value?" 修复章节总结 ":" 修复场景定位 "')) {
    detail = detail.replaceAll('a.value?" 修复章节总结 ":" 修复场景定位 "', 'identifyView.value?" 修复场景定位 ":" 修复章节总结 "');
    changed = true;
  }
  if (detail.includes('z.success("总结任务已提交")')) {
    detail = detail.replace('z.success("总结任务已提交")', 'z.success(identifyView.value?"场景识别任务已提交":"总结任务已提交")');
    changed = true;
  }
  // A first migration accidentally left a semicolon before the handler's
  // comma, producing `...l=...;,$=async` in the generated chunk. Repair that
  // malformed boundary before writing the asset.
  if (detail.includes(';,$=async')) {
    detail = detail.replaceAll(';,$=async', ',$=async');
    changed = true;
  }
  const staticRetryLabels = ['u[3]||(u[3]=re(" 修复场景定位 ",-1))', 'u[4]||(u[4]=re(" 修复场景定位 ",-1))'];
  for (const label of staticRetryLabels) {
    if (detail.includes(label)) {
      detail = detail.replace(label, 'e("span",{class:"renovel-summary-retry-label"},identifyView.value?" 修复场景定位 ":" 修复章节总结 ")');
      changed = true;
    }
  }
  const staticFailureTitle = 'u[5]||(u[5]=e("h3",null,"总结失败",-1))';
  if (detail.includes(staticFailureTitle)) {
    detail = detail.replace(staticFailureTitle, 'e("h3",null,identifyView.value?"场景识别失败":"总结失败")');
    changed = true;
  }
  if (detail !== patched.slice(detailStart, detailEnd)) {
    patched = `${patched.slice(0, detailStart)}${detail}${patched.slice(detailEnd)}`;
  }
}

// Identification can show pending chapters while the batch is still settling,
// but the skip command only accepts terminal failures.  Keep pending rows
// visible for diagnosis while preventing a broad skip from marking them as
// intentionally kept originals.
{
  const identifyMarker = 'Bo=ie({__name:"StagePanelIdentify"';
  const identifyStart = patched.indexOf(identifyMarker);
  const identifyEnd = identifyStart < 0 ? -1 : patched.indexOf('}),zo=le(Bo', identifyStart);
  if (identifyStart < 0 || identifyEnd < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (identify skip normalization)");
  }
  let identify = patched.slice(identifyStart, identifyEnd);
  const pendingSkipGuard = 'skip=async()=>{if(!r.currentProject?.id||i.value.length===0)return;';
  const failedSkipGuard = 'skip=async()=>{if(!r.currentProject?.id||f.value.length===0)return;';
  if (identify.includes(pendingSkipGuard)) {
    identify = identify.replace(pendingSkipGuard, failedSkipGuard);
    changed = true;
  }
  const pendingSkipIds = 'chapterIds:i.value.map(s=>s.id)});';
  if (identify.includes(pendingSkipIds)) {
    identify = identify.replace(pendingSkipIds, 'chapterIds:f.value.map(s=>s.id)});');
    changed = true;
  }
  const pendingSkipButton = 'i.value.length>0?(p(),w("div",{key:5,class:"action-section"';
  if (identify.includes(pendingSkipButton)) {
    identify = identify.replace(pendingSkipButton, 'f.value.length>0?(p(),w("div",{key:5,class:"action-section"');
    changed = true;
  }
  if (identify.includes('e("span",null,"重试失败章节")')) {
    identify = identify.replace('e("span",null,"重试失败章节")', 'e("span",null,"重试识别失败章节")');
    changed = true;
  }
  if (identify !== patched.slice(identifyStart, identifyEnd)) {
    patched = `${patched.slice(0, identifyStart)}${identify}${patched.slice(identifyEnd)}`;
  }
}

// Keep the shared settings entry point as a native button. It is used by both
// desktop and Android legacy WebViews and avoids relying on a generated
// component wrapper while the workbench stage subtree is being swapped.
const settingsButtonMarker = 'D(ce,{shape:"circle",type:"text",class:"header-action-btn",onClick:V[1]||(V[1]=me=>d.value=!0)},{default:X(()=>[D(A(Xt),{size:16})]),_:1})';
// Keep the handler inline so it remains part of the current render result.
const settingsButtonReplacement = 'e("button",{type:"button",class:"header-action-btn","aria-label":"项目设置",onClick:me=>d.value=!0},[D(A(Xt),{size:16})])';
if (!patched.includes('aria-label":"项目设置"') && patched.includes(settingsButtonMarker)) {
  patched = patched.replace(settingsButtonMarker, settingsButtonReplacement);
  changed = true;
}

// A rewrite completion updates the chapter list first, while the selected
// chapter object can still be the compact index row without rewritten text.
// Hydrate that selected chapter immediately after its terminal event so the
// reader changes from "暂无改写内容" to the published text without requiring
// the user to switch away and back.
const selectedRewriteDetailRefresh = 'V&&V===f.value&&setTimeout(async()=>{await _()},500)';
const hydratedSelectedRewriteDetailRefresh = 'V&&V===f.value&&setTimeout(async()=>{await _();if(!h.value)try{const loaded=await Z("get_chapter",{id:V,projectId:l.value}),position=m.currentChapters.findIndex(chapter=>chapter.id===V);loaded?.success&&position>=0&&(m.currentChapters[position]={...m.currentChapters[position],...loaded.data})}catch(error){console.error("刷新改写章节详情失败",error)}},500)';
if (patched.includes(selectedRewriteDetailRefresh) && !patched.includes(hydratedSelectedRewriteDetailRefresh)) {
  patched = patched.replace(selectedRewriteDetailRefresh, hydratedSelectedRewriteDetailRefresh);
  changed = true;
}

// Register the shared event listeners before the initial project/workspace
// reads.  The old order awaited F()/ye() first, so a freshly opened Android
// route could start rewrite while the iframe still had no pipeline listener;
// switching projects then caused a remount and made the missing rows appear.
const lateProgressInit = '(async()=>l.value&&(await F(),await ye(),E.initEventListeners()))()';
const earlyProgressInit = '(async()=>{await E.initEventListeners();if(l.value){await F();await ye();}})()';
if (patched.includes(lateProgressInit)) {
  patched = patched.replace(lateProgressInit, earlyProgressInit);
  changed = true;
}
const lateProjectRouteInit = 'q(l,async M=>{M&&(j.value=!1,a.value=null,await F())},{immediate:!1})';
const earlyProjectRouteInit = 'q(l,async M=>{M&&(j.value=!1,a.value=null,await E.initEventListeners(),await F())},{immediate:!1})';
if (patched.includes(lateProjectRouteInit)) {
  patched = patched.replace(lateProjectRouteInit, earlyProjectRouteInit);
  changed = true;
}

// Keep the chapter navigator compact for large projects. The legacy bundle
// uses a virtual scroller, but a 964-chapter list still forces users to drag
// through an enormous sidebar. Page the already-filtered stage list in fixed
// groups of ten while preserving the existing chapter-list/chapter-item DOM
// classes used by the reader bridge and desktop/Android CSS.
{
  const navigationMarker = 'Jn=ie({__name:"ChapterNavigation"';
  const navigationStart = patched.indexOf(navigationMarker);
  const navigationEnd = navigationStart < 0 ? -1 : patched.indexOf('}),Zn=le(Jn', navigationStart);
  if (navigationStart < 0 || navigationEnd < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (chapter pagination)");
  }
  let navigation = patched.slice(navigationStart, navigationEnd);
  // Summary and identification pages are review surfaces and therefore keep
  // every chapter in the list. Rewrite rows come from a compact, paged index;
  // after a restart a row may no longer carry `needsRewrite` while still
  // having a current result, durable scene activity, or a non-pending stage-4
  // status. Keep those rows visible so navigation and project counters share
  // the same chapter universe.
  const chapterFilterStart = navigation.indexOf('d=S(()=>{const v=m.currentStage??k.EXTRACT_BOOK,C=i.value');
  const chapterFilterEnd = chapterFilterStart < 0 ? -1 : navigation.indexOf('}),f=S(()=>', chapterFilterStart);
  const legacyChapterFilter = 'd=S(()=>{const v=m.currentStage??k.EXTRACT_BOOK,C=i.value;return v===k.REWRITE?C.filter(J=>J.needsRewrite===!0||J.needsRewrite===1):C})';
  const rewriteChapterFilter = 'd=S(()=>{const v=m.currentStage??k.EXTRACT_BOOK,C=i.value,isRewriteChapter=J=>{const B=J.stageStatus?.[4]??J.stage_status?.[4],W=String(B?.status??"").toLowerCase();return J.needsRewrite===!0||J.needsRewrite===1||J.currentRewrite!=null||J.current_rewrite!=null||J.rewriteTextAvailable===!0||J.rewrite_text_available===!0||J.rewriteScenes!=null||J.rewrite_scenes!=null||J.rewriteFailure!=null||J.rewrite_failure!=null||B!=null&&W!=="pending"};return v===k.REWRITE?C.filter(isRewriteChapter):C})';
  if (chapterFilterStart >= 0 && chapterFilterEnd >= 0 && !navigation.includes('isRewriteChapter=J=>')) {
    if (!navigation.includes(legacyChapterFilter)) {
      throw new Error("legacy Progress asset is not at the expected revision (rewrite chapter visibility)");
    }
    const chapterFilterReplacement = rewriteChapterFilter;
    navigation = `${navigation.slice(0, chapterFilterStart)}${chapterFilterReplacement}${navigation.slice(chapterFilterEnd + 2)}`;
    changed = true;
  }
  const navigationStateMarker = 'l=S(()=>{const v=m.currentStage??k.EXTRACT_BOOK,C=v!==k.EXTRACT_BOOK&&v!==k.MERGE_BOOK;return d.value.filter(B=>C&&b(B,v)?!1:B.stageStatus?.[v]?.status===x.COMPLETED).length}),$=async()=>';
  const navigationStateReplacement = 'l=S(()=>{const v=m.currentStage??k.EXTRACT_BOOK,C=v!==k.EXTRACT_BOOK&&v!==k.MERGE_BOOK;return d.value.filter(B=>C&&b(B,v)?!1:B.stageStatus?.[v]?.status===x.COMPLETED).length}),pageSize=10,currentPage=K(1),pageMeta=K(null),pageLoading=K(!1),pageError=K(""),pageInput=K("1"),pageInputInvalid=K(!1),pageApiAvailable=S(()=>typeof t.getChapterPage==="function"),pageTotal=S(()=>{const v=pageMeta.value;return Number(v?.total??v?.totalCount??v?.totalChapters??v?.pagination?.total??0)||0}),totalPages=S(()=>Math.max(1,Math.ceil((pageApiAvailable.value&&!m.isManualMode&&pageTotal.value>0?pageTotal.value:d.value.length)/pageSize))),pageItems=S(()=>pageApiAvailable.value&&!m.isManualMode?d.value:d.value.slice((currentPage.value-1)*pageSize,currentPage.value*pageSize)),setPage=v=>{const C=String(v??"").trim(),B=/^[1-9]\\d*$/.test(C)?Number(C):NaN;if(!Number.isInteger(B)||B<1||B>totalPages.value){pageInputInvalid.value=!0,pageInput.value=String(currentPage.value);return}pageInputInvalid.value=!1,currentPage.value=B,pageInput.value=String(B)},goPrevious=()=>setPage(currentPage.value-1),goNext=()=>setPage(currentPage.value+1),onPageInput=v=>{pageInputInvalid.value=!1,pageInput.value=String(v?.target?.value??"")},onPageKeydown=v=>{v.key==="Enter"&&(v.preventDefault(),setPage(pageInput.value))},onPageBlur=()=>setPage(pageInput.value),$=async()=>';
  if (!navigation.includes('pageItems=S(()=>')) {
    if (!navigation.includes(navigationStateMarker)) {
      throw new Error("legacy Progress asset is not at the expected revision (chapter pagination state)");
    }
    navigation = navigation.replace(navigationStateMarker, navigationStateReplacement);
    changed = true;
  }
  const legacyPageItemsState = 'pageItems=S(()=>pageApiAvailable.value?d.value:d.value.slice((currentPage.value-1)*pageSize,currentPage.value*pageSize))';
  const manualAwarePageItemsState = 'pageItems=S(()=>pageApiAvailable.value&&!m.isManualMode?d.value:d.value.slice((currentPage.value-1)*pageSize,currentPage.value*pageSize))';
  if (navigation.includes(legacyPageItemsState)) {
    navigation = navigation.replace(legacyPageItemsState, manualAwarePageItemsState);
    changed = true;
  }
  const pageBlurMarker = 'onPageBlur=()=>setPage(pageInput.value),';
  if (navigation.includes(pageBlurMarker) && !navigation.includes('jumpPage=()=>setPage(pageInput.value)')) {
    navigation = navigation.replace(pageBlurMarker, `${pageBlurMarker}jumpPage=()=>setPage(pageInput.value),`);
    changed = true;
  }

  const navigationWatcherMarker = 'q(()=>n.chapters,v=>{m.isManualMode&&v&&v.length>0&&(i.value=v.map(C=>({id:C.id,index:C.index,title:C.title,wordCount:C.wordCount,status:"active",needsRewrite:!1,ignored:!1,rewrittenContent:C.content,stageStatus:{}})))},{deep:!0}),q(()=>s.lastStageComplete';
  const navigationWatcherReplacement = 'q(()=>n.chapters,v=>{m.isManualMode&&v&&v.length>0&&(i.value=v.map(C=>({id:C.id,index:C.index,title:C.title,wordCount:C.wordCount,status:"active",needsRewrite:!1,ignored:!1,rewrittenContent:C.content,stageStatus:{}})))},{deep:!0}),q(()=>[m.projectId,m.currentStage],()=>{currentPage.value=1,pageInput.value="1"}),q(()=>totalPages.value,v=>{currentPage.value=Math.min(Math.max(currentPage.value,1),v),pageInput.value=String(currentPage.value)}),q(()=>s.lastStageComplete';
  if (!navigation.includes('q(()=>[m.projectId,m.currentStage],()=>{currentPage.value=1')) {
    if (!navigation.includes(navigationWatcherMarker)) {
      throw new Error("legacy Progress asset is not at the expected revision (chapter pagination watcher)");
    }
    navigation = navigation.replace(navigationWatcherMarker, navigationWatcherReplacement);
    changed = true;
  }

  if (navigation.includes('items:d.value')) {
    navigation = navigation.replace('items:d.value', 'items:pageItems.value');
    changed = true;
  }
  if (navigation.includes('class:"chapter-list",items:pageItems.value') && !navigation.includes('data-renovel-page-items')) {
    navigation = navigation.replace('class:"chapter-list",items:pageItems.value', 'class:"chapter-list","data-renovel-page-items":"true",key:"chapter-page-"+currentPage.value,items:pageItems.value');
    changed = true;
  } else if (navigation.includes('data-renovel-page-items') && !navigation.includes('key:"chapter-page-"+currentPage.value')) {
    navigation = navigation.replace('"data-renovel-page-items":"true",items:pageItems.value', '"data-renovel-page-items":"true",key:"chapter-page-"+currentPage.value,items:pageItems.value');
    changed = true;
  }

  const navigationStatsMarker = 'f=S(()=>{const v=m.currentStage??k.EXTRACT_BOOK;return v===k.EXTRACT_BOOK||v===k.MERGE_BOOK?d.value.length:d.value.filter(C=>!b(C,v)).length}),l=S(()=>{const v=m.currentStage??k.EXTRACT_BOOK,C=v!==k.EXTRACT_BOOK&&v!==k.MERGE_BOOK;return d.value.filter(B=>C&&b(B,v)?!1:B.stageStatus?.[v]?.status===x.COMPLETED).length})';
  const navigationStatsReplacement = 'f=S(()=>{const v=m.currentStage??k.EXTRACT_BOOK;return pageApiAvailable.value&&pageTotal.value>0?pageTotal.value:v===k.EXTRACT_BOOK||v===k.MERGE_BOOK?d.value.length:d.value.filter(C=>!b(C,v)).length}),l=S(()=>{const v=m.currentStage??k.EXTRACT_BOOK,C=Number(pageMeta.value?.completed??pageMeta.value?.completedCount??NaN);return pageApiAvailable.value&&Number.isFinite(C)?C:d.value.filter(B=>v!==k.EXTRACT_BOOK&&v!==k.MERGE_BOOK&&b(B,v)?!1:B.stageStatus?.[v]?.status===x.COMPLETED).length})';
  if (navigation.includes(navigationStatsMarker)) {
    navigation = navigation.replace(navigationStatsMarker, navigationStatsReplacement);
    changed = true;
  }

  // Prefer the paginated bridge/store API for pipeline projects. Manual mode
  // keeps its local chapter source because it is already loaded in memory.
  if (!navigation.includes('pageLoad=async')) {
    const loadStart = navigation.indexOf('$=async()=>{try{');
    const loadEnd = loadStart < 0 ? -1 : navigation.indexOf('},g=v=>', loadStart);
    if (loadStart < 0 || loadEnd < 0) throw new Error("legacy Progress asset is not at the expected revision (chapter page loader)");
    const pageLoader = 'pageLoad=async(C=currentPage.value)=>{pageLoading.value=!0,pageError.value="";try{if(m.isManualMode){i.value=n.chapters.map(v=>({id:v.id,index:v.index,title:v.title,wordCount:v.wordCount,status:"active",needsRewrite:!1,ignored:!1,rewrittenContent:v.content,stageStatus:{}})),pageMeta.value={total:i.value.length}}else if(pageApiAvailable.value){const B=await t.getChapterPage(m.projectId,{includeIgnored:!0,page:C,pageSize,stage:m.currentStage,mode:"pipeline"}),W=B?.data??B;i.value=Array.isArray(W)?W:Array.isArray(W?.chapters)?W.chapters:Array.isArray(W?.items)?W.items:[],pageMeta.value=W?.pageInfo??W?.pagination??W??null}else{pageError.value="分页接口不可用",i.value=[],pageMeta.value={total:0}}}catch(B){pageError.value=B instanceof Error?B.message:"加载失败",console.error("加载章节列表失败:",B)}finally{pageLoading.value=!1}},$=async()=>pageLoad(currentPage.value),';
    navigation = `${navigation.slice(0, loadStart)}${pageLoader}${navigation.slice(loadEnd + 2)}`;
    changed = true;
  }
  const malformedPageLoaderBoundary = '$=async()=>pageLoad(currentPage.value)g=v=>';
  if (navigation.includes(malformedPageLoaderBoundary)) {
    navigation = navigation.replace(malformedPageLoaderBoundary, '$=async()=>pageLoad(currentPage.value),g=v=>');
    changed = true;
  }
  const fullListFallback = 'else{const B=await t.getChapters(m.projectId,!0);i.value=Array.isArray(B)?B:[],pageMeta.value={total:i.value.length}}';
  if (navigation.includes(fullListFallback)) {
    navigation = navigation.replace(fullListFallback, 'else{pageError.value="分页接口不可用",i.value=[],pageMeta.value={total:0}}');
    changed = true;
  }

  const pageWatcherMarker = 'q(()=>[m.projectId,m.currentStage],()=>{currentPage.value=1,pageInput.value="1"}),q(()=>totalPages.value,v=>{currentPage.value=Math.min(Math.max(currentPage.value,1),v),pageInput.value=String(currentPage.value)}),';
  const pageWatcherReplacement = 'q(()=>[m.projectId,m.currentStage],()=>{currentPage.value=1,pageInput.value="1",pageInputInvalid.value=!1,pageLoad(1)}),q(()=>currentPage.value,v=>{pageApiAvailable.value&&!m.isManualMode&&pageLoad(v)}),q(()=>totalPages.value,v=>{currentPage.value=Math.min(Math.max(currentPage.value,1),v),pageInput.value=String(currentPage.value)}),';
  if (navigation.includes(pageWatcherMarker)) {
    navigation = navigation.replace(pageWatcherMarker, pageWatcherReplacement);
    changed = true;
  }
  const legacyPageWatcher = 'q(()=>currentPage.value,v=>{pageApiAvailable.value&&pageLoad(v)})';
  const manualAwarePageWatcher = 'q(()=>currentPage.value,v=>{pageApiAvailable.value&&!m.isManualMode&&pageLoad(v)})';
  if (navigation.includes(legacyPageWatcher)) {
    navigation = navigation.replace(legacyPageWatcher, manualAwarePageWatcher);
    changed = true;
  }

  const previousLabel = String.fromCharCode(19978, 19968, 39029);
  const nextLabel = String.fromCharCode(19979, 19968, 39029);
  const pageInputLabel = String.fromCharCode(36755, 20837, 39029, 30721);
  const jumpLabel = String.fromCharCode(36339, 36716);
  const paginationFooter = `e("div",{class:"nav-footer chapter-pagination","data-renovel-chapter-pagination":"true"},[e("button",{type:"button",class:"page-btn page-btn-prev","data-renovel-page-prev":"true",disabled:currentPage.value<=1,"aria-label":"${previousLabel}",onClick:goPrevious},[re("${previousLabel}")],8,["disabled"]),e("div",{class:"page-center"},[e("span",{class:"page-indicator","data-renovel-page":"true"},[e("span",{class:"page-current"},O(currentPage.value),1),re(" / "),e("span",{class:"page-count","data-renovel-page-count":"true"},O(totalPages.value),1)]),e("input",{type:"number",class:"page-input","data-renovel-page-input":"true","data-renovel-page-jump":"enter",min:1,max:totalPages.value,value:pageInput.value,"aria-invalid":pageInputInvalid.value,"aria-label":"${pageInputLabel}",onInput:onPageInput,onKeydown:onPageKeydown,onBlur:onPageBlur},null,40,["max","value","aria-invalid"]),e("button",{type:"button",class:"page-btn page-jump","data-renovel-page-jump-button":"true",disabled:pageLoading.value,"aria-label":"${jumpLabel}",onClick:jumpPage},[re("${jumpLabel}")],8,["disabled"])]),e("button",{type:"button",class:"page-btn page-btn-next","data-renovel-page-next":"true",disabled:currentPage.value>=totalPages.value,"aria-label":"${nextLabel}",onClick:goNext},[re("${nextLabel}")],8,["disabled"])])`;
  if (!navigation.includes('data-renovel-page-jump-button')) {
    const footerStart = navigation.indexOf('e("div",{class:"nav-footer chapter-pagination"');
    const footerEnd = footerStart < 0 ? -1 : navigation.indexOf('])])}}', footerStart);
    if (footerStart < 0 || footerEnd < footerStart) {
      throw new Error("legacy Progress asset is not at the expected revision (chapter pagination footer)");
    }
    navigation = `${navigation.slice(0, footerStart)}${paginationFooter}${navigation.slice(footerEnd + 2)}`;
    changed = true;
  }

  if (navigation !== patched.slice(navigationStart, navigationEnd)) {
    patched = `${patched.slice(0, navigationStart)}${navigation}${patched.slice(navigationEnd)}`;
  }
}

// The phase panels retain counts, progress, and retry/skip actions, but their
// per-chapter failure/pending rows make long projects unreadably tall. Remove
// the full VNode branches while keeping the computed lists available to the
// retry/skip actions above.
{
  const summaryFailureMarker = 'visibleFailures.value.length>0?(p(),w("div",{key:3,class:"failure-list"';
  if (patched.includes(summaryFailureMarker)) {
    const nextSummaryBranch = '(i.value>0||pending.value>0)?';
    const summaryStart = patched.indexOf(summaryFailureMarker);
    const summaryEnd = patched.indexOf(nextSummaryBranch, summaryStart);
    if (summaryStart < 0 || summaryEnd < 1) throw new Error("legacy Progress asset is not at the expected revision (summary failure render)");
    // Keep the separator that belongs to the preceding VNode child. Starting
    // one character earlier would leave two commas in the compiled children
    // array, which Vue treats as an undefined VNode and crashes during patch.
    patched = `${patched.slice(0, summaryStart)}${patched.slice(summaryEnd)}`;
    changed = true;
  }
  const identifyFailureMarker = 'i.value.length>0?(p(),w("div",{key:2,class:"failure-list"';
  if (patched.includes(identifyFailureMarker)) {
    const nextIdentifyBranch = 'f.value.length>0?(p(),w("div",{key:4,class:"action-section"';
    const identifyStart = patched.indexOf(identifyFailureMarker);
    const identifyEnd = patched.indexOf(nextIdentifyBranch, identifyStart);
    if (identifyStart < 0 || identifyEnd < 1) throw new Error("legacy Progress asset is not at the expected revision (identify failure render)");
    // See the summary branch above: remove the branch from its first token so
    // the surrounding VNode children array keeps exactly one separator.
    patched = `${patched.slice(0, identifyStart)}${patched.slice(identifyEnd)}`;
    changed = true;
  }
}

// Keep the real-time processing rows. They are the live status surface for
// running, queued, and failed work; only the static failure-list branches
// above are removed to keep long projects compact.

// StageDetailRewrite has two different recovery lanes.  Its header action is
// the explicit "重新改写" path and must clear the chapter back to allocation;
// the error-card action is the technical retry path and must preserve the
// completed allocation and successful scene products.  Older bundles wired
// both buttons to regenerate_rewrite, so a failed chapter jumped back to a
// full reset instead of retrying only its unfinished scene windows.
{
  const rewriteMarker = 'hn=ie({__name:"StageDetailRewrite"';
  const rewriteStart = patched.indexOf(rewriteMarker);
  const rewriteEnd = rewriteStart < 0 ? -1 : patched.indexOf('}),Ye=le(hn', rewriteStart);
  if (rewriteStart < 0 || rewriteEnd < 0) {
    throw new Error("legacy Progress asset is not at the expected revision (rewrite detail recovery)");
  }
  let rewriteDetail = patched.slice(rewriteStart, rewriteEnd);
  const retryHandler = ',retrySelectedRewrite=async()=>{if(r.selectedChapter)try{const v=await Z("retry_failed",{projectId:r.projectId,chapterIds:[r.selectedChapter.id],rewriteOnly:!0});v.success?(z.success("重试已提交"),h.updateChapterStageStatus({projectId:r.projectId,chapterId:r.selectedChapter.id,status:x.RUNNING,stage:k.REWRITE,timestamp:new Date().toISOString()})):z.error(v.error?.message||"提交失败")}catch(v){z.error("重试失败: "+(v instanceof Error?v.message:"未知错误"))}}';
  // `O` is Vue's imported text formatter in this chunk. A local async `O`
  // makes every interpolation submit a retry and render its returned Promise.
  if (rewriteDetail.includes(',O=async()=>')) {
    rewriteDetail = rewriteDetail.replace(',O=async()=>', ',retrySelectedRewrite=async()=>');
    rewriteDetail = rewriteDetail.replace('onClick:O},[D(A($e),{size:14}),C[11]', 'onClick:retrySelectedRewrite},[D(A($e),{size:14}),C[11]');
    changed = true;
  }
  if (!rewriteDetail.includes('rewriteOnly:!0')) {
    const handlerBoundary = ',I=async v=>';
    if (!rewriteDetail.includes(handlerBoundary)) {
      throw new Error("legacy Progress asset is not at the expected revision (rewrite retry handler)");
    }
    rewriteDetail = rewriteDetail.replace(handlerBoundary, `${retryHandler}${handlerBoundary}`);
    changed = true;
  }
  const errorButton = 'onClick:N},[D(A($e),{size:14}),C[11]';
  if (rewriteDetail.includes(errorButton)) {
    rewriteDetail = rewriteDetail.replace(errorButton, 'onClick:retrySelectedRewrite},[D(A($e),{size:14}),C[11]');
    changed = true;
  }
  // Direct rewrite commands resolve after the batch settles. Marking the
  // chapter RUNNING in their success callback overwrites the completed/error
  // event with a synthetic running state. Refresh the authoritative rows.
  const submittedRunningStatus = 'h.updateChapterStageStatus({projectId:r.projectId,chapterId:r.selectedChapter.id,status:x.RUNNING,stage:k.REWRITE,timestamp:new Date().toISOString()})';
  if (rewriteDetail.includes(submittedRunningStatus)) {
    rewriteDetail = rewriteDetail.replaceAll(submittedRunningStatus, 'await m.getChapters(r.projectId)');
    changed = true;
  }
  if (rewriteDetail.includes('z.success("重试已提交")')) {
    rewriteDetail = rewriteDetail.replace('z.success("重试已提交")', 'z.success(v.data?.queued?(v.data.alreadyQueued?"该章节已在队列中或处理中":"已加入重试队列"):"重试已完成")');
    changed = true;
  }
  // Explicit chapter regeneration is a FIFO user queue. Keep the action
  // clickable while the project is running so other chapters can be added;
  // the bridge owns de-duplication and concurrency admission.
  const regenerateWhileRunning = 'e("button",{class:"m-btn ghost",disabled:!n.value||a.value,onClick:N}';
  if (rewriteDetail.includes(regenerateWhileRunning)) {
    rewriteDetail = rewriteDetail.replace(regenerateWhileRunning, 'e("button",{class:"m-btn ghost",disabled:!n.value,onClick:N}');
    changed = true;
  }
  // `needsRewrite` describes the pending automatic rewrite decision. A
  // successfully published chapter clears that flag, but it must still offer
  // the explicit manual regeneration action. Reuse the detail's existing
  // `l` computed value (published rewrite content) so technical retry and
  // quality-repair lanes keep their separate visibility rules.
  const rewriteActionVisibilityMarker = '$=S(()=>r.selectedChapter?.needsRewrite===!0||r.selectedChapter?.needsRewrite===1)';
  const rewriteActionVisibilityReplacement = '$=S(()=>r.selectedChapter?.needsRewrite===!0||r.selectedChapter?.needsRewrite===1||l.value)';
  if (rewriteDetail.includes(rewriteActionVisibilityMarker)) {
    rewriteDetail = rewriteDetail.replace(rewriteActionVisibilityMarker, rewriteActionVisibilityReplacement);
    changed = true;
  }
  if (rewriteDetail !== patched.slice(rewriteStart, rewriteEnd)) {
    patched = `${patched.slice(0, rewriteStart)}${rewriteDetail}${patched.slice(rewriteEnd)}`;
  }
}

if (changed) await writeFile(assetPath, patched, "utf8");

// Opening project settings immediately after Pause used to re-lock the dialog
// from a stale RUNNING project DTO.  Keep the lock derived from the same
// cancellation marker as the pipeline store, and re-evaluate it whenever the
// running set or cancellation event changes.  This is shared by every stage
// because the legacy workbench uses one ProjectEditDialog component.
let projectDialog = await readFile(projectDialogAssetPath, "utf8");
const dialogLockMarker = 'be=async()=>{if(i.project){const t=i.project.id,r=pipeline.isProjectRunning(t)||i.project.status===le.RUNNING&&pipeline.lastPipelineCancelled?.projectId!==t;pipeline.setProjectRunning(t,r),p.value=r}};z(()=>i.project?.status,()=>{i.project&&(p.value=pipeline.isProjectRunning(i.project.id))}),z(()=>pipeline.runningProjectIds,()=>{i.project&&(p.value=pipeline.isProjectRunning(i.project.id))},{deep:!0});';
const dialogLockReplacement = 'be=async()=>{if(i.project){const t=i.project.id,r=pipeline.lastPipelineCancelled?.projectId!==t&&(pipeline.isProjectRunning(t)||i.project.status===le.RUNNING);pipeline.setProjectRunning(t,r),p.value=r}},syncRunningLock=()=>{if(i.project){const t=i.project.id;p.value=pipeline.lastPipelineCancelled?.projectId!==t&&(pipeline.isProjectRunning(t)||i.project.status===le.RUNNING)}};z(()=>i.project?.status,syncRunningLock),z(()=>pipeline.runningProjectIds,syncRunningLock,{deep:!0}),z(()=>pipeline.lastPipelineCancelled,syncRunningLock,{deep:!0});';
if (!projectDialog.includes(dialogLockReplacement)) {
  if (!projectDialog.includes(dialogLockMarker)) {
    throw new Error("legacy ProjectEditDialog asset is not at the expected revision (pause settings lock)");
  }
  projectDialog = projectDialog.replace(dialogLockMarker, dialogLockReplacement);
  await writeFile(projectDialogAssetPath, projectDialog, "utf8");
}

// Vite lazy-loads the legacy progress CSS after mobile.css. The parity rules
// appended to this chunk therefore need an explicit portrait override: the
// fixed desktop flex basis can otherwise let the timeline spill into the
// chapter-navigation header on narrow Android screens. Keep this patch here
// so every UI build reproduces the same mobile layout without touching the
// shared mobile compatibility layer.
const mobileTimelineMarker = "/* RENovel Android portrait progress timeline */";
let css = await readFile(cssAssetPath, "utf8");
// The active task rows are intentionally styled in the legacy chunk and must
// remain visible on desktop and Android.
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

const chapterPaginationCssMarker = "/* RENovel chapter pagination */";
if (!css.includes(chapterPaginationCssMarker)) {
  css += `

${chapterPaginationCssMarker}
.chapter-pagination[data-v-6260c4e7] {
  display: grid;
  grid-template-columns: 52px minmax(0, 1fr) 52px;
  align-items: center;
  gap: 6px;
  padding: 10px 8px;
}
.chapter-pagination[data-v-6260c4e7] .page-btn {
  width: 52px;
  min-width: 0;
  min-height: 36px;
  padding: 0 4px;
  border: 1px solid var(--border-color, rgba(255,255,255,.14));
  border-radius: 8px;
  background: var(--bg-elevated, rgba(255,255,255,.04));
  color: var(--text-primary, #f5f7fa);
  cursor: pointer;
  font-size: 11px;
  transition: background .16s ease, border-color .16s ease, opacity .16s ease;
}
.chapter-pagination[data-v-6260c4e7] .page-btn-prev {
  justify-self: start;
}
.chapter-pagination[data-v-6260c4e7] .page-btn-next {
  justify-self: end;
}
.chapter-pagination[data-v-6260c4e7] .page-center {
  display: grid;
  grid-template-columns: auto 40px 44px;
  align-items: center;
  justify-content: center;
  gap: 6px;
  min-width: 0;
}
.chapter-pagination[data-v-6260c4e7] .page-btn:hover:not(:disabled) {
  background: var(--bg-hover, rgba(255,255,255,.1));
  border-color: var(--color-primary, #4b89ff);
}
.chapter-pagination[data-v-6260c4e7] .page-btn:disabled {
  cursor: not-allowed;
  opacity: .4;
}
.chapter-pagination[data-v-6260c4e7] .page-indicator {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  gap: 4px;
  color: var(--text-secondary, #aab2c0);
  font-size: 12px;
  white-space: nowrap;
}
.chapter-pagination[data-v-6260c4e7] .page-current,
.chapter-pagination[data-v-6260c4e7] .page-count {
  color: var(--text-primary, #f5f7fa);
  font-variant-numeric: tabular-nums;
}
.chapter-pagination[data-v-6260c4e7] .page-input {
  width: 100%;
  min-width: 0;
  min-height: 32px;
  margin: 0;
  padding: 0 6px;
  border: 1px solid var(--border-color, rgba(255,255,255,.14));
  border-radius: 7px;
  background: var(--bg-input, rgba(0,0,0,.2));
  color: var(--text-primary, #f5f7fa);
  text-align: center;
  font-size: 12px;
  font-variant-numeric: tabular-nums;
}
.chapter-pagination[data-v-6260c4e7] .page-jump {
  width: 100%;
  min-width: 0;
  padding: 0 4px;
  color: var(--color-primary, #8db5ff);
}
.chapter-pagination[data-v-6260c4e7] .page-input[aria-invalid="true"] {
  border-color: var(--color-danger, #ef6b73);
  box-shadow: 0 0 0 2px rgba(239,107,115,.18);
}
@media (max-width: 768px) {
  .chapter-pagination[data-v-6260c4e7] {
    grid-template-columns: 52px minmax(0, 1fr) 52px;
    gap: 6px;
    padding: 10px 8px;
  }
  .chapter-pagination[data-v-6260c4e7] .page-btn {
    width: 52px;
    min-width: 0;
    min-height: 44px;
    padding: 0 4px;
    font-size: 11px;
  }
  .chapter-pagination[data-v-6260c4e7] .page-indicator {
    font-size: 11px;
  }
  .chapter-pagination[data-v-6260c4e7] .page-center {
    grid-template-columns: auto 40px 44px;
    gap: 4px;
  }
  .chapter-pagination[data-v-6260c4e7] .page-input {
    width: 100%;
    min-height: 44px;
    font-size: 13px;
  }
  .chapter-pagination[data-v-6260c4e7] .page-jump {
    width: 100%;
    min-width: 0;
    padding: 0 6px;
  }
}
`;
  await writeFile(cssAssetPath, css, "utf8");
}

// The generated pipeline store used to clear its running flag whenever any
// stage emitted a completion event. Automatic mode emits one completion event
// for each rewrite slice while the scheduler still has queued chapters, so
// that behavior exposed a misleading “开始” button during active generation.
// Keep the store running until the bridge emits the terminal project-status
// event; semi-automatic stage completion keeps its existing behavior.
let pipeline = await readFile(pipelineAssetPath, "utf8");

// The project list and progress route can mount at the same time.  Both use
// the shared pipeline store, so listener registration must be single-flight;
// otherwise a Start click can race the first listener and lose the first
// rewrite progress frame (or register duplicate callbacks).
const listenerStateMarker = "listenersInitialized:!1,unlisteners:[],";
const listenerStateReplacement = "listenersInitialized:!1,unlisteners:[],listenersPromise:null,";
if (!pipeline.includes("listenersPromise:null") && pipeline.includes(listenerStateMarker)) {
  pipeline = pipeline.replace(listenerStateMarker, listenerStateReplacement);
}
if (!pipeline.includes("if(this.listenersPromise)return this.listenersPromise")) {
  const listenerStart = pipeline.indexOf("async initEventListeners(){");
  const listenerEnd = pipeline.indexOf(",async removeEventListeners", listenerStart);
  if (listenerStart < 0 || listenerEnd < listenerStart) {
    throw new Error("legacy pipeline asset is not at the expected revision (listener single-flight)");
  }
  const listenerBody = pipeline.slice(listenerStart, listenerEnd);
  const listenerPrefix = "async initEventListeners(){this.listenersInitialized&&await this.removeEventListeners();";
  if (!listenerBody.startsWith(listenerPrefix)) {
    throw new Error("legacy pipeline asset is not at the expected revision (listener init body)");
  }
  const guardedBody = listenerBody.slice(0, -1).replace(
    listenerPrefix,
    "async initEventListeners(){if(this.listenersInitialized)return;if(this.listenersPromise)return this.listenersPromise;const ready=(async()=>{",
  ) + "})();this.listenersPromise=ready;try{await ready}finally{if(this.listenersPromise===ready)this.listenersPromise=null}}";
  pipeline = pipeline.slice(0, listenerStart) + guardedBody + pipeline.slice(listenerEnd);
}
const listenerRemoveMarker = "this.unlisteners=[],this.listenersInitialized=!1";
const listenerRemoveReplacement = "this.unlisteners=[],this.listenersInitialized=!1,this.listenersPromise=null";
if (!pipeline.includes(listenerRemoveReplacement) && pipeline.includes(listenerRemoveMarker)) {
  pipeline = pipeline.replace(listenerRemoveMarker, listenerRemoveReplacement);
}

// Publish the local paused state before waiting for the durable stop request.
// A settings click can arrive during that wait; keeping the DTO, cancellation
// marker, and activity rows current prevents the dialog from resurrecting
// RUNNING state while the provider transport drains.
const immediateCancelMarker = 'async cancel(t){this.error=null,this.setProjectRunning(t,!1);try{const e=l("cancel_pipeline",{projectId:t});';
const currentImmediateCancelMarker = 'async cancel(t){this.error=null;const a=o(),s=a.projects?.find(e=>e.id===t),n=s?.currentStage;this.updatePipelineCancelled({projectId:t,stage:n,timestamp:new Date().toISOString()});try{const e=l("cancel_pipeline",{projectId:t});';
// Keep the local state transition synchronous so the footer switches to Start
// as soon as Pause is clicked; the durable status event remains responsible
// for the final backend state.
const immediateCancelReplacement = 'async cancel(t){this.error=null;const a=o(),s=a.projects?.find(e=>e.id===t),n=s?.currentStage;this.updatePipelineCancelled({projectId:t,stage:n,timestamp:new Date().toISOString()});this.setProjectRunning(t,!1);this.setProjectActiveChapterTitles(t,[]);this.setProjectActiveTaskLogs(t,[]);o().updateProjectStatus?.(t,i.PENDING,n);try{const e=l("cancel_pipeline",{projectId:t});';
if (!pipeline.includes(immediateCancelReplacement)) {
  const marker = pipeline.includes(immediateCancelMarker)
    ? immediateCancelMarker
    : currentImmediateCancelMarker;
  if (!pipeline.includes(marker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (immediate pause state)");
  }
  pipeline = pipeline.replace(marker, immediateCancelReplacement);
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

// Keep the visible project DTO in sync with the local cancellation fence. The
// durable stop may take longer than a WebView interaction, so settings and
// the footer must unlock immediately while the backend drains its worker.
const pendingCancelMarker = 'this.updatePipelineCancelled({projectId:t,stage:n,timestamp:new Date().toISOString()});';
const pendingCancelReplacement = 'this.updatePipelineCancelled({projectId:t,stage:n,timestamp:new Date().toISOString()}),this.setProjectRunning(t,!1),this.setProjectActiveChapterTitles(t,[]),this.setProjectActiveTaskLogs(t,[]),o().updateProjectStatus?.(t,i.PENDING,n);';
if (!pipeline.includes('o().updateProjectStatus?.(t,i.PENDING,n)')) {
  if (!pipeline.includes(pendingCancelMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (pending pause state)");
  }
  pipeline = pipeline.replace(pendingCancelMarker, pendingCancelReplacement);
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

// The legacy store uses the same `start` action for the bottom Start button
// and the semi-automatic Continue button. Preserve the caller's explicit
// continuation marker in the IPC request so the bridge can keep an ordinary
// stage-2 restart at its review boundary.
const pipelineStartRequestMarker = 'async start(t,e){this.error=null;this.setProjectRunning(t,!0);o().clearProjectError?.(t);o().updateProjectStatus(t,i.RUNNING);try{const a=await l("start_pipeline",{request:{projectId:t}})';
const pipelineStartRequestReplacement = 'async start(t,e,s){this.error=null;this.updatePipelineCancelled(null);this.setProjectRunning(t,!0);o().clearProjectError?.(t);o().updateProjectStatus(t,i.RUNNING);try{const a=await l("start_pipeline",{request:{projectId:t,...s}})';
if (pipeline.includes(pipelineStartRequestMarker)) {
  pipeline = pipeline.replace(pipelineStartRequestMarker, pipelineStartRequestReplacement);
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

const startCancellationResetMarker = 'async start(t,e,s){this.error=null;this.setProjectRunning(t,!0);';
const startCancellationResetReplacement = 'async start(t,e,s){this.error=null;this.updatePipelineCancelled(null);this.setProjectRunning(t,!0);';
if (!pipeline.includes(startCancellationResetReplacement)) {
  if (!pipeline.includes(startCancellationResetMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (start cancellation reset)");
  }
  pipeline = pipeline.replace(startCancellationResetMarker, startCancellationResetReplacement);
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

// A terminal project-status frame is also enough to clear the visible
// activity rows. This closes the small window where a final chapter failure
// is persisted before its pending progress frame reaches the WebView.
const projectStatusCleanupMarker = 't.push(await r("pipeline-project-status",e=>{const a=e.payload;this.setProjectRunning(a.projectId,a.status===i.RUNNING);a.status===i.RUNNING&&o().clearProjectError?.(a.projectId);o().updateProjectStatus(a.projectId,a.status,a.currentStage)}))';
const currentProjectStatusCleanupMarker = 't.push(await r("pipeline-project-status",e=>{const a=e.payload;this.setProjectRunning(a.projectId,a.status===i.RUNNING),a.status===i.RUNNING&&o().clearProjectError?.(a.projectId),o().updateProjectStatus(a.projectId,a.status,a.currentStage)}))';
const projectStatusCleanupReplacement = 't.push(await r("pipeline-project-status",e=>{const a=e.payload;this.setProjectRunning(a.projectId,a.status===i.RUNNING),a.status===i.RUNNING&&o().clearProjectError?.(a.projectId),a.status!==i.RUNNING&&(this.setProjectActiveChapterTitles(a.projectId,[]),this.setProjectActiveTaskLogs(a.projectId,[])),o().updateProjectStatus(a.projectId,a.status,a.currentStage)}))';
const rewriteProjectStatusCleanupReplacement = 'a.status!==i.RUNNING&&a.currentStage!==4&&(this.setProjectActiveChapterTitles(a.projectId,[]),this.setProjectActiveTaskLogs(a.projectId,[]))';
if (!pipeline.includes(projectStatusCleanupReplacement) && !pipeline.includes(rewriteProjectStatusCleanupReplacement)) {
  const marker = pipeline.includes(projectStatusCleanupMarker)
    ? projectStatusCleanupMarker
    : currentProjectStatusCleanupMarker;
  if (!pipeline.includes(marker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (project status cleanup)");
  }
  pipeline = pipeline.replace(marker, projectStatusCleanupReplacement);
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

const automaticStageCompletionMarker = 'e.payload.processingMode==="automatic"||this.setProjectRunning(e.payload.projectId,!1)';
const guardedStageCompletionMarker = 'e.payload.processingMode==="automatic"||o().projects.find(t=>t.id===e.payload.projectId)?.status===i.RUNNING||this.setProjectRunning(e.payload.projectId,!1)';
if (!pipeline.includes(automaticStageCompletionMarker) && !pipeline.includes(guardedStageCompletionMarker)) {
  const original = 'this.setProjectActiveChapterTitles(e.payload.projectId,[]),this.setProjectRunning(e.payload.projectId,!1),this.updateStageComplete({projectId:e.payload.projectId,stage:e.payload.stage,stageName:e.payload.stageName,operation:e.payload.operation,timestamp:new Date().toISOString()})';
  const replacement = 'this.setProjectActiveChapterTitles(e.payload.projectId,[]),e.payload.processingMode==="automatic"||this.setProjectRunning(e.payload.projectId,!1),this.updateStageComplete({projectId:e.payload.projectId,stage:e.payload.stage,stageName:e.payload.stageName,operation:e.payload.operation,timestamp:new Date().toISOString()})';
  if (!pipeline.includes(original)) {
    throw new Error("legacy pipeline asset is not at the expected revision (automatic running state)");
  }
  pipeline = pipeline.replace(original, replacement);
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

// A late completion event from the previous phase can arrive after a new
// Start has already published `pipeline-project-status: running`. Do not let
// that stale event turn the footer back into a Start button while the current
// project is still running.
const stageCompletionRunningGuard = 'e.payload.processingMode==="automatic"||this.setProjectRunning(e.payload.projectId,!1)';
const guardedStageCompletion = guardedStageCompletionMarker;
if (pipeline.includes(stageCompletionRunningGuard) && !pipeline.includes(guardedStageCompletion)) {
  pipeline = pipeline.replace(stageCompletionRunningGuard, guardedStageCompletion);
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

const automaticErrorMarker = 'this.error=a.message,this.setProjectRunning(a.projectId,!1),o().updateProjectError?.(a.projectId,a.message,a.code,a.stage)';
if (!pipeline.includes('a.automaticActive?true:!1')) {
  if (!pipeline.includes(automaticErrorMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (automatic retry state)");
  }
  pipeline = pipeline.replace(
    automaticErrorMarker,
    'this.error=a.message,this.setProjectRunning(a.projectId,a.automaticActive?true:!1),o().updateProjectError?.(a.projectId,a.message,a.code,a.stage)',
  );
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

const alreadyRunningStartMarker = 'this.currentMode=e||null,this.setProjectRunning(t,!1)';
if (!pipeline.includes('a?.data?.alreadyRunning||this.setProjectRunning')) {
  if (!pipeline.includes(alreadyRunningStartMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (already running start state)");
  }
  pipeline = pipeline.replace(
    alreadyRunningStartMarker,
    'this.currentMode=e||null,a?.data?.alreadyRunning||this.setProjectRunning(t,!1)',
  );
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

// A transport error can reject the bridge command after the server has
// admitted the worker. Preserve Pause while the project DTO still says
// running; only a durable pending/completed status is allowed to expose Start.
const startTransportFailureMarker = 'catch(a){this.setProjectRunning(t,!1),o().updateProjectError?.(t,a instanceof Error?a.message:"启动流水线失败","PIPELINE_ERROR"),this.error=a instanceof Error?a.message:"启动流水线失败"}';
const startTransportFailureReplacement = 'catch(a){const n=o().projects?.find(e=>e.id===t)?.status===i.RUNNING;this.setProjectRunning(t,n),o().updateProjectError?.(t,a instanceof Error?a.message:"启动流水线失败","PIPELINE_ERROR"),this.error=a instanceof Error?a.message:"启动流水线失败"}';
if (!pipeline.includes(startTransportFailureReplacement)) {
  if (!pipeline.includes(startTransportFailureMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (transport failure running state)");
  }
  pipeline = pipeline.replace(startTransportFailureMarker, startTransportFailureReplacement);
  await writeFile(pipelineAssetPath, pipeline, "utf8");
}

// The previous footer consumed only the latest chapter-title array.  In
// automatic mode summary/identification and rewrite run together, so one lane
// could replace the other's labels. Keep structured per-project task rows in
// the shared store and render them independently of the selected reader stage.
const activeTaskPatches = [
  ["activeChapterTitles:[],activeChapterTitlesByProject:{},lastStageStart:", "activeChapterTitles:[],activeChapterTitlesByProject:{},activeTaskLogsByProject:{},lastStageStart:"],
  ["activeChapterTitlesForProject:t=>e=>t.activeChapterTitlesByProject[e]||[],recentLogs:", "activeChapterTitlesForProject:t=>e=>t.activeChapterTitlesByProject[e]||[],activeTaskLogsForProject:t=>e=>t.activeTaskLogsByProject[e]||[],recentLogs:"],
  ["setProjectActiveChapterTitles(t,e){if(!t)return;this.activeChapterTitlesByProject={...this.activeChapterTitlesByProject,[t]:e};this.currentProjectId===t&&(this.activeChapterTitles=e)},setCurrentProject(t)", "setProjectActiveChapterTitles(t,e){if(!t)return;this.activeChapterTitlesByProject={...this.activeChapterTitlesByProject,[t]:e};this.currentProjectId===t&&(this.activeChapterTitles=e)},setProjectActiveTaskLogs(t,e){if(!t)return;const s=[],n=new Set;for(const a of Array.isArray(e)?e:[]){if(!a)continue;const i=`${a.operation||a.stageName||\"task\"}:${a.chapterId||a.chapterTitle||a.label||\"\"}:${a.taskId||a.windowId||a.sceneIndex||\"\"}`;n.has(i)||(n.add(i),s.push(a))}this.activeTaskLogsByProject={...this.activeTaskLogsByProject,[t]:s}},setCurrentProject(t)"],
  ["this.setProjectActiveChapterTitles(e.payload.projectId,[]),e.payload.processingMode===\"automatic\"||o().projects.find(t=>t.id===e.payload.projectId)?.status===i.RUNNING||this.setProjectRunning", "this.setProjectActiveChapterTitles(e.payload.projectId,[]),e.payload.stage===4||this.setProjectActiveTaskLogs(e.payload.projectId,[]),e.payload.processingMode===\"automatic\"||o().projects.find(t=>t.id===e.payload.projectId)?.status===i.RUNNING||this.setProjectRunning"],
  ["this.setProjectActiveChapterTitles(e.payload.projectId,d);this.setProjectRunning(e.payload.projectId,c===p.RUNNING);", "this.setProjectActiveChapterTitles(e.payload.projectId,d);this.setProjectActiveTaskLogs(e.payload.projectId,e.payload.activeTaskLogs);this.setProjectRunning(e.payload.projectId,e.payload.automaticActive||c===p.RUNNING);"],
  ["this.setProjectRunning(e.payload.projectId,!1),this.setProjectActiveChapterTitles(e.payload.projectId,[]),this.updatePipelineComplete", "this.setProjectRunning(e.payload.projectId,!1),this.setProjectActiveChapterTitles(e.payload.projectId,[]),this.setProjectActiveTaskLogs(e.payload.projectId,[]),this.updatePipelineComplete"],
  ["this.setProjectRunning(e.payload.projectId,!1),this.setProjectActiveChapterTitles(e.payload.projectId,[]),this.updatePipelineCancelled", "this.setProjectRunning(e.payload.projectId,!1),this.setProjectActiveChapterTitles(e.payload.projectId,[]),this.setProjectActiveTaskLogs(e.payload.projectId,[]),this.updatePipelineCancelled"],
  ["this.lastChapterStageStatus=null,this.activeChapterTitles=[],this.activeChapterTitlesByProject={},this.lastStageStart=", "this.lastChapterStageStatus=null,this.activeChapterTitles=[],this.activeChapterTitlesByProject={},this.activeTaskLogsByProject={},this.lastStageStart="],
  ["delete e[t];this.activeChapterTitlesByProject=e;this.runningProjectIds=", "delete e[t];this.activeChapterTitlesByProject=e;const s={...this.activeTaskLogsByProject};delete s[t];this.activeTaskLogsByProject=s;this.runningProjectIds="],
];
activeTaskPatches.push([
  'this.setProjectRunning(e.payload.projectId,c===p.RUNNING);e.payload.automaticActive||this.updateChapterStageStatus',
  'this.setProjectRunning(e.payload.projectId,e.payload.automaticActive||c===p.RUNNING);e.payload.automaticActive||this.updateChapterStageStatus',
]);
let activeTasksChanged = false;
// The checked-in legacy bundle may already contain the first active-task
// setter while still accepting duplicate rows. Migrate that intermediate
// shape before applying the rest of the active-task patches.
const simpleActiveTaskSetter = 'setProjectActiveChapterTitles(t,e){if(!t)return;this.activeChapterTitlesByProject={...this.activeChapterTitlesByProject,[t]:e};this.currentProjectId===t&&(this.activeChapterTitles=e)},setProjectActiveTaskLogs(t,e){if(!t)return;const s=Array.isArray(e)?e.filter(Boolean):[];this.activeTaskLogsByProject={...this.activeTaskLogsByProject,[t]:s}},setCurrentProject(t)';
const deduplicatingActiveTaskSetter = activeTaskPatches[2][1];
if (!pipeline.includes(deduplicatingActiveTaskSetter) && pipeline.includes(simpleActiveTaskSetter)) {
  pipeline = pipeline.replace(simpleActiveTaskSetter, deduplicatingActiveTaskSetter);
  activeTasksChanged = true;
}
for (const [patchIndex, [original, replacement]] of activeTaskPatches.entries()) {
  if (pipeline.includes(replacement)) continue;
  // The monotonic task setter below is a newer migration of the same
  // active-task patch. Treat it as already applied when rerunning the build.
  if (!pipeline.includes(original)) {
    if (patchIndex === 1 && pipeline.includes("activeTaskLogsForProject:t=>e=>t.activeTaskLogsByProject[e]||[],chapterStageStatusForProject")) continue;
    if (patchIndex === 2 && (pipeline.includes("setProjectActiveChapterTitlesFromTasks") || pipeline.includes("this.activeTaskLogsByProject[t]||[]"))) continue;
    if (patchIndex === 4 && pipeline.includes("setProjectActiveChapterTitlesFromTasks")) continue;
    if (patchIndex === 7 && pipeline.includes("chapterStageStatusesByProject={},this.chapterStageStatusSequence=0")) continue;
    if (patchIndex === 8 && pipeline.includes("const n={...this.chapterStageStatusesByProject}")) continue;
    throw new Error(`legacy pipeline asset is not at the expected revision (active task logs ${patchIndex})`);
  }
  pipeline = pipeline.replace(original, replacement);
  activeTasksChanged = true;
}
// Progress events are complete snapshots. Keep only the current frame so a
// long book cannot accumulate hundreds of historical “进行中” rows. Older
// checked-in bundles used a monotonic merge here; migrate that shape back to
// the snapshot setter before writing the asset.
const taskSetterStart = pipeline.indexOf("setProjectActiveTaskLogs(t,e){");
const taskSetterEnd = pipeline.indexOf("},setCurrentProject(t)", taskSetterStart);
if (taskSetterStart >= 0 && taskSetterEnd > taskSetterStart) {
  const taskSetter = pipeline.slice(taskSetterStart, taskSetterEnd + 1);
  if (taskSetter.includes("const c=new Map")) {
    const snapshotTaskSetter = `setProjectActiveTaskLogs(t,e){if(!t)return;const s=[],n=new Set;for(const a of Array.isArray(e)?e:[]){if(!a)continue;const i=\`\${a.operation||a.stageName||"task"}:\${a.chapterId||a.chapterTitle||a.label||""}:\${a.taskId||a.windowId||a.sceneIndex||""}\`;if(n.has(i))continue;n.add(i),s.push(a)}this.activeTaskLogsByProject={...this.activeTaskLogsByProject,[t]:s}}`;
    pipeline = pipeline.slice(0, taskSetterStart) + snapshotTaskSetter + pipeline.slice(taskSetterEnd + 1);
    activeTasksChanged = true;
  }
}
// Preserve separate rewrite subtasks when the active-task store receives more
// than one scene for the same chapter. Older bundles keyed only by operation
// and chapter, which collapsed allocation and all scene rows into one entry.
const legacyActiveTaskKey = 'const i=`${a.operation||a.stageName||"task"}:${a.chapterId||a.chapterTitle||a.label||""}`;';
const detailedActiveTaskKey = 'const i=`${a.operation||a.stageName||"task"}:${a.chapterId||a.chapterTitle||a.label||""}:${a.taskId||a.windowId||a.sceneIndex||""}`;';
if (pipeline.includes(legacyActiveTaskKey) && !pipeline.includes(detailedActiveTaskKey)) {
  pipeline = pipeline.replace(legacyActiveTaskKey, detailedActiveTaskKey);
  activeTasksChanged = true;
}
// Keep the final rewrite scene rows available after a failed/pending rewrite
// so the user can see which scene succeeded before pressing retry. Summary
// and identification stage transitions still clear their transient rows.
const rewriteStageCompletionClear = 'this.setProjectActiveChapterTitles(e.payload.projectId,[]),this.setProjectActiveTaskLogs(e.payload.projectId,[]),e.payload.processingMode==="automatic"||o().projects.find(t=>t.id===e.payload.projectId)?.status===i.RUNNING||this.setProjectRunning';
const rewriteStageCompletionKeep = 'this.setProjectActiveChapterTitles(e.payload.projectId,[]),e.payload.stage===4||this.setProjectActiveTaskLogs(e.payload.projectId,[]),e.payload.processingMode==="automatic"||o().projects.find(t=>t.id===e.payload.projectId)?.status===i.RUNNING||this.setProjectRunning';
if (pipeline.includes(rewriteStageCompletionClear) && !pipeline.includes(rewriteStageCompletionKeep)) {
  pipeline = pipeline.replace(rewriteStageCompletionClear, rewriteStageCompletionKeep);
  activeTasksChanged = true;
}
const pendingRewriteStatusClear = 'a.status!==i.RUNNING&&(this.setProjectActiveChapterTitles(a.projectId,[]),this.setProjectActiveTaskLogs(a.projectId,[])),o().updateProjectStatus';
const pendingRewriteStatusKeep = 'a.status!==i.RUNNING&&a.currentStage!==4&&(this.setProjectActiveChapterTitles(a.projectId,[]),this.setProjectActiveTaskLogs(a.projectId,[])),o().updateProjectStatus';
if (pipeline.includes(pendingRewriteStatusClear) && !pipeline.includes(pendingRewriteStatusKeep)) {
  pipeline = pipeline.replace(pendingRewriteStatusClear, pendingRewriteStatusKeep);
  activeTasksChanged = true;
}
const startTaskClearMarker = 'this.error=null;this.updatePipelineCancelled(null);this.setProjectRunning(t,!0);';
const startTaskClearReplacement = 'this.error=null;this.updatePipelineCancelled(null);this.setProjectRunning(t,!0);this.setProjectActiveTaskLogs(t,[]);';
if (pipeline.includes(startTaskClearMarker) && !pipeline.includes(startTaskClearReplacement)) {
  pipeline = pipeline.replace(startTaskClearMarker, startTaskClearReplacement);
  activeTasksChanged = true;
}
if (activeTasksChanged) await writeFile(pipelineAssetPath, pipeline, "utf8");

// A progress frame can contain several chapters at once.  The legacy store
// previously exposed only `lastChapterStageStatus`, so concurrent frames for
// another chapter could overwrite the selected chapter's event before the
// detail view reacted.  Keep one status per project and chapter, while
// retaining the old field as inert compatibility state for older consumers.
const chapterStatusStateMarker = "lastChapterStageStatus:null,activeChapterTitles:";
const chapterStatusStateReplacement = "lastChapterStageStatus:null,chapterStageStatusesByProject:{},chapterStageStatusSequence:0,activeChapterTitles:";
if (!pipeline.includes("chapterStageStatusesByProject:{}")) {
  if (!pipeline.includes(chapterStatusStateMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (chapter status state)");
  }
  pipeline = pipeline.replace(chapterStatusStateMarker, chapterStatusStateReplacement);
}

const chapterStatusGetterMarker = "activeTaskLogsForProject:t=>e=>t.activeTaskLogsByProject[e]||[],recentLogs:";
const chapterStatusGetterReplacement = "activeTaskLogsForProject:t=>e=>t.activeTaskLogsByProject[e]||[],chapterStageStatusForProject:t=>e=>t.chapterStageStatusesByProject[e]||{},recentLogs:";
if (!pipeline.includes("chapterStageStatusForProject:t=>e=>")) {
  if (!pipeline.includes(chapterStatusGetterMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (chapter status getter)");
  }
  pipeline = pipeline.replace(chapterStatusGetterMarker, chapterStatusGetterReplacement);
}

const chapterStatusActionMarker = "updateChapterStageStatus(t){this.lastChapterStageStatus=t}";
const chapterStatusActionReplacement = "updateChapterStageStatus(t){if(!t?.projectId)return;const e=t.projectId,s=t.chapterId||`__stage:${t.stage??\"\"}`,n=(this.chapterStageStatusSequence||0)+1,o={...t,sequence:n},a={...this.chapterStageStatusesByProject[e]||{},[s]:o};this.chapterStageStatusSequence=n,this.chapterStageStatusesByProject={...this.chapterStageStatusesByProject,[e]:a}}";
if (!pipeline.includes(chapterStatusActionReplacement)) {
  if (!pipeline.includes(chapterStatusActionMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (chapter status action)");
  }
  pipeline = pipeline.replace(chapterStatusActionMarker, chapterStatusActionReplacement);
}

const visibleChapterTitlesActionMarker = "setProjectActiveChapterTitles(t,e){if(!t)return;this.activeChapterTitlesByProject={...this.activeChapterTitlesByProject,[t]:e};this.currentProjectId===t&&(this.activeChapterTitles=e)},setProjectActiveTaskLogs";
const visibleChapterTitlesActionReplacement = "setProjectActiveChapterTitles(t,e){if(!t)return;this.activeChapterTitlesByProject={...this.activeChapterTitlesByProject,[t]:e};this.currentProjectId===t&&(this.activeChapterTitles=e)},setProjectActiveChapterTitlesFromTasks(t,e,s,n){if(!t)return;const o=Array.isArray(e)?e:[],c=o.length?o.filter(a=>{const i=a?.status;return i===\"running\"||i===\"queued\"||i==null&&n===\"running\"}):[],d=[...c.filter(a=>a?.status!==\"queued\"),...c.filter(a=>a?.status===\"queued\").slice(0,3)],i=[],r=new Set;for(const a of d){const l=a?.chapterId||a?.chapterTitle;if(!l||r.has(l))continue;r.add(l),i.push(a.chapterTitle||String(l))}this.setProjectActiveChapterTitles(t,o.length?i:Array.isArray(s)?[...new Set(s.filter(Boolean))]:[])},setProjectActiveTaskLogs";
if (!pipeline.includes("setProjectActiveChapterTitlesFromTasks")) {
  if (!pipeline.includes(visibleChapterTitlesActionMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (visible chapter titles)");
  }
  pipeline = pipeline.replace(visibleChapterTitlesActionMarker, visibleChapterTitlesActionReplacement);
}

const progressTitleSetterMarker = "this.setProjectActiveChapterTitles(e.payload.projectId,d);this.setProjectActiveTaskLogs(e.payload.projectId,e.payload.activeTaskLogs);";
const progressTitleSetterReplacement = "this.setProjectActiveTaskLogs(e.payload.projectId,e.payload.activeTaskLogs);this.setProjectActiveChapterTitlesFromTasks(e.payload.projectId,e.payload.activeTaskLogs,d,c);";
if (!pipeline.includes(progressTitleSetterReplacement)) {
  if (!pipeline.includes(progressTitleSetterMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (progress title projection)");
  }
  pipeline = pipeline.replace(progressTitleSetterMarker, progressTitleSetterReplacement);
}
// Automatic progress describes the aggregate pool. Per-chapter status events
// own chapter state, so the aggregate running flag must not overwrite a failed
// or completed chapter merely because its title was in the latest frame.
const aggregateProgressStart = pipeline.indexOf('r("pipeline-progress",e=>{');
const aggregateProgressEnd = pipeline.indexOf('r("pipeline-chapter-status"', aggregateProgressStart);
if (aggregateProgressStart < 0 || aggregateProgressEnd < 0) throw new Error("legacy pipeline asset is not at the expected revision (aggregate progress state)");
let aggregateProgress = pipeline.slice(aggregateProgressStart, aggregateProgressEnd);
if (!aggregateProgress.includes('e.payload.automaticActive||this.updateChapterStageStatus')) {
  aggregateProgress = aggregateProgress.replace('this.updateChapterStageStatus(', 'e.payload.automaticActive||this.updateChapterStageStatus(');
  pipeline = pipeline.slice(0, aggregateProgressStart) + aggregateProgress + pipeline.slice(aggregateProgressEnd);
}

const clearChapterStatusMarker = "this.lastChapterStageStatus=null,this.activeChapterTitles=[],this.activeChapterTitlesByProject={},this.activeTaskLogsByProject={},this.lastStageStart=";
const clearChapterStatusReplacement = "this.lastChapterStageStatus=null,this.chapterStageStatusesByProject={},this.chapterStageStatusSequence=0,this.activeChapterTitles=[],this.activeChapterTitlesByProject={},this.activeTaskLogsByProject={},this.lastStageStart=";
if (!pipeline.includes(clearChapterStatusReplacement)) {
  if (!pipeline.includes(clearChapterStatusMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (clear chapter statuses)");
  }
  pipeline = pipeline.replace(clearChapterStatusMarker, clearChapterStatusReplacement);
}

const clearProjectStatusMarker = "delete e[t];this.activeChapterTitlesByProject=e;const s={...this.activeTaskLogsByProject};delete s[t];this.activeTaskLogsByProject=s;this.runningProjectIds=";
const clearProjectStatusReplacement = "delete e[t];this.activeChapterTitlesByProject=e;const s={...this.activeTaskLogsByProject};delete s[t];this.activeTaskLogsByProject=s;const n={...this.chapterStageStatusesByProject};delete n[t];this.chapterStageStatusesByProject=n;this.runningProjectIds=";
if (!pipeline.includes(clearProjectStatusReplacement)) {
  if (!pipeline.includes(clearProjectStatusMarker)) {
    throw new Error("legacy pipeline asset is not at the expected revision (clear project statuses)");
  }
  pipeline = pipeline.replace(clearProjectStatusMarker, clearProjectStatusReplacement);
}

await writeFile(pipelineAssetPath, pipeline, "utf8");

// A retryable automatic error is still an active project. Preserve the
// running status when the project store records its error so the footer keeps
// showing Pause and the active event log instead of exposing Start.
let project = await readFile(projectAssetPath, "utf8");
// Preserving a previous error must not change the fresh project status. In
// automatic mode one rewrite batch can fail while summary/identification is
// still active; a refresh of that project must keep its running status.
project = project.replace('mergeProjectError=(r,t)=>t?.errorInfo&&!r?.errorInfo?{...r,status:n.PENDING,errorInfo:t.errorInfo}:r', 'mergeProjectError=(r,t)=>t?.errorInfo&&!r?.errorInfo?{...r,errorInfo:t.errorInfo}:r');
const projectErrorMarker = 'updateProjectError(r,t,e,a){const s={message:t,...e?{code:e}:{},...a!==void 0?{stage:a}:{}};const c=this.projects.findIndex(i=>i.id===r);c!==-1&&(this.projects[c]={...this.projects[c],status:n.PENDING,errorInfo:s}),this.currentProject?.id===r&&(this.currentProject={...this.currentProject,status:n.PENDING,errorInfo:s})}';
const projectErrorReplacement = 'updateProjectError(r,t,e,a){const s={message:t,...e?{code:e}:{},...a!==void 0?{stage:a}:{}};const c=this.projects.findIndex(i=>i.id===r),i=c!==-1&&this.projects[c]?.status===n.RUNNING;c!==-1&&(this.projects[c]={...this.projects[c],status:i?n.RUNNING:n.PENDING,errorInfo:s}),this.currentProject?.id===r&&(this.currentProject={...this.currentProject,status:this.currentProject.status===n.RUNNING?n.RUNNING:n.PENDING,errorInfo:s})}';
if (!project.includes(projectErrorReplacement)) {
  if (!project.includes(projectErrorMarker)) throw new Error("legacy project asset is not at the expected revision (automatic error status)");
  project = project.replace(projectErrorMarker, projectErrorReplacement);
}

// Page-aware chapter loading is kept as a separate store action so existing
// callers of getChapters() continue to receive the legacy array response.
// The force flag used by quality retry must switch to get_project, because
// list_chapters returns only the current page and cannot find short chapters
// that live on another page.
const getChaptersMarker = 'async getChapters(r,t=!1){try{const e=await o("list_chapters",{projectId:r,includeIgnored:t});if(e.success&&e.data){const s=e.data.chapters||[];return this.currentProject?.id===r&&(this.currentChapters=s),s}return[]}catch(e){return console.error("获取章节列表失败:",e),[]}}';
const getChapterPageMethod = 'async getChapterPage(r,t={}){try{const e=await o("list_chapters",{projectId:r,...t});return e}catch(e){return console.error("获取章节分页失败:",e),{success:!1,error:{message:e instanceof Error?e.message:"获取章节分页失败"}}}}';
const getChaptersWithRewriteStatistics = 'async getChapters(r,t=!1){try{const e=await o("list_chapters",{projectId:r,includeIgnored:t});if(e.success&&e.data){const s=e.data.chapters||[],n=e.data.rewriteStatistics;return this.currentProject?.id===r&&(this.currentChapters=s,n&&typeof n==="object"&&(this.currentProject={...this.currentProject,rewriteStatistics:n})),s}return[]}catch(e){return console.error("获取章节列表失败:",e),[]}}';
if (!project.includes('rewriteStatistics:n')) {
  if (!project.includes(getChaptersMarker)) throw new Error("legacy project asset is not at the expected revision (rewrite statistics refresh)");
  project = project.replace(getChaptersMarker, getChaptersWithRewriteStatistics);
}
if (!project.includes('async getChapterPage(')) {
  const getChaptersAnchor = project.includes(getChaptersMarker) ? getChaptersMarker : getChaptersWithRewriteStatistics;
  if (!project.includes(getChaptersAnchor)) throw new Error("legacy project asset is not at the expected revision (chapter page store)");
  project = project.replace(getChaptersAnchor, `${getChaptersAnchor},${getChapterPageMethod}`);
}
const projectWideChaptersMarker = getChaptersWithRewriteStatistics;
const projectWideChaptersReplacement = 'async getChapters(r,t=!1){try{const e=await o(t?"get_project":"list_chapters",t?{id:r}:{projectId:r,includeIgnored:t});if(e.success&&e.data){const s=e.data.chapters||[],n=t?e.data.project?.rewriteStatistics:e.data.rewriteStatistics;return this.currentProject?.id===r&&(this.currentChapters=s,n&&typeof n==="object"&&(this.currentProject={...this.currentProject,rewriteStatistics:n})),s}return[]}catch(e){return console.error("获取章节列表失败:",e),[]}}';
if (!project.includes('o(t?"get_project":"list_chapters"')) {
  if (!project.includes(projectWideChaptersMarker)) throw new Error("legacy project asset is not at the expected revision (project-wide quality retry chapters)");
  project = project.replace(projectWideChaptersMarker, projectWideChaptersReplacement);
}
await writeFile(projectAssetPath, project, "utf8");

await import("./patch-legacy-read-model.mjs");

// The selected chapter detail must react to its own event even when other
// chapters finish at the same time.  The read-model migration above keeps the
// compact route watcher compatible with older bundles; replace the remaining
// single-value watcher after that migration with the per-project aggregate.
let hydratedProgress = await readFile(assetPath, "utf8");
// Rewrite statistics are served as a project-level aggregate because the
// chapter list is paged.  Prefer those counters when available and retain the
// chapter-array calculation as a compatibility fallback for older servers.
const rewritePanelMarker = 'm=K(null),E=S(()=>r.selectedStage===k.REWRITE||r.currentStage===k.REWRITE),t=S(()=>h.currentChapters.filter(g=>g.needsRewrite&&!isQualityTooShort(h.currentProject,g)&&g.stageStatus?.[4]?.status===x.ERROR).length),s=S(()=>h.currentChapters.filter(u=>u.needsRewrite&&isQualityTooShort(h.currentProject,u)).length),n=S(()=>h.currentChapters.filter(g=>g.needsRewrite).length),a=S(()=>h.currentChapters.filter(g=>g.needsRewrite?g.stageStatus?.[4]?.status===x.COMPLETED&&(!!g.rewrittenContent||g.rewriteTextAvailable===!0):!1).length)';
const rewritePanelReplacement = 'm=K(null),E=S(()=>r.selectedStage===k.REWRITE||r.currentStage===k.REWRITE),v=S(()=>{const g=h.currentProject?.rewriteStatistics;return g&&typeof g==="object"?g:null}),t=S(()=>{const g=v.value?.failed;return Number.isFinite(Number(g))?Number(g):h.currentChapters.filter(g=>g.needsRewrite&&!isQualityTooShort(h.currentProject,g)&&g.stageStatus?.[4]?.status===x.ERROR).length}),s=S(()=>{const g=v.value?.qualityShortfall;return Number.isFinite(Number(g))?Number(g):h.currentChapters.filter(u=>u.needsRewrite&&isQualityTooShort(h.currentProject,u)).length}),n=S(()=>{const g=v.value?.total;return Number.isFinite(Number(g))?Number(g):h.currentChapters.filter(g=>g.needsRewrite).length}),a=S(()=>{const g=v.value?.completed;return Number.isFinite(Number(g))?Number(g):h.currentChapters.filter(g=>g.needsRewrite?g.stageStatus?.[4]?.status===x.COMPLETED&&(!!g.rewrittenContent||g.rewriteTextAvailable===!0):!1).length})';
if (!hydratedProgress.includes('rewriteStatistics')) {
  if (!hydratedProgress.includes(rewritePanelMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (project rewrite statistics)");
  }
  hydratedProgress = hydratedProgress.replace(rewritePanelMarker, rewritePanelReplacement);
  await writeFile(assetPath, hydratedProgress, "utf8");
}
const qualityRetryCommandMarker = 'Z("regenerate_rewrite",{projectId:h.currentProject.id,chapterIds:u})';
const qualityRetryCommandReplacement = 'Z("retry_failed",{projectId:h.currentProject.id,chapterIds:u,rewriteOnly:!0,qualityRetry:!0})';
if (!hydratedProgress.includes(qualityRetryCommandReplacement)) {
  if (!hydratedProgress.includes(qualityRetryCommandMarker)) throw new Error("legacy Progress asset is not at the expected revision (quality retry command)");
  hydratedProgress = hydratedProgress.replace(qualityRetryCommandMarker, qualityRetryCommandReplacement);
  await writeFile(assetPath, hydratedProgress, "utf8");
}
const qualityRetryChapterMarker = 'const u=h.currentChapters.filter(b=>b.needsRewrite&&isQualityTooShort(h.currentProject,b)).map(b=>b.id);';
const qualityRetryChapterReplacement = 'const chapters=await h.getChapters(h.currentProject.id,!0),u=(Array.isArray(chapters)?chapters:h.currentChapters).filter(b=>b.needsRewrite&&isQualityTooShort(h.currentProject,b)).map(b=>b.id);';
if (!hydratedProgress.includes('const chapters=await h.getChapters(h.currentProject.id,!0)')) {
  if (!hydratedProgress.includes(qualityRetryChapterMarker)) {
    throw new Error("legacy Progress asset is not at the expected revision (all quality retry chapters)");
  }
  hydratedProgress = hydratedProgress.replace(qualityRetryChapterMarker, qualityRetryChapterReplacement);
  await writeFile(assetPath, hydratedProgress, "utf8");
}
// Statistics belong to the whole project. Previously the aggregate watcher
// returned early unless the selected chapter had an event, leaving failures
// in every other chapter invisible until the user selected one. Throttle
// refreshes without postponing them indefinitely during frequent scene events.
const selectedOnlyStatus = 'for(const ae of Object.values(M||{}))ae?.chapterId===f.value&&(!V||Number(ae.sequence||0)>Number(V.sequence||0))&&(V=ae);';
const projectStatus = 'for(const ae of Object.values(M||{}))ae?.chapterId&&(!V||Number(ae.sequence||0)>Number(V.sequence||0))&&(V=ae);';
hydratedProgress = hydratedProgress.replace(selectedOnlyStatus, projectStatus);
hydratedProgress = hydratedProgress.replace('De&&clearTimeout(De),De=setTimeout(async()=>{await ye(),De=null},ve)', 'De||(De=setTimeout(async()=>{try{await ye()}finally{De=null}},ve))');
await writeFile(assetPath, hydratedProgress, "utf8");
const legacySelectedChapterWatcher = "q(()=>E.lastChapterStageStatus,async M=>{";
const selectedChapterWatcherEnd = "}),q(()=>E.lastPipelineComplete";
const selectedChapterWatcherStart = hydratedProgress.indexOf(legacySelectedChapterWatcher);
const selectedChapterWatcherStop = selectedChapterWatcherStart < 0
  ? -1
  : hydratedProgress.indexOf(selectedChapterWatcherEnd, selectedChapterWatcherStart);
const selectedChapterWatcherReplacement = "q(()=>E.chapterStageStatusesByProject?.[l.value]||{},async M=>{let V=null;for(const ae of Object.values(M||{}))ae?.chapterId&&(!V||Number(ae.sequence||0)>Number(V.sequence||0))&&(V=ae);if(!V)return;const ae=V.chapterId,ve=Re.value.length>500?2e3:500;De||(De=setTimeout(async()=>{try{await ye()}finally{De=null}},ve)),ae&&ae===f.value&&setTimeout(async()=>{await _();if(!h.value)try{const loaded=await Z(\"get_chapter\",{id:ae,projectId:l.value}),position=m.currentChapters.findIndex(chapter=>chapter.id===ae);loaded?.success&&position>=0&&(m.currentChapters[position]={...m.currentChapters[position],...loaded.data})}catch(error){console.error(\"刷新改写章节详情失败\",error)}},500)}),q(()=>E.lastPipelineComplete";
if (!hydratedProgress.includes("q(()=>E.chapterStageStatusesByProject?.[l.value]||{},async M=>{")) {
  if (selectedChapterWatcherStart < 0 || selectedChapterWatcherStop < selectedChapterWatcherStart) {
    throw new Error("legacy Progress asset is not at the expected revision (selected chapter status watcher)");
  }
  hydratedProgress = hydratedProgress.slice(0, selectedChapterWatcherStart)
    + selectedChapterWatcherReplacement
    + hydratedProgress.slice(selectedChapterWatcherStop + selectedChapterWatcherEnd.length);
  await writeFile(assetPath, hydratedProgress, "utf8");
}

// ChapterNavigation used the same single event field for its local list.  It
// now consumes the newest sequence in the current project's aggregate, so a
// completion for chapter N cannot be lost behind a completion for chapter N+1.
hydratedProgress = await readFile(assetPath, "utf8");
const legacyNavigationWatcher = "q(()=>s.lastChapterStageStatus,v=>{v&&R(v)})";
const navigationWatcherReplacement = "q(()=>s.chapterStageStatusesByProject?.[m.projectId]||{},v=>{let C=null;for(const B of Object.values(v||{}))C&&Number(C.sequence||0)>=Number(B?.sequence||0)||(C=B);C&&R(C)})";
if (!hydratedProgress.includes(navigationWatcherReplacement)) {
  if (!hydratedProgress.includes(legacyNavigationWatcher)) {
    throw new Error("legacy Progress asset is not at the expected revision (chapter navigation watcher)");
  }
  hydratedProgress = hydratedProgress.replace(legacyNavigationWatcher, navigationWatcherReplacement);
  await writeFile(assetPath, hydratedProgress, "utf8");
}

// Classification totals must include compact rows, not just the handful of
// chapters whose full details have been opened in this WebView.
{
  let source = await readFile(assetPath, "utf8");
  // The bridge exposes the category document directly; older bundles expected
  // a categoryConfig wrapper. Accept both while preserving reactive loading.
  const wrappedCategory = 'u.success&&u.data?.categoryConfig?r.value=u.data.categoryConfig';
  if (source.includes(wrappedCategory)) {
    source = source.replace(wrappedCategory, 'u.success&&u.data?r.value=u.data.categoryConfig||u.data');
    await writeFile(assetPath, source, "utf8");
  }
  // Category IDs are the only values allowed in the provider response. The
  // display label belongs to the project template, and older bundles only
  // looked at categories[].id/name. Accept the newer snake_case fields and
  // the category map returned by imported or older templates as well.
  const categoryLookupReplacement = 'n=g=>{const u=s(),v=u?.identification??u,I=typeof g==="object"&&g!==null?String(g.id??g.categoryId??g.category_id??"").trim():String(g??"").trim(),b=v?.categoryMap??v?.category_map,C=b&&typeof b==="object"?b[I] : "",R=Array.isArray(v?.categories)?v.categories:[],T=R.find(y=>String(y?.id??y?.categoryId??y?.category_id??"").trim()===I),N=T?String(T.name??T.categoryName??T.category_name??T.label??"").trim():"";return typeof C==="string"&&C.trim()?C.trim():N||I}';
  const categoryLookupPreviousReplacement = 'n=g=>{const u=s(),v=u?.identification??u,b=v?.categoryMap??v?.category_map,C=b&&typeof b==="object"?b[String(g??"").trim()] : "",R=Array.isArray(v?.categories)?v.categories:[],T=R.find(y=>String(y?.id??y?.categoryId??y?.category_id??"").trim()===String(g??"").trim()),N=T?String(T.name??T.categoryName??T.category_name??T.label??"").trim():"";return typeof C==="string"&&C.trim()?C.trim():N||String(g??"")}';
  const categoryLookupMarker = 'n=g=>{const u=s();return u&&u.categories.find(y=>y.id===g)?.name||g}';
  if (!source.includes(categoryLookupReplacement)) {
    if (source.includes(categoryLookupPreviousReplacement)) {
      source = source.replace(categoryLookupPreviousReplacement, categoryLookupReplacement);
      await writeFile(assetPath, source, "utf8");
    } else if (source.includes(categoryLookupMarker)) {
      source = source.replace(categoryLookupMarker, categoryLookupReplacement);
      await writeFile(assetPath, source, "utf8");
    } else {
      throw new Error("legacy Progress asset is not at the expected revision (category display name lookup)");
    }
  }
  const marker = 'Bo=ie({__name:"StagePanelIdentify"';
  const start = source.indexOf(marker), end = source.indexOf('}),zo=le(Bo', start);
  if (start < 0 || end < 0) throw new Error("identify statistics panel missing");
  let panel = source.slice(start, end);
  if (!panel.includes('sceneStats=S(')) {
    const counterStart = panel.indexOf('E=S(()=>{const t={};');
    const counterEnd = panel.indexOf(';return(t,s)=>', counterStart);
    if (counterStart < 0 || counterEnd < 0) throw new Error("identify category counter missing");
    panel = panel.slice(0, counterStart) + 'categoryConfig=Lr(S(()=>r.currentProject?.id)),sceneStats=S(()=>identificationStatistics(r.currentChapters,id=>categoryConfig.getCategoryName(id))),E=S(()=>sceneStats.value.categories),kept=S(()=>r.currentChapters.filter(t=>!t.needsRewrite&&t.stageStatus?.[3]?.status===x.COMPLETED).length);q(()=>r.currentProject?.id,id=>{if(id)categoryConfig.loadCategoryConfig()},{immediate:!0})' + panel.slice(counterEnd);
    panel = panel.replace('O(m.value-h.value)', 'O(kept.value)')
      .replace('"待改写"', '"待改写章节"').replace('"保留原文"', '"保留原文章节"')
      .replace('s[2]||(s[2]=e("div",{class:"section-label"},"识别分类",-1))', 'e("div",{class:"section-label","data-renovel-scene-total":""},"识别分类（"+O(sceneStats.value.total)+" 个场景）",1)');
    source = source.slice(0, start) + panel + source.slice(end);
    source = 'import {identificationStatistics} from "../identification-statistics.js";\n' + source;
    await writeFile(assetPath, source, "utf8");
  }
}


// Preserve the source-bound scene decision and only announce a successful
// change after the shared bridge has committed it.
{
  const source = await readFile(assetPath, "utf8");
  const previous = 'T=r.selectedChapter.needsRewrite,R=!T,v=R?1:0,C=T?1:0;m.updateChapterNeedsRewrite(I,v),n.value=!0;try{await t("update_chapter",{id:I,data:{needsRewrite:v}})!==null?(d.value?z.success(R?"已标记为需要改写":"已取消改写标记"):z.success(R?"已恢复为需要改写":"已设置为保留原文"),R&&t("update_chapter_stage_status",{id:I,stage:k.IDENTIFY,ignored:!1}),h.updateChapterStageStatus({projectId:r.projectId,chapterId:I,status:x.COMPLETED,stage:k.IDENTIFY,timestamp:new Date().toISOString()})):m.updateChapterNeedsRewrite(I,C)}catch(B){m.updateChapterNeedsRewrite(I,C),z.error("操作失败: "+(B instanceof Error?B.message:"未知错误"))}';
  const next = 'R=!r.selectedChapter.needsRewrite,v=R?1:0;n.value=!0;try{const saved=await t("update_chapter",{id:I,projectId:r.projectId,data:{needsRewrite:v}});if(typeof saved?.needsRewrite!=="boolean")return;m.updateChapterNeedsRewrite(I,saved.needsRewrite?1:0);await m.getChapters(r.projectId,!0);z.success(saved.needsRewrite?"已恢复为需要改写":"已设置为保留原文")}catch(B){z.error(B instanceof Error?B.message:"操作失败")}';
  if (source.includes(previous)) await writeFile(assetPath, source.replace(previous, next), "utf8");
  else if (!source.includes(next)) throw new Error("chapter rewrite decision anchor missing");
}
