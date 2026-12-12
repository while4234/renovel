import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";

const assets = path.resolve(import.meta.dirname, "../apps/ui/public/workbench/assets");
const totalHint = "每章进入改写时，由模型将这笔新增字数预算分配给该章参与改写的场景。启用场景保底后，最终计划总数可能增加。";
const minimumHint = "模型分配低于此值的场景，将按此值作为新增字数目标进行改写。0 表示关闭保底。";
const maximumHint = "模型分配高于此值的场景，将按此值作为新增字数目标进行改写。0 表示不限制上限；启用时不能低于最低值。";

function replaceRequired(source, from, to) {
  if (!source.includes(from)) throw new Error(`Rewrite budget patch anchor missing: ${from.slice(0, 100)}`);
  return source.replaceAll(from, to);
}


{
  const file = path.join(assets, "Progress-DLX7DR-T.js");
  let source = await readFile(file, "utf8");
  if (!source.includes("rewriteBudget:M.rewriteBudget")) {
    source = replaceRequired(source, "rewriteReason:M.rewriteReason,rewrittenContent:", "rewriteReason:M.rewriteReason,rewriteBudget:M.rewriteBudget,rewrittenContent:");
  }
  // Keep this dynamic subtree in a component: the compiled parent tracks a
  // fixed list of dynamic children, which conditional inline nodes can break.
  if (!source.includes("const RenovelRewriteBudget=")) {
    for (const endAnchor of ['D(Oe,{name:"fade",mode:"out-in"}', 'e("div",Jl,[e("div",Zl,']) {
      const marker = source.indexOf('c.selectedChapter.rewriteBudget?.version?');
      if (marker < 0) break;
      const end = source.indexOf(endAnchor, marker);
      if (end < marker) throw new Error("Old budget panel anchor missing");
      source = source.slice(0, marker) + source.slice(end);
    }
    const component = 'const RenovelRewriteBudget=ie({props:{budget:{}},setup(c){return()=>{const b=c.budget;return b?.version?(p(),w("div",{class:"renovel-rewrite-budget","data-renovel-rewrite-budget":"detail"},[e("p",null,"原计划 "+b.requestedTargetDelta+" 字／保底后 "+b.effectiveTargetDelta+" 字",1),b.source==="deterministic_fallback"?(p(),w("p",{key:"fallback"},"本地回退分配")):U("",!0),e("details",null,[e("summary",null,"场景字数分配"),e("div",{class:"renovel-scene-budgets"},[(p(!0),w(ne,null,de(b.windows||[],(item,index)=>(p(),w("div",{key:item.windowId},"场景 "+(index+1)+"："+item.targetDelta+" 字"+(item.targetDelta>item.allocatedTargetDelta?"（保底）":""),1))),128))])])])):U("",!0)}}});';
    source = replaceRequired(source, 'e("div",Ga,[e("div",Xa,[D(Oe,', 'e("div",Ga,[e("div",Xa,[D(RenovelRewriteBudget,{budget:c.selectedChapter.rewriteBudget},null,8,["budget"]),D(Oe,');
    source += "\n" + component + "\n";
  }
  await writeFile(file, source, "utf8");
}

{
  const file = path.join(assets, "project-CxYZdS6r.js");
  let source = await readFile(file, "utf8");
  if (!source.includes("minSceneExpansionCharacters:r.minSceneExpansionCharacters")) {
    source = replaceRequired(source, "expandWordCount:r.expandWordCount,customPrompts:", "expandWordCount:r.expandWordCount,minSceneExpansionCharacters:r.minSceneExpansionCharacters,customPrompts:");
    await writeFile(file, source, "utf8");
  }
}

