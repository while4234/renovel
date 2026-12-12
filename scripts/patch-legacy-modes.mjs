import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const assets = path.join(root, "apps", "ui", "public", "workbench", "assets");

await import("./patch-legacy-web-import.mjs");

async function patchAsset(fileName, patches) {
  const filePath = path.join(assets, fileName);
  let source = await readFile(filePath, "utf8");
  let changed = false;
  for (const patch of patches) {
    const completedRevisions = Array.isArray(patch.alreadyPatched)
      ? patch.alreadyPatched
      : [patch.alreadyPatched].filter(Boolean);
    // Recognize retry/export patches after the companion budget field was inserted.
    const priorShape = source
      .replaceAll(/,o\.maxSceneExpansionCharacters=(?:i\.project\.maxSceneExpansionCharacters\?\?0|0)/g, "")
      .replaceAll(/maxSceneExpansionCharacters:(?:0|o\.maxSceneExpansionCharacters|i\.maxSceneExpansionCharacters),/g, "")
      .replaceAll(/,o\.minSceneExpansionCharacters=(?:i\.project\.minSceneExpansionCharacters\?\?150|150)/g, "")
      .replaceAll(/minSceneExpansionCharacters:(?:150|o\.minSceneExpansionCharacters|i\.minSceneExpansionCharacters),/g, "")
      .replaceAll(/,o\.rewriteAllocationMode=(?:i\.project\.rewriteAllocationMode\?\?"proportional"|"proportional")/g, "")
      .replaceAll(/rewriteAllocationMode:(?:"proportional"|o\.rewriteAllocationMode|i\.rewriteAllocationMode\?\?"proportional"),/g, "");
    if (priorShape.includes(patch.replacement) || completedRevisions.some(revision => priorShape.includes(revision))) continue;
    if (!source.includes(patch.original)) {
      throw new Error(`legacy asset is not at the expected revision (${fileName}: ${patch.name})`);
    }
    source = source.replace(patch.original, patch.replacement);
    changed = true;
  }
  if (changed) await writeFile(filePath, source, "utf8");
}

await patchAsset("Wizard-DMWAeO_F.js", [
  {
    name: "default semi automatic mode",
    alreadyPatched: 'defaultMode:"semi-auto"',
    original: 'defaultMode:"auto",concurrency:3,expandWordCount:1e3',
    replacement: 'defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3',
  },
  {
    name: "two enabled mode cards",
    original: 't("div",{class:O(["mode-card","mode-card--disabled",{active:e.formData.defaultMode==="semi-auto"}]),onClick:q(()=>{},["prevent"])},[t("div",As,[d(x(Qt),{size:16})]),n[12]||(n[12]=t("div",{class:"mode-content"},[t("div",{class:"mode-name"},[P(" 半自动模式 "),t("span",{class:"dev-badge"},"开发中")]),t("div",{class:"mode-desc"},"用户标注 + 自动改写，平衡控制与效率")],-1))],2),t("div",{class:O(["mode-card","mode-card--disabled",{active:e.formData.defaultMode==="manual"}]),onClick:q(()=>{},["prevent"])},[t("div",Es,[d(x(ut),{size:16})]),n[13]||(n[13]=t("div",{class:"mode-content"},[t("div",{class:"mode-name"},[P(" 手动模式 "),t("span",{class:"dev-badge"},"开发中")]),t("div",{class:"mode-desc"},"AI 对话式精细改写，适合单章润色")],-1))],2)',
    replacement: 't("div",{class:O(["mode-card",{active:e.formData.defaultMode==="semi-auto"}]),onClick:()=>e.formData.defaultMode="semi-auto"},[t("div",As,[d(x(Qt),{size:16})]),n[12]||(n[12]=t("div",{class:"mode-content"},[t("div",{class:"mode-name"},"半自动模式"),t("div",{class:"mode-desc"},"分阶段审核后进入下一步")],-1))],2)',
  },
  {
    name: "wizard retry count state",
    alreadyPatched: 'autoRetryCount:3,exportFormat:"txt"',
    original: 'defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,modelId:null,txtSplitRules:null',
    replacement: 'defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,autoRetryCount:3,modelId:null,txtSplitRules:null',
  },
  {
    name: "wizard retry count submit",
    alreadyPatched: 'autoRetryCount:i.autoRetryCount,exportFormat:i.exportFormat,customPrompts:i.customPrompts',
    original: 'expandWordCount:i.expandWordCount,customPrompts:i.customPrompts',
    replacement: 'expandWordCount:i.expandWordCount,autoRetryCount:i.autoRetryCount,customPrompts:i.customPrompts',
  },
  {
    name: "wizard confirmation semi automatic label",
    original: 'b.formData.defaultMode==="auto"?"自动模式":b.formData.defaultMode==="manual"?"手动模式":"未知模式"',
    replacement: 'b.formData.defaultMode==="auto"?"自动模式":b.formData.defaultMode==="semi-auto"?"半自动模式":"未知模式"',
  },
]);

