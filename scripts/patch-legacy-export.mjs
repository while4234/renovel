import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const asset = (...parts) => path.join(root, "apps", "ui", "public", "workbench", "assets", ...parts);

async function patchFile(file, patches) {
  let source = await readFile(file, "utf8");
  let changed = false;
  for (const patch of patches) {
    const priorShape = source
      .replaceAll(/,o\.maxSceneExpansionCharacters=(?:i\.project\.maxSceneExpansionCharacters\?\?0|0)/g, "")
      .replaceAll(/maxSceneExpansionCharacters:(?:0|o\.maxSceneExpansionCharacters|i\.maxSceneExpansionCharacters),/g, "")
      .replaceAll(/,o\.minSceneExpansionCharacters=(?:i\.project\.minSceneExpansionCharacters\?\?150|150)/g, "")
      .replaceAll(/minSceneExpansionCharacters:(?:150|o\.minSceneExpansionCharacters|i\.minSceneExpansionCharacters),/g, "")
      .replaceAll(/,o\.rewriteAllocationMode=(?:i\.project\.rewriteAllocationMode\?\?"proportional"|"proportional")/g, "")
      .replaceAll(/rewriteAllocationMode:(?:"proportional"|o\.rewriteAllocationMode|i\.rewriteAllocationMode\?\?"proportional"),/g, "");
    if (
      priorShape.includes(patch.replacement)
      || (patch.alreadyPatched && priorShape.includes(patch.alreadyPatched))
      || (patch.name === "count original fallback chapters" && source.includes("mergeStats=K(null)"))
    ) continue;
    if (!source.includes(patch.original)) throw new Error(`legacy asset is not at the expected revision (${path.basename(file)}: ${patch.name})`);
    source = source.replace(patch.original, patch.replacement);
    changed = true;
  }
  if (changed) await writeFile(file, source, "utf8");
  return changed;
}

await patchFile(asset("Progress-DLX7DR-T.js"), [
  {
    name: "count original fallback chapters",
    original: "i=S(()=>r.currentChapters.filter(y=>!y.needsRewrite).length)",
    replacement: "i=S(()=>r.currentChapters.filter(y=>!y.needsRewrite||!y.rewrittenContent).length)",
  },
  {
    name: "use configured export format in merge filename",
    original: "const _=Ae(y.sourceFormat||\"epub\");return`${y.name}.${_}`",
    replacement: "const _=y.exportFormat===\"epub\"?\"epub\":\"txt\";return`${y.name}.${_}`",
  },
  {
    name: "use configured export format in completed file card",
    original: "R=Ae(d.value.sourceFormat||\"epub\");s.value={fileName:`${T}.${R}`",
    replacement: "R=d.value.exportFormat===\"epub\"?\"epub\":\"txt\";s.value={fileName:`${T}.${R}`",
  },

  {
    name: "use configured export format in merge folder",
    original: "P=Ae(y.sourceFormat||\"epub\"),L=`${_}.${P}`",
    replacement: "P=y.exportFormat===\"epub\"?\"epub\":\"txt\",L=`${_}.${P}`",
  },
  {
    name: "use configured export format in open folder",
    original: "ae=Ae(M.sourceFormat||\"epub\"),ve=`${V}.${ae}`",
    replacement: "ae=M.exportFormat===\"epub\"?\"epub\":\"txt\",ve=`${V}.${ae}`",
  },
]);

await patchFile(asset("ProjectEditDialog-HBPVTwhR.js"), [
  {
    name: "project export format state",
    original: 'o=F({name:"",defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,autoRetryCount:3,aiConfig:null})',
    replacement: 'o=F({name:"",defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,autoRetryCount:3,exportFormat:"txt",aiConfig:null})',
  },
  {
    name: "project export format reset",
    original: 'o.autoRetryCount=3,o.aiConfig=null',
    replacement: 'o.autoRetryCount=3,o.exportFormat="txt",o.aiConfig=null',
  },
  {
    name: "project export format load",
    alreadyPatched: 'o.autoRetryCount=i.project.autoRetryCount??3,o.exportFormat=i.project.exportFormat==="epub"?"epub":"txt"',
    original: 'o.autoRetryCount=i.project.autoRetryCount??3,await be(),await ve()',
    replacement: 'o.autoRetryCount=i.project.autoRetryCount??3,o.exportFormat=i.project.exportFormat==="epub"?"epub":"txt",await be(),await ve();const t=await K("get_project_settings",{id:i.project.id});t.success&&t.data&&(o.exportFormat=t.data.exportFormat==="epub"?"epub":"txt")',
  },
  {
    name: "project export format save",
    original: 'autoRetryCount:o.autoRetryCount,modelId:n.value.id,customPrompts:s',
    replacement: 'autoRetryCount:o.autoRetryCount,exportFormat:o.exportFormat,modelId:n.value.id,customPrompts:s',
  },

]);