for (const name of ["ProjectEditDialog-HBPVTwhR.js", "Wizard-DMWAeO_F.js"]) {
  const file = path.join(assets, name);
  let source = await readFile(file, "utf8");
  if (source.includes('"data-renovel-scene-minimum"')) continue;
  source = replaceRequired(source, "expandWordCount:1e3,", "expandWordCount:1e3,minSceneExpansionCharacters:150,");
  source = source.replaceAll('"加料字数"', '"章节计划加料总字数"').replaceAll('" 加料字数 "', '" 章节计划加料总字数 "');
  source = source.replace(/每个识别到的场景的扩写目标字数（范围：300-20000）。(?:AI 会根据这个字数进行内容扩充。)?/g, totalHint);
  if (name.startsWith("ProjectEdit")) {
    source = replaceRequired(source, "o.expandWordCount=1e3,", "o.expandWordCount=1e3,o.minSceneExpansionCharacters=150,");
    source = replaceRequired(source, "o.expandWordCount=i.project.expandWordCount??1e3,", "o.expandWordCount=i.project.expandWordCount??1e3,o.minSceneExpansionCharacters=i.project.minSceneExpansionCharacters??150,");
    source = replaceRequired(source, "expandWordCount:o.expandWordCount,", "expandWordCount:o.expandWordCount,minSceneExpansionCharacters:o.minSceneExpansionCharacters,");
    source = replaceRequired(source, "Number.isFinite(r)&&(o.expandWordCount=r)", "Number.isFinite(r)&&(o.expandWordCount=r),o.minSceneExpansionCharacters=s.minSceneExpansionCharacters??o.minSceneExpansionCharacters??150");
    const anchor = ',e("div",{class:"field retry-count-field","data-renovel-retry-count":"project"}';
    const field = ',e("div",{class:"field scene-minimum-field","data-renovel-scene-minimum":"project"},[e("div",{class:"label"},"每场景最低加料字数"),e("div",{class:"input-number-wrapper"},[l(he,{modelValue:o.minSceneExpansionCharacters,"onUpdate:modelValue":a=>o.minSceneExpansionCharacters=a,min:0,max:2e4,step:1,precision:0,disabled:p.value,class:"word-count-input"},{suffix:f(()=>[e("span",{class:"input-suffix"},"字")]),_:1},8,["modelValue","disabled"])]),e("div",{class:"field-tip"},' + JSON.stringify(minimumHint) + ')])';
    source = replaceRequired(source, anchor, field + anchor);
  } else {
    source = replaceRequired(source, "expandWordCount:i.expandWordCount,", "expandWordCount:i.expandWordCount,minSceneExpansionCharacters:i.minSceneExpansionCharacters,");
    const anchor = ',t("div",{class:"field retry-count-field","data-renovel-retry-count":"wizard"}';
    const field = ',t("div",{class:"field scene-minimum-field","data-renovel-scene-minimum":"wizard"},[t("h3",{class:"section-title"},"每场景最低加料字数"),t("div",{class:"retry-input"},[d(j,{modelValue:e.formData.minSceneExpansionCharacters??150,"onUpdate:modelValue":V=>e.formData.minSceneExpansionCharacters=V,min:0,max:2e4,step:1,precision:0,class:"expand-word-count-input"},{suffix:S(()=>[t("span",{class:"input-suffix"},"字")]),_:1},8,["modelValue"])]),t("p",{class:"section-tip"},' + JSON.stringify(minimumHint) + ')])';
    source = replaceRequired(source, anchor, field + anchor);
    source = replaceRequired(source, 'v(b.formData.expandWordCount??4e3)+" 字"', 'v(b.formData.expandWordCount??1e3)+" 字／章 · 场景最低 "+v(b.formData.minSceneExpansionCharacters??150)+" 字"');
  }
  if (source.includes("每个识别到的场景的扩写目标字数")) throw new Error(`${name}: outdated budget description remains`);
  await writeFile(file, source, "utf8");
}