// Keep the generated TXT wizard defaults aligned with the Rust splitter. The
// legacy dialog is shipped as a static bundle, so its simple suffix list and
// custom example must mention `话` as well as `章/回/...`; otherwise a user
// who edits the pattern manually still misses headings such as `第1话 荷包蛋`.
await patchAsset("Wizard-DMWAeO_F.js", [
  {
    name: "txt split suffix includes episode marker",
    original: 'chapterSuffix:"章回卷节集部"',
    replacement: 'chapterSuffix:"章回话卷节集部"',
  },
  {
    name: "txt split custom example includes episode marker",
    original: '[章回部节集卷].*',
    replacement: '[章回话部节集卷].*',
  },
  {
    name: "txt split suffix option includes episode marker",
    original: 'value:"章回卷节集部"',
    replacement: 'value:"章回话卷节集部"',
  },
]);

{
  const fileName = "Wizard-DMWAeO_F.js";
  const filePath = path.join(assets, fileName);
  let source = await readFile(filePath, "utf8");
  const oldPlaceholder = 'placeholder:"^\\\\s*[第卷][0123456789一二三四五六七八九十零〇百千两]*[章回部节集卷].*"';
  const newPlaceholder = 'placeholder:"^\\\\s*[第卷][0123456789一二三四五六七八九十零〇百千两]*[章回话部节集卷].*"';
  if (!source.includes(newPlaceholder)) {
    if (!source.includes(oldPlaceholder)) throw new Error(`legacy asset is not at the expected revision (${fileName}: TXT custom placeholder)`);
    source = source.replace(oldPlaceholder, newPlaceholder);
    await writeFile(filePath, source, "utf8");
  }
}

{
  const fileName = "Wizard-DMWAeO_F.js";
  const filePath = path.join(assets, fileName);
  let source = await readFile(filePath, "utf8");
  source = source.replaceAll(
    "默认 3 次；每个章节的每个流程独立计数。",
    "自动改写时每个场景独立计数；其他流程按章节计数。默认 3 次；0 表示不重试。",
  );
  const legacyRetryField = ',t("div",{class:"field retry-count-field"},[t("h3",{class:"section-title"},"重试次数"),t("div",{class:"retry-input"},[d(j,{modelValue:e.formData.autoRetryCount,"onUpdate:modelValue":n[3]||(n[3]=V=>e.formData.autoRetryCount=V),min:0,max:10,"default-value":3,"show-input":!0},null,8,["modelValue"])]),t("p",{class:"section-tip"},"自动改写时每个场景独立计数；其他流程按章节计数。默认 3 次；0 表示不重试。")])';
  source = source.replaceAll(legacyRetryField, "");
  const retryMarker = '"data-renovel-retry-count":"wizard"';
  if (!source.includes(retryMarker)) {
    const tipPattern = /n\[21\]\|\|\(n\[21\]=t\("p",\{class:"section-tip"\}.*?,-1\)\)/;
    const match = source.match(tipPattern);
    if (!match || match.index === undefined) throw new Error(`legacy asset is not at the expected revision (${fileName}: retry UI)`);
    const retryField = `${match[0]},t("div",{class:"field retry-count-field","data-renovel-retry-count":"wizard"},[t("h3",{class:"section-title"},"重试次数"),t("div",{class:"retry-input"},[d(j,{modelValue:e.formData.autoRetryCount,"onUpdate:modelValue":V=>e.formData.autoRetryCount=V,min:0,max:10,"default-value":3,"show-input":!0},null,8,["modelValue"])]),t("p",{class:"section-tip"},"自动改写时每个场景独立计数；其他流程按章节计数。默认 3 次；0 表示不重试。")])`;
    source = source.replace(match[0], retryField);
  }
  await writeFile(filePath, source, "utf8");
}

