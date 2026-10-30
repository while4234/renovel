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
    source = source.slice(0, start) + `let statsSequence=0;
const loadMergeStats=async()=>{
  const projectId=r.currentProject?.id,sequence=++statsSequence;
  mergeStats.value=null;statsError.value="";statsLoading.value=!!projectId;
  if(!projectId)return;
  try{
    const response=await Z("get_export_statistics",{projectId});
    if(sequence!==statsSequence)return;
    if(!response.success)throw new Error(response.error?.message||"读取导出统计失败");
    mergeStats.value=response.data;
  }catch(error){if(sequence===statsSequence)statsError.value=error.message||"读取导出统计失败";}
  finally{if(sequence===statsSequence)statsLoading.value=!1;}
};
const stopStats=q(()=>[r.currentProject?.id,r.currentChapters],loadMergeStats,{immediate:!0});
` + source.slice(end);
  }
  // An unavailable count is not zero. Export remains available while counts
  // load or fail; the immutable export planner validates the actual contents.
  replace('e("div",si,[e("div",ri,[', 'e("div",si,[e("p",{class:"renovel-merge-stat-status",role:"status","aria-live":"polite"},statsError.value||(statsLoading.value?"正在计算导出统计…":""),1),e("button",{type:"button",class:"action-btn",style:{display:statsError.value?"":"none"},onClick:loadMergeStats},"重试统计",4),e("div",{...ri,style:{display:mergeStats.value?"":"none"}},[');
  replace('e("div",hi,[e("div",gi,[', 'e("div",{...hi,style:{display:mergeStats.value?"":"none"}},[e("div",gi,[');
  replace('O(b(f.value)),1)])])]),e("div",{...hi', 'O(b(f.value)),1)])])],4),e("div",{...hi');
  replace('O(i.value),1)])])]),e("section",{class:"renovel-merge-export"', 'O(i.value),1)])])],4),e("section",{class:"renovel-merge-export"');
  source = source.replaceAll('disabled:mergeBusy.value||!o.value', 'disabled:mergeBusy.value||!r.currentProject?.id');

  if (!source.includes('const loadMergeIllustrations=async')) {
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
  replace('D(T,{description:"无法加载章节内容"})', 'e("p",{role:"status"},readerWarning.value||"章节内容为空",1),e("button",{type:"button",class:"action-btn",onClick:P},"重新加载正文")');
  return source;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const file = new URL('../apps/ui/public/workbench/assets/Progress-DLX7DR-T.js', import.meta.url);
  const before = await readFile(file, 'utf8');
  const after = patchMergeOutput(before);
  if (before !== after) await writeFile(file, after);
}