// Add the optional ceiling to already-patched assets as well as fresh inputs.
for (const name of ["ProjectEditDialog-HBPVTwhR.js", "Wizard-DMWAeO_F.js", "project-CxYZdS6r.js", "Progress-DLX7DR-T.js"]) {
  const file = path.join(assets, name);
  let source = await readFile(file, "utf8");
  source = source.replaceAll("启用场景保底后，最终计划总数可能增加。", "场景上下限会调整最终计划总数。");
  if (name.startsWith("Progress")) {
    source = source.replaceAll("字／保底后 ", "字／调整后 ").replaceAll('item.targetDelta>item.allocatedTargetDelta?"（保底）":""', 'item.targetDelta>item.allocatedTargetDelta?"（保底）":item.targetDelta<item.allocatedTargetDelta?"（限额）":""');
  } else if (name.startsWith("project-")) {
    if (!source.includes("maxSceneExpansionCharacters:r.maxSceneExpansionCharacters")) {
      source = replaceRequired(source, "minSceneExpansionCharacters:r.minSceneExpansionCharacters,", "minSceneExpansionCharacters:r.minSceneExpansionCharacters,maxSceneExpansionCharacters:r.maxSceneExpansionCharacters,");
    }
  } else if (!source.includes('"data-renovel-scene-maximum"')) {
    source = replaceRequired(source, "minSceneExpansionCharacters:150,", "minSceneExpansionCharacters:150,maxSceneExpansionCharacters:0,");
    if (name.startsWith("ProjectEdit")) {
      source = replaceRequired(source, "o.minSceneExpansionCharacters=150,", "o.minSceneExpansionCharacters=150,o.maxSceneExpansionCharacters=0,");
      source = replaceRequired(source, "o.minSceneExpansionCharacters=i.project.minSceneExpansionCharacters??150,", "o.minSceneExpansionCharacters=i.project.minSceneExpansionCharacters??150,o.maxSceneExpansionCharacters=i.project.maxSceneExpansionCharacters??0,");
      source = replaceRequired(source, "minSceneExpansionCharacters:o.minSceneExpansionCharacters,", "minSceneExpansionCharacters:o.minSceneExpansionCharacters,maxSceneExpansionCharacters:o.maxSceneExpansionCharacters,");
      source = replaceRequired(source, "o.minSceneExpansionCharacters=s.minSceneExpansionCharacters??o.minSceneExpansionCharacters??150", "o.minSceneExpansionCharacters=s.minSceneExpansionCharacters??o.minSceneExpansionCharacters??150,o.maxSceneExpansionCharacters=s.maxSceneExpansionCharacters??o.maxSceneExpansionCharacters??0");
      const anchor = ',e("div",{class:"field retry-count-field","data-renovel-retry-count":"project"}';
      const field = ',e("div",{class:"field scene-maximum-field","data-renovel-scene-maximum":"project"},[e("div",{class:"label"},"每场景最高加料字数"),e("div",{class:"input-number-wrapper"},[l(he,{modelValue:o.maxSceneExpansionCharacters,"onUpdate:modelValue":a=>o.maxSceneExpansionCharacters=a,min:0,max:2e4,step:1,precision:0,disabled:p.value,class:"word-count-input"},{suffix:f(()=>[e("span",{class:"input-suffix"},"字")]),_:1},8,["modelValue","disabled"])]),e("div",{class:"field-tip"},' + JSON.stringify(maximumHint) + ')])';
      source = replaceRequired(source, anchor, field + anchor);
    } else {
      source = replaceRequired(source, "minSceneExpansionCharacters:i.minSceneExpansionCharacters,", "minSceneExpansionCharacters:i.minSceneExpansionCharacters,maxSceneExpansionCharacters:i.maxSceneExpansionCharacters,");
      const anchor = ',t("div",{class:"field retry-count-field","data-renovel-retry-count":"wizard"}';
      const field = ',t("div",{class:"field scene-maximum-field","data-renovel-scene-maximum":"wizard"},[t("h3",{class:"section-title"},"每场景最高加料字数"),t("div",{class:"retry-input"},[d(j,{modelValue:e.formData.maxSceneExpansionCharacters??0,"onUpdate:modelValue":V=>e.formData.maxSceneExpansionCharacters=V,min:0,max:2e4,step:1,precision:0,class:"expand-word-count-input"},{suffix:S(()=>[t("span",{class:"input-suffix"},"字")]),_:1},8,["modelValue"])]),t("p",{class:"section-tip"},' + JSON.stringify(maximumHint) + ')])';
      source = replaceRequired(source, anchor, field + anchor);
      source = replaceRequired(source, 'v(b.formData.minSceneExpansionCharacters??150)+" 字"', 'v(b.formData.minSceneExpansionCharacters??150)+" 字 · 场景最高 "+(b.formData.maxSceneExpansionCharacters?v(b.formData.maxSceneExpansionCharacters)+" 字":"不限")');
    }
  }
  await writeFile(file, source, "utf8");
}