await patchAsset("ProjectEditDialog-HBPVTwhR.js", [
  {
    name: "project settings default mode",
    alreadyPatched: 'defaultMode:"semi-auto"',
    original: 'defaultMode:"auto",concurrency:3,expandWordCount:1e3,aiConfig:null',
    replacement: 'defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,aiConfig:null',
  },
  {
    name: "project settings two modes",
    original: 'e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="auto",disabled:!0}])},[e("div",mt,[l(u(ae),{size:14})]),t[18]||(t[18]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"自动模式"),e("div",{class:"mode-desc-sm"},"自动化批量处理，适合整本书改写")],-1)),o.defaultMode==="auto"?(m(),g("div",pt,[l(u(W),{size:14})])):P("",!0)],2),e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="semi-auto",disabled:!0}])},[e("div",vt,[l(u(Fe),{size:14})]),t[19]||(t[19]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"半自动模式"),e("div",{class:"mode-desc-sm"},"用户标注 + 自动改写，平衡控制与效率")],-1)),o.defaultMode==="semi-auto"?(m(),g("div",ft,[l(u(W),{size:14})])):P("",!0)],2),e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="manual",disabled:!0}])},[e("div",bt,[l(u(ie),{size:14})]),t[20]||(t[20]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"手动模式"),e("div",{class:"mode-desc-sm"},"AI 对话式精细改写，适合单章润色")],-1)),o.defaultMode==="manual"?(m(),g("div",_t,[l(u(W),{size:14})])):P("",!0)],2)])])',
    replacement: 'e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="auto",disabled:!0}])},[e("div",mt,[l(u(ae),{size:14})]),t[18]||(t[18]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"自动模式"),e("div",{class:"mode-desc-sm"},"章节完成总结后立即排队改写")],-1)),o.defaultMode==="auto"?(m(),g("div",pt,[l(u(W),{size:14})])):P("",!0)],2),e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="semi-auto",disabled:!0}])},[e("div",vt,[l(u(Fe),{size:14})]),t[19]||(t[19]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"半自动模式"),e("div",{class:"mode-desc-sm"},"分阶段审核后进入下一步")],-1)),o.defaultMode==="semi-auto"?(m(),g("div",ft,[l(u(W),{size:14})])):P("",!0)],2)])])',
  },
  {
    name: "project retry count state",
    alreadyPatched: 'autoRetryCount:3,exportFormat:"txt",aiConfig:null',
    original: 'o=F({name:"",defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,aiConfig:null})',
    replacement: 'o=F({name:"",defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,autoRetryCount:3,aiConfig:null})',
  },
  {
    name: "project retry count reset",
    alreadyPatched: 'o.expandWordCount=1e3,o.autoRetryCount=3,o.exportFormat="txt",o.aiConfig=null,h.value=null',
    original: 'o.expandWordCount=1e3,o.aiConfig=null,h.value=null',
    replacement: 'o.expandWordCount=1e3,o.autoRetryCount=3,o.aiConfig=null,h.value=null',
  },
  {
    name: "project retry count load",
    alreadyPatched: 'o.expandWordCount=i.project.expandWordCount??1e3,o.autoRetryCount=i.project.autoRetryCount??3,o.exportFormat=i.project.exportFormat==="epub"?"epub":"txt"',
    original: 'o.expandWordCount=i.project.expandWordCount??1e3,await be()',
    replacement: 'o.expandWordCount=i.project.expandWordCount??1e3,o.autoRetryCount=i.project.autoRetryCount??3,await be()',
  },
  {
    name: "project retry count save",
    alreadyPatched: 'exportFormat:o.exportFormat,modelId:n.value.id',
    original: 'const t={name:o.name,concurrency:o.concurrency,expandWordCount:o.expandWordCount,modelId:n.value.id,customPrompts:s}',
    replacement: 'const t={name:o.name,concurrency:o.concurrency,expandWordCount:o.expandWordCount,autoRetryCount:o.autoRetryCount,modelId:n.value.id,customPrompts:s}',
  },
]);

