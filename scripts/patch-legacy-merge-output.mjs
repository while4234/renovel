import { readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';

export function patchMergeOutput(source) {
  const replace = (before, after) => {
    if (source.includes(after)) return;
    if (!source.includes(before)) throw new Error('Merge output patch anchor missing: ' + before.slice(0, 80));
    source = source.replace(before, after);
  };
  replace('mergeStats=K(null),a=S', 'mergeStats=K(null),statsLoading=K(!0),statsError=K(""),a=S');
  if (!source.includes('const loadMergeStats=async')) {
    const start = source.indexOf('let statsSequence=0;const stopStats=');
    const end = source.indexOf('Nt(()=>{statsSequence++;stopStats()});', start);
    if (start < 0 || end < 0) throw new Error('Merge statistics watcher missing');
    source = source.slice(0, start) + `let statsSequence=0,statsInFlight=null,statsProjectId="",statsRevision="";
const mergeStatsRevision=()=>{const project=r.currentProject||{};return [project.id||"",project.revision??project.updatedAt??project.updated_at??"",project.status||"",project.currentStage||"",project.rewrittenChapterCount??"",project.summaryCompletedCount??"",project.identificationCompletedCount??""].join("|")};
const loadMergeStats=async(force=!1)=>{
  const projectId=r.currentProject?.id;
  if(!projectId){statsProjectId="";statsRevision="";statsLoading.value=!1;return null;}
  if(statsProjectId&&statsProjectId!==projectId){mergeStats.value=null;statsRevision="";}
  const revision=mergeStatsRevision();
  if(!force&&statsProjectId===projectId&&statsRevision===revision&&mergeStats.value)return mergeStats.value;
  if(statsInFlight?.projectId===projectId&&statsInFlight.revision===revision)return statsInFlight.promise;
  const sequence=++statsSequence;statsProjectId=projectId;statsLoading.value=!0;statsError.value="";
  const promise=(async()=>{try{
    const response=await Z("get_export_statistics",{projectId,force});
    if(sequence!==statsSequence||r.currentProject?.id!==projectId)return null;
    if(!response.success)throw new Error(response.error?.message||"读取导出统计失败");
    mergeStats.value=response.data;statsRevision=revision;return response.data;
  }catch(error){if(sequence===statsSequence&&r.currentProject?.id===projectId)statsError.value=error.message||"读取导出统计失败";return null;}
  finally{if(sequence===statsSequence)statsLoading.value=!1;}})();
  statsInFlight={projectId,revision,promise};
  try{return await promise;}finally{if(statsInFlight?.promise===promise)statsInFlight=null;}
};
const refreshMergeStats=()=>loadMergeStats(!0);
const stopStats=q(mergeStatsRevision,()=>loadMergeStats(!0),{immediate:!0});
const onMergeStatsStage=event=>{const detail=event?.detail||{},stage=Number(detail.stage);if(Number.isFinite(stage)&&stage<4)return;if(!detail.projectId||detail.projectId===r.currentProject?.id)void refreshMergeStats();};
Se(()=>{window.addEventListener("pipeline-stage-complete",onMergeStatsStage);});
Nt(()=>{statsSequence++;statsInFlight=null;stopStats();window.removeEventListener("pipeline-stage-complete",onMergeStatsStage);});
` + source.slice(end + 'Nt(()=>{statsSequence++;stopStats()});'.length);
  }
  const oldStatsBlockStart = source.indexOf('let statsSequence=0;');
  const oldStatsBlockEnd = source.indexOf('Nt(()=>{statsSequence++;stopStats()});', oldStatsBlockStart);
  if (oldStatsBlockStart >= 0 && oldStatsBlockEnd >= oldStatsBlockStart && !source.includes('statsInFlight=null,statsProjectId')) {
    const oldStatsBlock = source.slice(oldStatsBlockStart, oldStatsBlockEnd + 'Nt(()=>{statsSequence++;stopStats()});'.length);
    const stableStatsBlock = `let statsSequence=0,statsInFlight=null,statsProjectId="",statsRevision="";
const mergeStatsRevision=()=>{const project=r.currentProject||{};return [project.id||"",project.revision??project.updatedAt??project.updated_at??"",project.status||"",project.currentStage||"",project.rewrittenChapterCount??"",project.summaryCompletedCount??"",project.identificationCompletedCount??""].join("|")};
const loadMergeStats=async(force=!1)=>{
  const projectId=r.currentProject?.id;
  if(!projectId){statsProjectId="";statsRevision="";statsLoading.value=!1;return null;}
  if(statsProjectId&&statsProjectId!==projectId){mergeStats.value=null;statsRevision="";}
  const revision=mergeStatsRevision();
  if(!force&&statsProjectId===projectId&&statsRevision===revision&&mergeStats.value)return mergeStats.value;
  if(statsInFlight?.projectId===projectId&&statsInFlight.revision===revision)return statsInFlight.promise;
  const sequence=++statsSequence;statsProjectId=projectId;statsLoading.value=!0;statsError.value="";
  const promise=(async()=>{try{const response=await Z("get_export_statistics",{projectId,force});if(sequence!==statsSequence||r.currentProject?.id!==projectId)return null;if(!response.success)throw new Error(response.error?.message||"读取导出统计失败");mergeStats.value=response.data;statsRevision=revision;return response.data;}catch(error){if(sequence===statsSequence&&r.currentProject?.id===projectId)statsError.value=error.message||"读取导出统计失败";return null;}finally{if(sequence===statsSequence)statsLoading.value=!1;}})();
  statsInFlight={projectId,revision,promise};try{return await promise;}finally{if(statsInFlight?.promise===promise)statsInFlight=null;}
};
const refreshMergeStats=()=>loadMergeStats(!0);
const stopStats=q(mergeStatsRevision,()=>loadMergeStats(!0),{immediate:!0});
const onMergeStatsStage=event=>{const detail=event?.detail||{},stage=Number(detail.stage);if(Number.isFinite(stage)&&stage<4)return;if(!detail.projectId||detail.projectId===r.currentProject?.id)void refreshMergeStats();};
Se(()=>{window.addEventListener("pipeline-stage-complete",onMergeStatsStage);});
Nt(()=>{statsSequence++;statsInFlight=null;stopStats();window.removeEventListener("pipeline-stage-complete",onMergeStatsStage);});`;
    source = source.replace(oldStatsBlock, stableStatsBlock);
  }
  // Migrate bundles produced by the first stable-revision version.  The
  // revision watcher must force a bridge refresh so a previous project-level
  // pending promise cannot be reused after the revision changes.
  source = source.replace(
    'const stopStats=q(mergeStatsRevision,loadMergeStats,{immediate:!0});',
    'const stopStats=q(mergeStatsRevision,()=>loadMergeStats(!0),{immediate:!0});',
  );
  source = source.replace(
    'const onMergeStatsStage=event=>{const detail=event?.detail||{};if(!detail.projectId||detail.projectId===r.currentProject?.id)void refreshMergeStats();};',
    'const onMergeStatsStage=event=>{const detail=event?.detail||{},stage=Number(detail.stage);if(Number.isFinite(stage)&&stage<4)return;if(!detail.projectId||detail.projectId===r.currentProject?.id)void refreshMergeStats();};',
  );
  source = source.replaceAll(
    '  if(!projectId){statsProjectId="";statsRevision="";statsLoading.value=!1;return null;}\n  const revision=',
    '  if(!projectId){statsProjectId="";statsRevision="";statsLoading.value=!1;return null;}\n  if(statsProjectId&&statsProjectId!==projectId){mergeStats.value=null;statsRevision="";}\n  const revision=',
  );
  source = source.replaceAll(
    'return [project.id||"",project.status||"",project.currentStage||"",project.rewrittenChapterCount??"",project.summaryCompletedCount??"",project.identificationCompletedCount??""].join("|")',
    'return [project.id||"",project.revision??project.updatedAt??project.updated_at??"",project.status||"",project.currentStage||"",project.rewrittenChapterCount??"",project.summaryCompletedCount??"",project.identificationCompletedCount??""].join("|")',
  );
  // An unavailable count is not zero. Export remains available while counts
  // load or fail; the immutable export planner validates the actual contents.
  if (!source.includes('renovel-merge-stat-status')) {
    replace('e("div",si,[e("div",ri,[', 'e("div",si,[e("p",{class:"renovel-merge-stat-status",role:"status","aria-live":"polite"},statsError.value||(statsLoading.value?"正在计算导出统计…":""),1),e("button",{type:"button",class:"action-btn",style:{display:statsError.value?"":"none"},onClick:refreshMergeStats},"重试统计",4),e("div",{...ri,style:{display:mergeStats.value?"":"none"}},[');
  } else {
    source = source.replaceAll('onClick:loadMergeStats', 'onClick:refreshMergeStats');
  }
  replace('e("div",hi,[e("div",gi,[', 'e("div",{...hi,style:{display:mergeStats.value?"":"none"}},[e("div",gi,[');
  replace('O(b(f.value)),1)])])]),e("div",{...hi', 'O(b(f.value)),1)])])],4),e("div",{...hi');
  replace('O(i.value),1)])])]),e("section",{class:"renovel-merge-export"', 'O(i.value),1)])])],4),e("section",{class:"renovel-merge-export"');
  source = source.replaceAll('disabled:mergeBusy.value||!o.value', 'disabled:mergeBusy.value||!r.currentProject?.id');

  if (!source.includes('const loadMergeIllustrationsForChapter=async') && !source.includes('const loadMergeIllustrations=async')) {
    const stage = source.indexOf('__name:"StageDetailMerge"');
    const start = source.indexOf('P=async()=>{', stage);
    const end = source.indexOf(',L=async', start);
    if (stage < 0 || start < 0 || end < 0) throw new Error('Merge reader loader missing');
    source = source.slice(0, start) + `P=async()=>{
  const chapterId=r.selectedChapter?.id,projectId=r.projectId,sequence=++readerSequence.value;
  const current=()=>sequence===readerSequence.value&&r.projectId===projectId&&r.selectedChapter?.id===chapterId;
  n.value="";readerHtml.value="";readerWarning.value="";readerWords.value=0;
  if(!chapterId)return;a.value=!0;
  try{
    const response=await Z("get_chapter_reader_content",{id:chapterId,projectId,textOnly:!0});
    if(!current())return;
    if(!response.success)throw new Error(response.error?.message||"读取正文失败");
    n.value=response.data.content||"";readerSource.value=response.data.source||"original";readerWords.value=response.data.wordCount||0;
    // Text is usable before optional image requests finish, even on slow links.
    a.value=!1;
    const loadMergeIllustrations=async()=>{
      try{
        const images=await Z("get_chapter_reader_illustrations",{id:chapterId,projectId});
        if(!current())return;
        if(!images.success)throw new Error("插图加载失败，已保留正文；请重新选择章节重试。");
        readerHtml.value=images.data.illustratedHtml||"";
        readerWarning.value=images.data.illustrationWarning||(images.data.unresolvedPlacementIds?.length?"部分插图位置已失效，请在插图工作台重新定位。":"");
      }catch(error){if(current())readerWarning.value=error.message||"插图加载失败，已保留正文。";}
    };
    void loadMergeIllustrations();
  }catch(error){if(current())readerWarning.value=error.message||"读取正文失败";}
  finally{if(current())a.value=!1;}
}` + source.slice(end);
  }
  // Rebuild the reader loader so illustration-only updates do not clear the
  // already-rendered正文.  The old migration nested the image request inside
  // the text loader and wired the illustration event back to the full loader,
  // which caused a visible blank flash on every asset change.
  if (!source.includes('const loadMergeIllustrationsForChapter=async')) {
    const stage = source.indexOf('__name:"StageDetailMerge"');
    const start = source.indexOf('P=async()=>{', stage);
    const end = source.indexOf(',L=async', start);
    if (stage < 0 || start < 0 || end < 0) throw new Error('Merge reader loader migration anchor missing');
    const readerLoader = `const loadMergeIllustrationsForChapter=async(chapterId,projectId,sequence)=>{
  const current=()=>sequence===readerSequence.value&&r.projectId===projectId&&r.selectedChapter?.id===chapterId;
  try{
    const images=await Z("get_chapter_reader_illustrations",{id:chapterId,projectId});
    if(!current())return;
    if(!images.success)throw new Error("插图加载失败，已保留正文；请重新选择章节重试。");
    readerHtml.value=images.data.illustratedHtml||"";
    readerWarning.value=images.data.illustrationWarning||(images.data.unresolvedPlacementIds?.length?"部分插图位置已失效，请在插图工作台重新定位。":"");
  }catch(error){if(current())readerWarning.value=error.message||"插图加载失败，已保留正文。";}
};
const onMergeIllustrationsChanged=()=>{const chapterId=r.selectedChapter?.id,projectId=r.projectId,sequence=readerSequence.value;if(chapterId)void loadMergeIllustrationsForChapter(chapterId,projectId,sequence);};
P=async()=>{
  const chapterId=r.selectedChapter?.id,projectId=r.projectId,sequence=++readerSequence.value;
  const current=()=>sequence===readerSequence.value&&r.projectId===projectId&&r.selectedChapter?.id===chapterId;
  n.value="";readerHtml.value="";readerWarning.value="";readerWords.value=0;
  if(!chapterId)return;a.value=!0;
  try{
    const response=await Z("get_chapter_reader_content",{id:chapterId,projectId,textOnly:!0});
    if(!current())return;
    if(!response.success)throw new Error(response.error?.message||"读取正文失败");
    n.value=response.data.content||"";readerSource.value=response.data.source||"original";readerWords.value=response.data.wordCount||0;
    a.value=!1;void loadMergeIllustrationsForChapter(chapterId,projectId,sequence);
  }catch(error){if(current())readerWarning.value=error.message||"读取正文失败";}
  finally{if(current())a.value=!1;}
}`;
    // P is part of the preceding `const` declaration in the minified bundle
    // (`...,_=...,P=async()=>{...}`).  End that declaration before injecting
    // helpers, then declare P explicitly so the generated module stays valid.
    const declarationStart = source[start - 1] === ',' ? start - 1 : start;
    source = source.slice(0, declarationStart) + `;${readerLoader.replace('P=async()=>{', 'const P=async()=>{')}` + source.slice(end);
  }
  // Repair bundles produced by the earlier migration, which left
  // `,const loadMergeIllustrationsForChapter` and an undeclared `P`.
  source = source.replace(',const loadMergeIllustrationsForChapter=async', ';const loadMergeIllustrationsForChapter=async');
  source = source.replace('\nP=async()=>{', '\nconst P=async()=>{');
  source = source.replaceAll('window.addEventListener("renovel:illustrations:changed",P)', 'window.addEventListener("renovel:illustrations:changed",onMergeIllustrationsChanged)');
  source = source.replaceAll('window.removeEventListener("renovel:illustrations:changed",P)', 'window.removeEventListener("renovel:illustrations:changed",onMergeIllustrationsChanged)');
  const illustrationListener = 'window.addEventListener("renovel:illustrations:changed",onMergeIllustrationsChanged)';
  const illustrationCleanup = 'window.removeEventListener("renovel:illustrations:changed",onMergeIllustrationsChanged)';
  source = source.replaceAll(`${illustrationListener},${illustrationListener}`, illustrationListener);
  source = source.replaceAll(`${illustrationCleanup},${illustrationCleanup}`, illustrationCleanup);
  replace('D(T,{description:"无法加载章节内容"})', 'e("p",{role:"status"},readerWarning.value||"章节内容为空",1),e("button",{type:"button",class:"action-btn",onClick:P},"重新加载正文")');
  return source;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const file = new URL('../apps/ui/public/workbench/assets/Progress-DLX7DR-T.js', import.meta.url);
  const before = await readFile(file, 'utf8');
  const after = patchMergeOutput(before);
  if (before !== after) await writeFile(file, after);
}
