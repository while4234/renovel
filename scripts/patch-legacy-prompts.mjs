import { readFileSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const assetPath = resolve(root, "apps/ui/public/workbench/assets/PromptManagement-D12WuRb_.js");
const cssPath = resolve(root, "apps/ui/public/workbench/assets/PromptManagement-CgC2HdaM.css");

let asset = readFileSync(assetPath, "utf8");
if (!asset.includes("breakthroughAfter")) {
  const replacements = [
    [
      '_=A({identify:"",breakthrough:"",rewrite:""})',
      ' _=A({identify:"",breakthrough:"",breakthroughAfter:"",rewrite:""})'.trimStart(),
    ],
    [
      '_.breakthrough=t.breakthroughTemplate||"",_.rewrite=',
      '_.breakthrough=t.breakthroughTemplate||"",_.breakthroughAfter=t.breakthroughTemplateAfter||"",_.rewrite=',
    ],
    [
      'const e={identify:"identifyTemplate",breakthrough:"breakthroughTemplate",rewrite:"rewriteTemplate"}',
      'const e={identify:"identifyTemplate",breakthrough:"breakthroughTemplate",breakthroughAfter:"breakthroughTemplateAfter",rewrite:"rewriteTemplate"}',
    ],
    [
      'await m.updateTemplate(c.value.id,{identifyTemplate:Ie(P.value),breakthroughTemplate:_.breakthrough,rewriteTemplate:t,name:w.value})',
      'await m.updateTemplate(c.value.id,{identifyTemplate:Ie(P.value),breakthroughTemplate:_.breakthrough,breakthroughTemplateAfter:_.breakthroughAfter,rewriteTemplate:t,name:w.value})',
    ],
  ];
  for (const [from, to] of replacements) {
    if (!asset.includes(from)) throw new Error(`legacy prompt patch anchor not found: ${from}`);
    asset = asset.replace(from, to);
  }

  const start = asset.indexOf('s(E,{key:"breakthrough"}');
  const end = asset.indexOf('s(E,{key:"identify"}', start);
  if (start < 0 || end < 0) throw new Error("legacy system prompt tab anchor not found");
  const systemTab = 's(E,{key:"breakthrough"},{title:i(()=>[a("span",pt,[s(r(Me),{size:14}),e[22]||(e[22]=n(" 系统破甲 ",-1))])]),default:i(()=>[a("div",vt,[a("div",{class:"prompt-part-label"},"前置系统提示词"),s(Ve,{modelValue:_.breakthrough,"onUpdate:modelValue":o=>_.breakthrough=o,onBlur:o=>de("breakthrough")},null,8,["modelValue"])]),a("div",vt,[a("div",{class:"prompt-part-label"},"后置系统提示词（上下文尾部）"),s(Ve,{modelValue:_.breakthroughAfter,"onUpdate:modelValue":o=>_.breakthroughAfter=o,onBlur:o=>de("breakthroughAfter")},null,8,["modelValue"])])]),_:1}),';
  asset = asset.slice(0, start) + systemTab + asset.slice(end);
  writeFileSync(assetPath, asset);
}

let css = readFileSync(cssPath, "utf8");
if (!css.includes(".prompt-part-label")) {
  css += ".prompt-management[data-v-0037f0d7] .prompt-part-label{margin:0 0 8px;color:var(--text-secondary,#a1a1aa);font-size:12px;font-weight:600}.prompt-management[data-v-0037f0d7] .prompt-part-label+textarea{margin-bottom:16px}";
  writeFileSync(cssPath, css);
}