await patchAsset("ProjectEditDialog-HBPVTwhR.js", [
  {
    name: "settings lock follows pipeline store",
    alreadyPatched: 'const i=de,O=ne,I=Me(),pipeline=Re();',
    original: 'const i=de,O=ne,I=Me();Re();',
    replacement: 'const i=de,O=ne,I=Me(),pipeline=Re();',
  },
  {
    name: "settings lock seeds project running state",
    alreadyPatched: 'be=async()=>{if(i.project){const t=i.project.id,r=pipeline.lastPipelineCancelled?.projectId!==t&&(pipeline.isProjectRunning(t)||i.project.status===le.RUNNING);pipeline.setProjectRunning(t,r),p.value=r}},syncRunningLock=',
    original: 'be=async()=>{i.project&&(pipeline.setProjectRunning(i.project.id,i.project.status===le.RUNNING),p.value=pipeline.isProjectRunning(i.project.id))}',
    replacement: 'be=async()=>{if(i.project){const t=i.project.id,r=pipeline.isProjectRunning(t)||i.project.status===le.RUNNING&&pipeline.lastPipelineCancelled?.projectId!==t;pipeline.setProjectRunning(t,r),p.value=r}}',
  },
  {
    name: "settings lock reacts to cancellation",
    alreadyPatched: 'z(()=>pipeline.runningProjectIds,syncRunningLock,{deep:!0})',
    original: 'z(()=>i.project?.status,s=>{i.project&&(p.value=s===le.RUNNING)})',
    replacement: 'z(()=>i.project?.status,()=>{i.project&&(p.value=pipeline.isProjectRunning(i.project.id))}),z(()=>pipeline.runningProjectIds,()=>{i.project&&(p.value=pipeline.isProjectRunning(i.project.id))},{deep:!0})',
  },
]);

