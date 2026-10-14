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

// Keep the system-prompt editor compact on desktop and Android. The two
// values remain in the template state, while a single selector chooses which
// value the visible editor is editing.
if (!asset.includes("systemPromptPart")) {
  const stateAnchor = 'J=p("breakthrough"),u=p(!1)';
  const stateReplacement = 'J=p("breakthrough"),systemPromptPart=p("before"),u=p(!1)';
  if (!asset.includes(stateAnchor)) throw new Error(`legacy prompt patch anchor not found: ${stateAnchor}`);
  asset = asset.replace(stateAnchor, stateReplacement);
  const start = asset.indexOf('s(E,{key:"breakthrough"');
  const end = asset.indexOf('s(E,{key:"identify"', start);
  if (start < 0 || end < 0) throw new Error("legacy system prompt selector tab anchor not found");
  const systemTab = 's(E,{key:"breakthrough"},{title:i(()=>[a("span",pt,[s(r(Me),{size:14}),e[22]||(e[22]=n(" 系统破甲 ",-1))])]),default:i(()=>[a("div",vt,[a("label",{class:"prompt-part-label",for:"legacy-system-prompt-part"},"系统提示词位置"),a("select",{id:"legacy-system-prompt-part",class:"prompt-part-select",value:systemPromptPart.value,onChange:o=>systemPromptPart.value=o.target.value},[a("option",{value:"before"},"前置系统提示词"),a("option",{value:"after"},"后置系统提示词（上下文尾部）")]),s(Ve,{modelValue:systemPromptPart.value==="after"?_.breakthroughAfter:_.breakthrough,"onUpdate:modelValue":o=>systemPromptPart.value==="after"?_.breakthroughAfter=o:_.breakthrough=o,onBlur:o=>de(systemPromptPart.value==="after"?"breakthroughAfter":"breakthrough")},null,8,["modelValue"])])]),_:1}),';
  asset = asset.slice(0, start) + systemTab + asset.slice(end);
  writeFileSync(assetPath, asset);
}

let css = readFileSync(cssPath, "utf8");
if (!css.includes(".prompt-part-label")) {
  css += ".prompt-management[data-v-0037f0d7] .prompt-part-label{display:block;margin:0 0 8px;color:var(--text-secondary,#a1a1aa);font-size:12px;font-weight:600}.prompt-management[data-v-0037f0d7] .prompt-part-select{width:100%;min-height:40px;margin:0 0 16px;padding:0 12px;color:var(--text-primary,#f4f4f5);background:var(--bg-elevated,#27272a);border:1px solid var(--border-default,#3f3f46);border-radius:6px;font:inherit}.prompt-management[data-v-0037f0d7] .prompt-part-select:focus{outline:2px solid var(--border-focus,#71717a);outline-offset:1px}";
  writeFileSync(cssPath, css);
}
