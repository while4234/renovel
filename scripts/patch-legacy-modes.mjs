import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const assets = path.join(root, "apps", "ui", "public", "workbench", "assets");

async function patchAsset(fileName, patches) {
  const filePath = path.join(assets, fileName);
  let source = await readFile(filePath, "utf8");
  let changed = false;
  for (const patch of patches) {
    if (source.includes(patch.replacement)) continue;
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
    original: 'defaultMode:"auto",concurrency:3,expandWordCount:1e3',
    replacement: 'defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3',
  },
  {
    name: "two enabled mode cards",
    original: 't("div",{class:O(["mode-card","mode-card--disabled",{active:e.formData.defaultMode==="semi-auto"}]),onClick:q(()=>{},["prevent"])},[t("div",As,[d(x(Qt),{size:16})]),n[12]||(n[12]=t("div",{class:"mode-content"},[t("div",{class:"mode-name"},[P(" 半自动模式 "),t("span",{class:"dev-badge"},"开发中")]),t("div",{class:"mode-desc"},"用户标注 + 自动改写，平衡控制与效率")],-1))],2),t("div",{class:O(["mode-card","mode-card--disabled",{active:e.formData.defaultMode==="manual"}]),onClick:q(()=>{},["prevent"])},[t("div",Es,[d(x(ut),{size:16})]),n[13]||(n[13]=t("div",{class:"mode-content"},[t("div",{class:"mode-name"},[P(" 手动模式 "),t("span",{class:"dev-badge"},"开发中")]),t("div",{class:"mode-desc"},"AI 对话式精细改写，适合单章润色")],-1))],2)',
    replacement: 't("div",{class:O(["mode-card",{active:e.formData.defaultMode==="semi-auto"}]),onClick:()=>e.formData.defaultMode="semi-auto"},[t("div",As,[d(x(Qt),{size:16})]),n[12]||(n[12]=t("div",{class:"mode-content"},[t("div",{class:"mode-name"},"半自动模式"),t("div",{class:"mode-desc"},"分阶段审核后进入下一步")],-1))],2)',
  },
]);

await patchAsset("ProjectEditDialog-HBPVTwhR.js", [
  {
    name: "project settings default mode",
    original: 'defaultMode:"auto",concurrency:3,expandWordCount:1e3,aiConfig:null',
    replacement: 'defaultMode:"semi-auto",concurrency:3,expandWordCount:1e3,aiConfig:null',
  },
  {
    name: "project settings two modes",
    original: 'e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="auto",disabled:!0}])},[e("div",mt,[l(u(ae),{size:14})]),t[18]||(t[18]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"自动模式"),e("div",{class:"mode-desc-sm"},"自动化批量处理，适合整本书改写")],-1)),o.defaultMode==="auto"?(m(),g("div",pt,[l(u(W),{size:14})])):P("",!0)],2),e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="semi-auto",disabled:!0}])},[e("div",vt,[l(u(Fe),{size:14})]),t[19]||(t[19]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"半自动模式"),e("div",{class:"mode-desc-sm"},"用户标注 + 自动改写，平衡控制与效率")],-1)),o.defaultMode==="semi-auto"?(m(),g("div",ft,[l(u(W),{size:14})])):P("",!0)],2),e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="manual",disabled:!0}])},[e("div",bt,[l(u(ie),{size:14})]),t[20]||(t[20]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"手动模式"),e("div",{class:"mode-desc-sm"},"AI 对话式精细改写，适合单章润色")],-1)),o.defaultMode==="manual"?(m(),g("div",_t,[l(u(W),{size:14})])):P("",!0)],2)])])',
    replacement: 'e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="auto",disabled:!0}])},[e("div",mt,[l(u(ae),{size:14})]),t[18]||(t[18]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"自动模式"),e("div",{class:"mode-desc-sm"},"章节完成总结后立即排队改写")],-1)),o.defaultMode==="auto"?(m(),g("div",pt,[l(u(W),{size:14})])):P("",!0)],2),e("div",{class:j(["mode-card-sm",{active:o.defaultMode==="semi-auto",disabled:!0}])},[e("div",vt,[l(u(Fe),{size:14})]),t[19]||(t[19]=e("div",{class:"mode-info-sm"},[e("div",{class:"mode-name-sm"},"半自动模式"),e("div",{class:"mode-desc-sm"},"分阶段审核后进入下一步")],-1)),o.defaultMode==="semi-auto"?(m(),g("div",ft,[l(u(W),{size:14})])):P("",!0)],2)])])',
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
    original: 'f=g=>{if(!h.project)return!1;const u=t.value[g];return u?a.value===Y.COMPLETED&&s.value===k.COMPLETED?!0:n.value===-1?!1:s.value>u.stage||u.stage===s.value:!1}',
    replacement: 'f=g=>{if(!h.project)return!1;const u=t.value[g];return u?a.value===Y.COMPLETED&&s.value===k.COMPLETED?!0:n.value===-1?!1:h.isRunning||s.value>=u.stage:!1}',
  },
  {
    name: "remove identification rewrite shortcut",
    original: 'o.value&&d.value&&!c.showStopButton?',
    replacement: 'Boolean(0)?',
  },
]);