// The generated project settings dialog has no source component in this
// repository. Keep its system-prompt selector aligned with PromptManagement
// while preserving both prompt values in the project copy.
{
  const fileName = "ProjectEditDialog-HBPVTwhR.js";
  const filePath = path.join(assets, fileName);
  let source = await readFile(filePath, "utf8");
  if (!source.includes("systemPromptPart")) {
    const stateAnchor = 'd=F({identify:"",breakthrough:"",rewrite:""}),c=F({commonPrompt:"",categoryPrompts:{}})';
    const stateReplacement = 'd=F({identify:"",breakthrough:"",breakthroughAfter:"",rewrite:""}),systemPromptPart=_("before"),c=F({commonPrompt:"",categoryPrompts:{}})';
    if (!source.includes(stateAnchor)) throw new Error(`legacy asset is not at the expected revision (${fileName}: system prompt state)`);
    source = source.replace(stateAnchor, stateReplacement);

    source = source.replaceAll(
      'd.identify="",v.value=[],d.breakthrough="",d.rewrite=""',
      'd.identify="",v.value=[],d.breakthrough="",d.breakthroughAfter="",systemPromptPart.value="before",d.rewrite=""',
    );
    const customLoad = 's&&(s.identifyPrompt&&(d.identify=s.identifyPrompt,v.value=se(s.identifyPrompt)),s.breakthroughPrompt&&(d.breakthrough=s.breakthroughPrompt),s.rewritePrompt)';
    const customLoadReplacement = 's&&(s.identifyPrompt&&(d.identify=s.identifyPrompt,v.value=se(s.identifyPrompt)),s.breakthroughPrompt&&(d.breakthrough=s.breakthroughPrompt),s.breakthroughPromptAfter!==void 0&&(d.breakthroughAfter=s.breakthroughPromptAfter||""),s.rewritePrompt)';
    if (!source.includes(customLoad)) throw new Error(`legacy asset is not at the expected revision (${fileName}: system prompt load)`);
    source = source.replace(customLoad, customLoadReplacement);

    const templateLoad = 'd.breakthrough||(d.breakthrough=t.breakthroughTemplate||"")';
    const templateLoadReplacement = 'd.breakthrough||(d.breakthrough=t.breakthroughTemplate||""),d.breakthroughAfter||(d.breakthroughAfter=t.breakthroughTemplateAfter||"")';
    if (!source.includes(templateLoad)) throw new Error(`legacy asset is not at the expected revision (${fileName}: template prompt load)`);
    source = source.replace(templateLoad, templateLoadReplacement);

    const beforeCustomLoad = 'const s=await me();if(i.project.modelId){';
    if (!source.includes(beforeCustomLoad)) throw new Error(`legacy asset is not at the expected revision (${fileName}: prompt load order)`);
    source = source.replace(beforeCustomLoad, 'await fe();const s=await me();if(i.project.modelId){');
    const afterCustomLoad = 'await fe(),v.value.length>0&&(S.value=[v.value[0].id])';
    if (!source.includes(afterCustomLoad)) throw new Error(`legacy asset is not at the expected revision (${fileName}: prompt load completion)`);
    source = source.replace(afterCustomLoad, 'v.value.length>0&&(S.value=[v.value[0].id])');

    const savePrompt = 'd.breakthrough&&(s.breakthroughPrompt=d.breakthrough),s.rewritePrompt=De(c)';
    const savePromptReplacement = 'd.breakthrough&&(s.breakthroughPrompt=d.breakthrough),s.breakthroughPromptAfter=d.breakthroughAfter,s.rewritePrompt=De(c)';
    if (!source.includes(savePrompt)) throw new Error(`legacy asset is not at the expected revision (${fileName}: system prompt save)`);
    source = source.replace(savePrompt, savePromptReplacement);

    const start = source.indexOf('l(R,{key:"breakthrough"');
    const end = source.indexOf('l(R,{key:"identify"', start);
    if (start < 0 || end < 0) throw new Error(`legacy asset is not at the expected revision (${fileName}: system prompt selector)`);
    const systemTab = 'l(R,{key:"breakthrough"},{title:f(()=>[e("span",Gt,[l(u(Ne),{size:14}),t[33]||(t[33]=E(" 系统提示 ",-1))])]),default:f(()=>[e("div",Xt,[e("label",{class:"tab-label",for:"project-system-prompt-part"},"系统提示词位置"),e("select",{id:"project-system-prompt-part",class:"ped-select prompt-part-select",value:systemPromptPart.value,onChange:a=>systemPromptPart.value=a.target.value,disabled:p.value},[e("option",{value:"before"},"前置系统提示词"),e("option",{value:"after"},"后置系统提示词（上下文尾部）")]),l(Ee,{modelValue:systemPromptPart.value==="after"?d.breakthroughAfter:d.breakthrough,"onUpdate:modelValue":t[8]||(t[8]=a=>systemPromptPart.value==="after"?d.breakthroughAfter=a:d.breakthrough=a),disabled:p.value},null,8,["modelValue"])])]),_:1}),';
    source = source.slice(0, start) + systemTab + source.slice(end);
    await writeFile(filePath, source, "utf8");
  }
  const legacyReset = 'S.value=[],d.identify="",d.breakthrough="",d.rewrite=""';
  const resetWithSuffix = 'S.value=[],d.identify="",d.breakthrough="",d.breakthroughAfter="",systemPromptPart.value="before",d.rewrite=""';
  if (source.includes(legacyReset)) {
    source = source.replaceAll(legacyReset, resetWithSuffix);
    await writeFile(filePath, source, "utf8");
  }
}