{
  const file = path.join(assets, "ProjectEditDialog-HBPVTwhR.js");
  let source = await readFile(file, "utf8");
  if (!source.includes("defaultMode:o.defaultMode")) {
    source = replaceRequired(
      source,
      'const t={name:o.name,concurrency:o.concurrency,expandWordCount:o.expandWordCount,',
      'const t={name:o.name,defaultMode:o.defaultMode,concurrency:o.concurrency,expandWordCount:o.expandWordCount,',
    );
  }
  if (!source.includes('"data-renovel-allocation-mode":"project"')) {
    source = replaceRequired(
      source,
      'autoRetryCount:3,exportFormat:"txt",aiConfig:null',
      'autoRetryCount:3,rewriteAllocationMode:"proportional",exportFormat:"txt",aiConfig:null',
    );
    source = replaceRequired(
      source,
      'o.autoRetryCount=3,o.exportFormat="txt",o.aiConfig=null',
      'o.autoRetryCount=3,o.rewriteAllocationMode="proportional",o.exportFormat="txt",o.aiConfig=null',
    );
    source = replaceRequired(
      source,
      'o.autoRetryCount=i.project.autoRetryCount??3,o.exportFormat=i.project.exportFormat==="epub"?"epub":"txt"',
      'o.autoRetryCount=i.project.autoRetryCount??3,o.rewriteAllocationMode=i.project.rewriteAllocationMode??"proportional",o.exportFormat=i.project.exportFormat==="epub"?"epub":"txt"',
    );
    source = replaceRequired(
      source,
      'maxSceneExpansionCharacters:o.maxSceneExpansionCharacters,autoRetryCount:o.autoRetryCount,exportFormat:o.exportFormat,',
      'maxSceneExpansionCharacters:o.maxSceneExpansionCharacters,rewriteAllocationMode:o.rewriteAllocationMode,autoRetryCount:o.autoRetryCount,exportFormat:o.exportFormat,',
    );
    const exportField = ',e("div",{class:"field export-format-field"';
    const allocationField = ',e("div",{class:"field allocation-mode-field","data-renovel-allocation-mode":"project"},[e("div",{class:"label"},"字数分配模式"),e("select",{class:"ped-select",value:o.rewriteAllocationMode,disabled:p.value,onChange:a=>o.rewriteAllocationMode=a.target.value},[e("option",{value:"proportional"},"按原文比例（默认）"),e("option",{value:"model"},"模型分配")]),e("div",{class:"field-tip"},"按原文比例不调用分配模型；模型分配会调用总结模型。两种模式都应用场景字数上下限。")])';
    source = replaceRequired(source, exportField, allocationField + exportField);
    await writeFile(file, source, "utf8");
  }
  const oldModeHydration = 'o.maxSceneExpansionCharacters=s.maxSceneExpansionCharacters??o.maxSceneExpansionCharacters??0,o.rewriteAllocationMode=s.rewriteAllocationMode==="model"?"model":"proportional"}catch{}})());await fe();';
  const unpatchedModeHydration = 'o.maxSceneExpansionCharacters=s.maxSceneExpansionCharacters??o.maxSceneExpansionCharacters??0}catch{}})());await fe();';
  const existingModeHydration = 'o.maxSceneExpansionCharacters=s.maxSceneExpansionCharacters??o.maxSceneExpansionCharacters??0}catch{}})(),o.rewriteAllocationMode=t.data.rewriteAllocationMode==="model"?"model":"proportional");await fe();';
  const correctModeHydration = 'o.maxSceneExpansionCharacters=s.maxSceneExpansionCharacters??o.maxSceneExpansionCharacters??0}catch{}})(),o.defaultMode=t.data.processingMode==="automatic"?"auto":t.data.processingMode==="semi_automatic"?"semi-auto":o.defaultMode,o.rewriteAllocationMode=t.data.rewriteAllocationMode==="model"?"model":"proportional");await fe();';
  if (source.includes(oldModeHydration)) source = source.replace(oldModeHydration, correctModeHydration);
  else if (source.includes(unpatchedModeHydration)) source = source.replace(unpatchedModeHydration, correctModeHydration);
  else if (source.includes(existingModeHydration)) source = source.replace(existingModeHydration, correctModeHydration);
  else if (!source.includes(correctModeHydration)) throw new Error("legacy ProjectEditDialog allocation-mode hydration anchor missing");
  await writeFile(file, source, "utf8");
}

