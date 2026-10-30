import { readFile, writeFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";

const assets = new URL("../apps/ui/public/workbench/assets/", import.meta.url);

async function patch(file, replacements) {
  const path = fileURLToPath(new URL(file, assets));
  let source = await readFile(path, "utf8");
  const original = source;
  for (const [before, after] of replacements) {
    if (source.includes(after)) continue;
    if (!source.includes(before)) throw new Error(`Web TXT import patch anchor missing: ${file}: ${before.slice(0, 80)}`);
    source = source.replace(before, after);
  }
  if (source !== original) await writeFile(path, source, "utf8");
}

await patch("Wizard-DMWAeO_F.js", [
  ['r=M([]),l=M(!1),i=M(!1);st(s,', 'r=M([]),l=M(!1),i=M(!1),previewError=M(""),webImport=!!window.__RENOVEL_WEB_IMPORT__;let previewGeneration=0;st(s,'],
  ['m&&Object.assign(s,m)}});const _=async()=>{if(e.filePath){l.value=!0,i.value=!0;try{',
    'm&&Object.assign(s,m)}webImport&&e.filePath&&await _()});st(()=>e.filePath,()=>{webImport&&_()});const _=async()=>{if(e.filePath){const generation=++previewGeneration,filePath=e.filePath;l.value=!0,i.value=!0,previewError.value="";webImport&&(r.value=[]);try{'],
  ['r.value=await $.previewTxtChapters(e.filePath,D)}finally{l.value=!1}}};return b(',
    'const chapters=await $.previewTxtChapters(filePath,D);generation===previewGeneration&&filePath===e.filePath&&(r.value=chapters)}catch(error){generation===previewGeneration&&(previewError.value=error instanceof Error?error.message:"章节预览失败，请重试")}finally{generation===previewGeneration&&(l.value=!1)}}};return b('],
  ['o[28]||(o[28]=t("h4",{class:"empty-title"},"未识别到章节",-1)),o[29]||(o[29]=t("p",{class:"empty-text"},"请调整拆分规则后重新预览",-1))',
    't("h4",{class:"empty-title"},previewError.value?"章节预览失败":"未识别到章节",1),t("p",{class:"empty-text",role:previewError.value?"alert":void 0},previewError.value||"请调整拆分规则后重新预览",1)'],
]);

await patch("project-CxYZdS6r.js", [
  ['return e.success&&e.data?e.data.chapters:[]}catch(e){return console.error("预览 TXT 章节失败:",e),[]}',
    'if(e.success&&e.data)return e.data.chapters;if(window.__RENOVEL_WEB_IMPORT__)throw new Error(e.error?.message||"章节预览失败，请重试");return[]}catch(e){console.error("预览 TXT 章节失败:",e);if(window.__RENOVEL_WEB_IMPORT__)throw e;return[]}'],
]);