{
  const cssPath = path.join(assets, "ProjectEditDialog-D1P7b8u7.css");
  let css = await readFile(cssPath, "utf8");
  if (!css.includes(".prompt-part-select")) {
    css += ".custom-modal-container[data-v-d0fe2c6b] .prompt-part-select{width:100%;min-height:38px;margin:0 0 var(--space-3);padding:0 var(--space-3);color:var(--text-primary);background:var(--bg-surface);border:1px solid var(--border-default);border-radius:var(--radius-md);font:inherit}.custom-modal-container[data-v-d0fe2c6b] .prompt-part-select:focus{outline:2px solid var(--border-focus);outline-offset:1px}";
    await writeFile(cssPath, css, "utf8");
  }
}

// The native workbench uses the legacy model-management route. Keep the
// provider-specific retry interval visible there as well as in the modern
// management page; the bridge persists it with the selected model record.
await patchAsset("ModelManagement-CGJkAAxC.js", [
  {
    name: "model catalog refresh event",
    alreadyPatched: 'const request=parent&&typeof parent.invoke==="function"?parent.invoke(...args):M(...args);return Promise.resolve(request).then(response=>{const command=args[0];if(command==="create_ai_model"||command==="update_ai_model"||command==="delete_ai_model")window.dispatchEvent(new Event("renovel-model-catalog-changed"));return response})}',
    original: 'const invokeLegacy=(...args)=>{const parent=window.parent&&window.parent.__RENOVEL_WORKBENCH__;return parent&&typeof parent.invoke==="function"?parent.invoke(...args):M(...args)}',
    replacement: 'const invokeLegacy=(...args)=>{const parent=window.parent&&window.parent.__RENOVEL_WORKBENCH__;const request=parent&&typeof parent.invoke==="function"?parent.invoke(...args):M(...args);return Promise.resolve(request).then(response=>{const command=args[0];if(command==="create_ai_model"||command==="update_ai_model"||command==="delete_ai_model")window.dispatchEvent(new Event("renovel-model-catalog-changed"));return response})}',
  },
  {
    name: "model retry delay state",
    alreadyPatched: 'retryDelaySeconds:5',
    original: 'timeout:300})',
    replacement: 'timeout:300,retryDelaySeconds:5})',
  },
  {
    name: "model retry delay load",
    // The shared editor loads the complete model record itself. Its hook
    // replaces this legacy form loader after the illustration patch runs.
    alreadyPatched: [
      't.retryDelaySeconds=a.retryDelaySeconds??5',
      'Q=a=>{window.__RENOVEL_REFRESH_MODELS__=q;window.__RENOVEL_OPEN_MODEL_EDITOR__({modelId:a.id,provider:a.provider})}',
    ],
    original: 't.timeout=a.timeout,h.value=!0',
    replacement: 't.timeout=a.timeout,t.retryDelaySeconds=a.retryDelaySeconds??5,h.value=!0',
  },
  {
    name: "model retry delay reset",
    alreadyPatched: 't.retryDelaySeconds=5,D.value=[]',
    original: 't.timeout=300,D.value=[]',
    replacement: 't.timeout=300,t.retryDelaySeconds=5,D.value=[]',
  },
  {
    name: "model retry delay save",
    alreadyPatched: 'const a={...Ue(t),retryDelaySeconds:t.retryDelaySeconds}',
    original: 'const a=Ue(t);if(T.value==="add")',
    replacement: 'const a={...Ue(t),retryDelaySeconds:t.retryDelaySeconds};if(T.value==="add")',
  },
]);