const dialogPath = asset("ProjectEditDialog-HBPVTwhR.js");
let dialog = await readFile(dialogPath, "utf8");
if (!dialog.includes('class:"field export-format-field"')) {
  const retryStart = dialog.indexOf('e("div",{class:"field retry-count-field"');
  const retryEnd = dialog.indexOf('])])],512', retryStart);
  if (retryStart < 0 || retryEnd < 0) throw new Error("legacy ProjectEditDialog asset is not at the expected revision (export format field)");
  const field = ',e("div",{class:"field export-format-field"},[e("div",{class:"label"},"导出格式"),e("select",{class:"ped-select",value:o.exportFormat,disabled:p.value,onChange:a=>o.exportFormat=a.target.value},[e("option",{value:"txt"},"TXT（默认）"),e("option",{value:"epub"},"EPUB")])])';
  dialog = `${dialog.slice(0, retryEnd + 2)}${field}${dialog.slice(retryEnd + 2)}`;
  await writeFile(dialogPath, dialog, "utf8");
}

await patchFile(asset("Wizard-DMWAeO_F.js"), [
  {
    name: "wizard export format state",
    original: 'i=et({bookPath:"",sourceFormat:"epub",outputPath:"",name:"",metadata:null,customPrompts:null,defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,autoRetryCount:3,modelId:null,txtSplitRules:null})',
    replacement: 'i=et({bookPath:"",sourceFormat:"epub",outputPath:"",name:"",metadata:null,customPrompts:null,defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,autoRetryCount:3,exportFormat:"txt",modelId:null,txtSplitRules:null})',
  },
  {
    name: "wizard export format request",
    original: 'autoRetryCount:i.autoRetryCount,customPrompts:i.customPrompts,metadata:a,txtSplitRules:i.txtSplitRules||void 0',
    replacement: 'autoRetryCount:i.autoRetryCount,exportFormat:i.exportFormat,customPrompts:i.customPrompts,metadata:a,txtSplitRules:i.txtSplitRules||void 0',
  },

]);

const wizardPath = asset("Wizard-DMWAeO_F.js");
let wizard = await readFile(wizardPath, "utf8");
if (!wizard.includes('value:b.formData.exportFormat||"txt"')) {
  const outputDirMarker = 't("div",No,[';
  const outputDirIndex = wizard.indexOf(outputDirMarker);
  if (outputDirIndex < 0) throw new Error("legacy Wizard asset is not at the expected revision (export format field)");
  const field = 't("div",{class:"path-item"},[t("div",{class:"path-label"},"导出格式"),t("select",{class:"path-box",value:b.formData.exportFormat||"txt",onChange:r=>b.formData.exportFormat=r.target.value},[t("option",{value:"txt"},"TXT（默认）"),t("option",{value:"epub"},"EPUB")])]),';
  wizard = `${wizard.slice(0, outputDirIndex)}${field}${wizard.slice(outputDirIndex)}`;
  await writeFile(wizardPath, wizard, "utf8");
}

// The index deliberately omits chapter bodies. Read statistics from the same
// immutable export planner as the actual artifact, never from loaded text.
const progressPath = asset("Progress-DLX7DR-T.js");
let progress = await readFile(progressPath, "utf8");
if (!progress.includes('mergeStats=K(null)')) {
  const begin = progress.indexOf('__name:"StagePanelMerge"');
  const end = progress.indexOf('l=S(()=>f.value-d.value)', begin);
  const statsStart = progress.indexOf('a=S(()=>r.currentChapters.filter', begin);
  if (statsStart < 0 || end < 0) throw new Error("merge statistics anchor missing");
  const stats = 'mergeStats=K(null),a=S(()=>mergeStats.value?.rewritten??0),i=S(()=>mergeStats.value?.original??0),o=S(()=>mergeStats.value?.total??0),d=S(()=>mergeStats.value?.originalCount??0),f=S(()=>mergeStats.value?.outputCount??0),';
  progress = progress.slice(0,statsStart) + stats + progress.slice(end);
  const setup = 'const r=_e(),h=S(()=>r.currentProject?.status===Y.COMPLETED';
  const start = progress.indexOf(setup, begin);
  // Watch metadata changes, coalesce rapid updates and discard stale responses.
  const watcher = 'let statsSequence=0;const stopStats=q(()=>[r.currentProject?.id,r.currentChapters],async()=>{const projectId=r.currentProject?.id,sequence=++statsSequence;if(!projectId){mergeStats.value=null;return}try{const response=await Z("get_export_statistics",{projectId});if(sequence===statsSequence&&response.success)mergeStats.value=response.data}catch(error){if(sequence===statsSequence)z.error("读取导出统计失败")}}, {immediate:!0});Nt(()=>{statsSequence++;stopStats()});';
  const ret = progress.indexOf('return(', statsStart);
  if (ret < 0) throw new Error("merge render anchor missing");
  progress = progress.slice(0, ret) + watcher + progress.slice(ret);
  await writeFile(progressPath, progress, "utf8");
}