{
  const file = path.join(assets, "Wizard-DMWAeO_F.js");
  let source = await readFile(file, "utf8");
  if (!source.includes('"data-renovel-allocation-mode":"wizard"')) {
    source = replaceRequired(
      source,
      'maxSceneExpansionCharacters:0,autoRetryCount:3,exportFormat:"txt",modelId:null',
      'maxSceneExpansionCharacters:0,rewriteAllocationMode:"proportional",autoRetryCount:3,exportFormat:"txt",modelId:null',
    );
    source = replaceRequired(
      source,
      'maxSceneExpansionCharacters:i.maxSceneExpansionCharacters,autoRetryCount:i.autoRetryCount,exportFormat:i.exportFormat,',
      'maxSceneExpansionCharacters:i.maxSceneExpansionCharacters,rewriteAllocationMode:i.rewriteAllocationMode??"proportional",autoRetryCount:i.autoRetryCount,exportFormat:i.exportFormat,',
    );
    const retryField = 't("div",{class:"field retry-count-field","data-renovel-retry-count":"wizard"';
    const allocationField = 't("div",{class:"field allocation-mode-field","data-renovel-allocation-mode":"wizard"},[t("h3",{class:"section-title"},"字数分配模式"),t("select",{class:"ped-select allocation-mode-select",value:e.formData.rewriteAllocationMode??"proportional",onChange:V=>e.formData.rewriteAllocationMode=V.target.value},[t("option",{value:"proportional"},"按原文比例（默认）"),t("option",{value:"model"},"模型分配")]),t("p",{class:"section-tip"},"按原文比例不调用分配模型；模型分配会调用总结模型。两种模式都应用场景字数上下限。")]),';
    source = replaceRequired(source, retryField, allocationField + retryField);
    await writeFile(file, source, "utf8");
  }
  const selectAnchor = 'class:"ped-select",value:e.formData.rewriteAllocationMode??"proportional"';
  if (source.includes(selectAnchor)) {
    source = source.replace(selectAnchor, 'class:"ped-select allocation-mode-select",value:e.formData.rewriteAllocationMode??"proportional"');
    await writeFile(file, source, "utf8");
  }
}

{
  const file = path.join(assets, "Wizard-DA7O3k4k.css");
  let source = await readFile(file, "utf8");
  const style = ".allocation-mode-select[data-v-14951355]{display:block;width:min(100%,320px);min-height:40px;padding:0 12px;border:1px solid var(--border-default);border-radius:var(--radius-md);background:var(--bg-primary);color:var(--text-primary);font-size:14px}.allocation-mode-select[data-v-14951355]:focus{border-color:var(--border-focus);outline:none}";
  if (!source.includes(".allocation-mode-select[data-v-14951355]")) {
    source += `\n${style}\n`;
    await writeFile(file, source, "utf8");
  }
}