{
  const fileName = "ModelManagement-CGJkAAxC.js";
  const filePath = path.join(assets, fileName);
  let source = await readFile(filePath, "utf8");
  const timeoutField = 's("div",Bs,[e[51]||(e[51]=s("label",{class:"param-label"},"Timeout (s)",-1)),o(G,{modelValue:t.timeout,"onUpdate:modelValue":e[13]||(e[13]=l=>t.timeout=l),min:10,max:600,step:10,class:"param-input"},null,8,["modelValue"])])';
  if (!source.includes(timeoutField)) {
    throw new Error(`legacy asset is not at the expected revision (${fileName}: retry delay UI)`);
  }
  const retryField = 's("div",{class:"param-item retry-delay-field","data-renovel-retry-delay":"model"},[e[62]||(e[62]=s("label",{class:"param-label"},"重试间隔（秒）",-1)),o(G,{modelValue:t.retryDelaySeconds,"onUpdate:modelValue":l=>t.retryDelaySeconds=l,min:0,max:3600,step:1,class:"param-input"},null,8,["modelValue"])])';
  // Remove every previously injected copy before inserting exactly one. This
  // keeps the generated legacy asset stable when the patch script is rerun.
  source = source.replaceAll(`,${retryField}`, "");
  source = source.replace(timeoutField, `${timeoutField},${retryField}`);
  await writeFile(filePath, source, "utf8");
}

// The generated settings dialog has no source component in this repository.
// Add the project-level retry field to its basic tab while keeping the patch
// idempotent across UI rebuilds.
{
  const fileName = "ProjectEditDialog-HBPVTwhR.js";
  const filePath = path.join(assets, fileName);
  let source = await readFile(filePath, "utf8");
  source = source.replaceAll(
    "默认 3 次；每个章节的每个流程独立计数。",
    "自动改写时每个场景独立计数；其他流程按章节计数。默认 3 次；0 表示不重试。",
  );
  const legacyRetryField = ',e("div",{class:"field retry-count-field"},[e("div",{class:"label"},"重试次数"),e("div",{class:"input-number-wrapper"},[l(he,{modelValue:o.autoRetryCount,"onUpdate:modelValue":t[28]||(t[28]=a=>o.autoRetryCount=a),min:0,max:10,disabled:p.value,"show-input":""},null,8,["modelValue","disabled"])]),e("div",{class:"field-tip"},"自动改写时每个场景独立计数；其他流程按章节计数。默认 3 次；0 表示不重试。")])';
  source = source.replaceAll(legacyRetryField, "");
  const retryMarker = '"data-renovel-retry-count":"project"';
  if (!source.includes(retryMarker)) {
    const wordInput = 'o.expandWordCount,"onUpdate:modelValue"';
    const inputIndex = source.indexOf(wordInput);
    if (inputIndex < 0) throw new Error(`legacy asset is not at the expected revision (${fileName}: retry UI)`);
    const sectionEnd = source.indexOf('])])],512),[[L,b.value==="basic"]])', inputIndex);
    if (sectionEnd < 0) throw new Error(`legacy asset is not at the expected revision (${fileName}: retry UI end)`);
    const retryField = ',e("div",{class:"field retry-count-field","data-renovel-retry-count":"project"},[e("div",{class:"label"},"重试次数"),e("div",{class:"input-number-wrapper"},[l(he,{modelValue:o.autoRetryCount,"onUpdate:modelValue":a=>o.autoRetryCount=a,min:0,max:10,disabled:p.value,"show-input":""},null,8,["modelValue","disabled"])]),e("div",{class:"field-tip"},"自动改写时每个场景独立计数；其他流程按章节计数。默认 3 次；0 表示不重试。")])';
    const insertionIndex = sectionEnd + 2;
    source = `${source.slice(0, insertionIndex)}${retryField}${source.slice(insertionIndex)}`;
  }
  await writeFile(filePath, source, "utf8");
}

// Project settings accept smaller scene targets than the legacy dialog used
// to expose. Keep the static bundle aligned with the runtime lower bound.
await patchAsset("ProjectEditDialog-HBPVTwhR.js", [
  {
    name: "project target character minimum",
    alreadyPatched: 'min:300,max:2e4,step:100',
    original: 'min:1e3,max:2e4,step:1e3',
    replacement: 'min:300,max:2e4,step:100',
  },
  {
    name: "project target character hint",
    alreadyPatched: ["范围：300-20000", "每章进入改写时，由模型将这笔新增字数预算分配给该章参与改写的场景。"],
    original: "范围：1000-20000",
    replacement: "范围：300-20000",
  },
]);

