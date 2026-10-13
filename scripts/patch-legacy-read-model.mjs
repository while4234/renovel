import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const file = path.join(root, "apps/ui/public/workbench/assets/Progress-DLX7DR-T.js");
let source = await readFile(file, "utf8");
function replace(before, after) {
  if (source.includes(after)) return;
  if (!source.includes(before)) throw new Error(`Read model patch anchor missing: ${before.slice(0, 90)}`);
  source = source.replace(before, after);
}

// Hydrate only the selected detail; metadata refreshes must not erase an
// already displayed chapter body or trigger a full workspace fetch.
replace('const P=b,L=y,F=async()=>', 'let detailSequence=0;q(()=>[l.value,f.value,a.value],async()=>{const chapterId=f.value,projectId=l.value,sequence=++detailSequence;if(!chapterId||h.value||a.value===k.MERGE_BOOK||a.value===k.EXTRACT_BOOK)return;try{const loaded=await Z("get_chapter",{id:chapterId,projectId});if(sequence!==detailSequence||l.value!==projectId||!loaded?.success)return;const position=m.currentChapters.findIndex(chapter=>chapter.id===chapterId);if(position>=0)m.currentChapters[position]={...m.currentChapters[position],...loaded.data};}catch(error){console.error("读取章节详情失败",error);}});const P=b,L=y,F=async()=>');

const mergeStart = source.indexOf('__name:"StageDetailMerge"');
const mergeEnd = source.indexOf('Mn=le(Rn', mergeStart);
if (mergeStart < 0 || mergeEnd < 0) throw new Error("Merge reader component not found");
let merge = source.slice(mergeStart, mergeEnd);
if (!merge.includes("readerSequence")) {
  merge = merge.replace('a=K(!1),i=', 'a=K(!1),readerSequence=K(0),readerSource=K("original"),readerWords=K(0),i=');
  merge = merge.replace('o(r.selectedChapter)?"AI改写":"原文"', 'readerSource.value==="rewrite"?"AI改写":"原文"');
  merge = merge.replace('o(r.selectedChapter)?"is-ai":"is-origin"', 'readerSource.value==="rewrite"?"is-ai":"is-origin"');
  merge = merge.replace('b=()=>r.selectedChapter?o(r.selectedChapter)?r.selectedChapter.rewrittenContent:n.value:""', 'b=()=>r.selectedChapter?n.value:""');
  merge = merge.replace('O(_(f(c.selectedChapter)))', 'O(_(readerWords.value))');
  const start = merge.indexOf('P=async(j=!1)=>');
  const end = merge.indexOf(',L=async', start);
  if (start < 0 || end < 0) throw new Error("Merge body loader not found");
  merge = merge.slice(0, start) + 'P=async()=>{const chapterId=r.selectedChapter?.id,projectId=r.projectId,sequence=++readerSequence.value;if(!chapterId)return;a.value=!0;try{const response=await Z("get_chapter_reader_content",{id:chapterId,projectId});if(sequence!==readerSequence.value||r.projectId!==projectId||r.selectedChapter?.id!==chapterId)return;if(response.success&&response.data){n.value=response.data.content||"";readerSource.value=response.data.source||"original";readerWords.value=response.data.wordCount||0;}else z.error(response.error?.message||"读取正文失败");}catch(error){if(sequence===readerSequence.value)z.error("读取正文失败");}finally{if(sequence===readerSequence.value)a.value=!1;}}' + merge.slice(end);
  merge = merge.replace('E.value=!0;try{const N=await h.getChapters(r.projectId,!0);', 'E.value=!1;try{const N=h.currentProject?.id===r.projectId?h.currentChapters:await h.getChapters(r.projectId,!0);');
  merge = merge.replace('q(()=>r.selectedChapter,(j,N)=>{j&&(N&&N.id!==j.id&&(n.value=""),o(j)||P(!0))}', 'q(()=>[r.projectId,r.selectedChapter?.id],()=>{P()}');
  source = source.slice(0, mergeStart) + merge + source.slice(mergeEnd);
}

// Coalesce terminal status refreshes into one index request, keeping chapter
// bodies on the explicit selection path instead of fetching every completion.
const start = source.indexOf('if(C&&(J===x.COMPLETED||J===x.ERROR))try{');
if (start >= 0) {
  const end = source.indexOf(';return q(()=>s.lastChapterStageStatus', start);
  if (end < 0) throw new Error("Chapter event refresh anchor missing");
  source = source.slice(0, start) + 'if(C&&(J===x.COMPLETED||J===x.ERROR)){h&&clearTimeout(h);h=setTimeout(async()=>{await $();h=null},350)}}' + source.slice(end);
}
await writeFile(file, source, "utf8");