await patchAsset("ProjectEditDialog-HBPVTwhR.js", [
  {
    name: "project target character settings load",
    alreadyPatched: "strategyJson||\"{}\")",
    original: 't.success&&t.data&&(o.exportFormat=t.data.exportFormat==="epub"?"epub":"txt");await fe();',
    replacement: 't.success&&t.data&&(o.exportFormat=t.data.exportFormat==="epub"?"epub":"txt",(()=>{try{const s=JSON.parse(t.data.strategyJson||"{}"),r=Number(s.targetCharacters??s.target_characters);Number.isFinite(r)&&(o.expandWordCount=r)}catch{}})());await fe();',
  },
]);

// The legacy creation wizard is still used by the native desktop and Android
// shells. Keep its input range and displayed hint in sync with the storage and
// server validation so 300 is preserved from the first form entry onward.
await patchAsset("Wizard-DMWAeO_F.js", [
  {
    name: "wizard target character minimum",
    alreadyPatched: 'min:300,max:2e4,step:100,"default-value":1e3',
    original: 'min:1e3,max:2e4,step:1e3,"default-value":1e3',
    replacement: 'min:300,max:2e4,step:100,"default-value":1e3',
  },
  {
    name: "wizard target character hint",
    alreadyPatched: ["范围：300-20000", "每章进入改写时，由模型将这笔新增字数预算分配给该章参与改写的场景。"],
    original: "范围：1000-20000",
    replacement: "范围：300-20000",
  },
]);

await patchAsset("ProjectList-R3GfWTol.js", [
  {
    name: "two mode labels",
    original: 'A=e=>e?e.defaultMode==="manual"?"手动模式":["准备就绪","智能拆分","内容总结","角色识别","深度改写","最终合并"][e.currentStage||0]||"未知阶段":"未知阶段",B=e=>e?.defaultMode==="manual",$=()=>D.push("/new-project"),U=e=>{e.defaultMode==="manual"?D.push(`/manual/${e.id}`):D.push(`/progress/${e.id}`)}',
    replacement: 'A=e=>e?e.defaultMode==="auto"?"自动模式":e.defaultMode==="semi-auto"?"半自动模式":["准备就绪","智能拆分","内容总结","识别待处理","AI改写","合并输出"][e.currentStage||0]||"未知阶段":"未知阶段",B=e=>!1,$=()=>D.push("/new-project"),U=e=>{D.push(`/progress/${e.id}`)}',
  },
]);

await patchAsset("Progress-DLX7DR-T.js", [
  {
    name: "show all stages for both modes",
    original: 't=S(()=>h.project?.defaultMode==="semi-auto"?E.filter(u=>u.stage===k.IDENTIFY||u.stage===k.REWRITE||u.stage===k.MERGE_BOOK):E)',
    replacement: 't=S(()=>E)',
  },
  {
    name: "allow live artifact navigation",
    alreadyPatched: 'f=g=>{if(!h.project)return!1;const u=t.value[g];return u?u.stage===k.MERGE_BOOK?!0:',
    original: 'f=g=>{if(!h.project)return!1;const u=t.value[g];return u?a.value===Y.COMPLETED&&s.value===k.COMPLETED?!0:n.value===-1?!1:s.value>u.stage||u.stage===s.value:!1}',
    replacement: 'f=g=>{if(!h.project)return!1;const u=t.value[g];return u?a.value===Y.COMPLETED&&s.value===k.COMPLETED?!0:n.value===-1?!1:h.isRunning||s.value>=u.stage:!1}',
  },
  {
    name: "remove identification rewrite shortcut",
    original: 'o.value&&d.value&&!c.showStopButton?',
    replacement: 'Boolean(0)?',
  },
]);
