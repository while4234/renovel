import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
async function patch(name, changes) {
  const file = path.join(root, "apps/ui/public/workbench/assets", name);
  let source = await readFile(file, "utf8");
  const original = source;
  source = source.replaceAll("插图工作台", "媒体工作台");
  for (const [before, after, previous] of changes) {
    const priorMergeShape = source
      .replace('mergeStats=K(null),statsLoading=K(!0),statsError=K(""),a=S', 'mergeStats=K(null),a=S')
      .replaceAll('disabled:mergeBusy.value||!r.currentProject?.id', 'disabled:mergeBusy.value||!o.value')
      .replaceAll('disabled:g.deletingProjects[o.value.id],', '')
      .replaceAll('window.addEventListener("renovel:illustrations:changed",onMergeIllustrationsChanged)', 'window.addEventListener("renovel:illustrations:changed",P)')
      .replaceAll('window.removeEventListener("renovel:illustrations:changed",onMergeIllustrationsChanged)', 'window.removeEventListener("renovel:illustrations:changed",P)');
    if (source.includes(after) || priorMergeShape.includes(after)) continue;
    if (before === 'n.value=response.data.content||"";readerSource.value=' && (source.includes('const loadMergeIllustrations=async') || source.includes('const loadMergeIllustrationsForChapter=async'))) continue;
    if (previous && source.includes(previous)) { source = source.replace(previous, after); continue; }
    const anchor = (Array.isArray(before) ? before : [before]).find(value => source.includes(value));
    if (!anchor) throw new Error(`Illustration hook anchor missing: ${name}: ${String(before).slice(0,80)}`);
    source = source.replace(anchor, after);
  }
  if (source !== original) await writeFile(file, source, "utf8");
}
if (!process.argv.includes("--models-only")) {
await patch("ProjectList-R3GfWTol.js", [
  ['s("div",Ut,[o.value.bookMetadata?.coverImage?', 's("div",{class:"cover",role:"button",tabindex:0,title:"编辑或生成封面",onClick:()=>window.__RENOVEL_ILLUSTRATIONS__?.open({projectId:o.value.id,view:"cover"}),onKeydown:a=>{if(a.key==="Enter"||a.key===" "){a.preventDefault();window.__RENOVEL_ILLUSTRATIONS__?.open({projectId:o.value.id,view:"cover"})}}},[o.value.bookMetadata?.coverImage?'],
  ['s("div",St,[a.bookMetadata?.coverImage?', 's("div",{class:"thumb",title:"编辑或生成封面",onClick:e=>{e.stopPropagation();window.__RENOVEL_ILLUSTRATIONS__?.open({projectId:a.id,view:"cover"})}},[a.bookMetadata?.coverImage?'],
  ['class:"thumb-img"},null,8,Tt)', 'class:"thumb-img",style:window.__RENOVEL_THUMBNAIL_STYLE__?.(a.bookMetadata?.thumbnailCrop)},null,12,Tt)', 'class:"thumb-img",style:window.__RENOVEL_THUMBNAIL_STYLE__?.(a.bookMetadata?.thumbnailCrop)},null,8,Tt)'],
  ['class:"cover-img"},null,8,Ft)', 'class:"cover-img",style:window.__RENOVEL_THUMBNAIL_STYLE__?.(o.value.bookMetadata?.thumbnailCrop)},null,12,Ft)'],
  ['s("div",oe,[s("button",{class:"m-btn primary"', 's("div",oe,[s("button",{class:"m-btn ghost",onClick:()=>window.__RENOVEL_ILLUSTRATIONS__?.open({projectId:o.value.id,view:"cover"})},"编辑封面"),s("button",{class:"m-btn primary"'],
]);
await patch("Progress-DLX7DR-T.js", [
  ['e("div",Nc,[h.value?', 'e("div",Nc,[!h.value?e("button",{type:"button",class:"header-action-btn renovel-illustration-entry",onClick:()=>window.__RENOVEL_ILLUSTRATIONS__?.open({projectId:l.value,view:"workspace"})},"媒体工作台"):null,h.value?'],
  ['readerSequence=K(0),readerSource=K("original")', 'readerHtml=K(""),readerWarning=K(""),readerSequence=K(0),readerSource=K("original")'],
  ['n.value=response.data.content||"";readerSource.value=', 'n.value=response.data.content||"";readerHtml.value=response.data.illustratedHtml||"";readerWarning.value=response.data.unresolvedPlacementIds?.length?"部分插图位置已失效，请在媒体工作台重新定位。":"";readerSource.value='],
  ['b()?(p(),w("div",bn,[(p(!0),w(ne,null,de(y.value,(R,v)=>(p(),w("p",{key:v,class:"paragraph"},O(R),1))),128))]))', 'b()?(p(),w("div",bn,[readerWarning.value?(p(),w("p",{key:0,class:"renovel-illustration-warning",role:"status"},O(readerWarning.value),1)):U("",!0),readerHtml.value?(p(),w("div",{key:1,class:"renovel-illustrated-reader",innerHTML:readerHtml.value},null,8,["innerHTML"])):(p(!0),w(ne,{key:2},de(y.value,(R,v)=>(p(),w("p",{key:v,class:"paragraph"},O(R),1))),128))]))', 'b()?(p(),w("div",bn,[readerWarning.value?e("p",{class:"renovel-illustration-warning",role:"status"},readerWarning.value):null,readerHtml.value?e("div",{class:"renovel-illustrated-reader",innerHTML:readerHtml.value}):(p(!0),w(ne,null,de(y.value,(R,v)=>(p(),w("p",{key:v,class:"paragraph"},O(R),1))),128))]))'],
  ['window.addEventListener("pipeline-stage-complete",F)', 'window.addEventListener("pipeline-stage-complete",F),window.addEventListener("renovel:illustrations:changed",P)'],
  ['window.removeEventListener("pipeline-stage-complete",F)', 'window.removeEventListener("pipeline-stage-complete",F),window.removeEventListener("renovel:illustrations:changed",P)'],
  ['mergeStats=K(null),a=S', 'mergeBusy=K(!1),mergeNotice=K(""),exportCurrent=async format=>{if(mergeBusy.value||!r.currentProject?.id)return;mergeBusy.value=!0;mergeNotice.value="正在准备导出，请选择保存位置…";try{const response=await Z("export_illustrated_project",{projectId:r.currentProject.id,format});if(!response.success)throw new Error(response.error?.message||response.error||"导出失败");mergeNotice.value="已导出到所选位置。"}catch(error){mergeNotice.value=error.message||String(error)}finally{mergeBusy.value=!1}},mergeStats=K(null),a=S'],
  ['h.value?(p(),w("div",Ci,', 'e("section",{class:"renovel-merge-export","aria-label":"导出当前正文"},[e("h4",null,"导出当前正文"),e("p",null,"EPUB 包含封面和已插入的插图；TXT 只包含文字。未改写的章节使用原文。"),e("button",{type:"button",class:"action-btn primary",disabled:mergeBusy.value||!o.value,onClick:()=>exportCurrent("epub")},"导出图文 EPUB",8,["disabled"]),e("button",{type:"button",class:"action-btn",disabled:mergeBusy.value||!o.value,onClick:()=>exportCurrent("txt")},"导出纯文字 TXT",8,["disabled"]),e("p",{role:"status"},O(mergeNotice.value),1)]),h.value?(p(),w("div",Ci,'],
]);
}
const textParameters = 's("div",bs,[e[37]||(e[37]=s("div",{class:"section-header"},"参数配置",-1)),s("div",gs,[s("div",ys,[e[34]||(e[34]=s("div",{class:"info-label"},"Temperature",-1)),s("div",_s,g(v.value.temperature),1)]),s("div",ks,[e[35]||(e[35]=s("div",{class:"info-label"},"Max Tokens",-1)),s("div",ws,g(v.value.maxTokens),1)]),s("div",Cs,[e[36]||(e[36]=s("div",{class:"info-label"},"Timeout",-1)),s("div",Ms,g(ue(v.value.timeout))+"s",1)])])])';
const imageParameterFields = [
  ['文生图模型 ID', 'g(v.value.generationModelId||"未配置")'],
  ['图生图模型 ID', 'g(v.value.editModelId||"未配置")'],
  ['超时', 'g(ue(v.value.timeout))+"s"'],
  ['默认图像模型', 'v.value.isDefaultImage?"是":"否"'],
].map(([label, value]) => `s("div",{class:"info-item"},[s("div",{class:"info-label"},${JSON.stringify(label)}),s("div",{class:"info-value mono"},${value},1)])`).join(",");
const imageParameters = `(d(),m("div",{key:"image-parameters",class:"info-section renovel-image-bindings"},[s("div",{class:"section-header"},"图像生成配置"),s("div",{class:"info-grid"},[${imageParameterFields}]),s("p",{class:"info-hint"},"点击编辑管理默认图像模型。")]))`;
const legacyEditFields = 'T.value="edit",$.value=a.id,t.name=a.name,t.provider=a.provider,t.protocol=a.protocol,t.credentialRef=a.credentialRef,t.apiKey=a.apiKey,t.baseUrl=a.baseUrl,t.model=a.model,t.temperature=a.temperature,t.maxTokens=a.maxTokens,t.timeout=a.timeout,t.retryDelaySeconds=a.retryDelaySeconds??5,h.value=!0';
const previousImageEditHook = 'if(a.modelKind==="image"||a.provider==="custom_image"){window.__RENOVEL_REFRESH_MODELS__=q;window.__RENOVEL_ILLUSTRATIONS__?.open({view:"model",modelId:a.id});return}';
await patch("ModelManagement-CGJkAAxC.js", [
  ['const De=ie("bot",', 'const renovelImageModel=model=>model?.modelKind==="image"||model?.provider==="custom_image"||model?.protocol==="openai_images";const renovelVideoModel=model=>model?.modelKind==="video"||model?.provider==="linseek_video";const renovelModelDefault=(model,textDefaultId)=>renovelVideoModel(model)?Boolean(model.isDefaultVideo):renovelImageModel(model)?Boolean(model.isDefaultImage):model.id===textDefaultId;const De=ie("bot",', 'const renovelImageModel=model=>model?.modelKind==="image"||model?.provider==="custom_image"||model?.protocol==="openai_images";const renovelModelDefault=(model,textDefaultId)=>renovelImageModel(model)?Boolean(model.isDefaultImage):model.id===textDefaultId;const De=ie("bot",'],
  ['Z=()=>{T.value="add",$.value=null,W(),h.value=!0}', 'Z=()=>{window.__RENOVEL_REFRESH_MODELS__=q;window.__RENOVEL_OPEN_MODEL_EDITOR__({provider:"custom"})}'],
  [[`Q=a=>{${legacyEditFields}}`, `Q=a=>{${previousImageEditHook}${legacyEditFields}}`], 'Q=a=>{window.__RENOVEL_REFRESH_MODELS__=q;window.__RENOVEL_OPEN_MODEL_EDITOR__({modelId:a.id,provider:a.provider})}'],
  ['e[7]=l=>t.provider=l', 'e[7]=l=>{if(l==="custom_image"){h.value=!1;window.__RENOVEL_REFRESH_MODELS__=q;window.__RENOVEL_ILLUSTRATIONS__?.open({view:"model"})}else t.provider=l}'],
  ['o(n,{value:"anthropic"},{default:c(()=>[...e[61]', 'o(n,{value:"custom_image"},{default:c(()=>[f("Custom (OpenAI Image Compatible)")]),_:1}),o(n,{value:"anthropic"},{default:c(()=>[...e[61]'],
  ['custom:"Custom",anthropic:"Anthropic Messages"', 'custom:"Custom",custom_image:"Custom (OpenAI Image Compatible)",linseek_video:"LinSeek 视频",anthropic:"Anthropic Messages"', 'custom:"Custom",custom_image:"Custom (OpenAI Image Compatible)",anthropic:"Anthropic Messages"'],
  ['m("div",Pe,[o(Ie,', 'm("div",{class:"model-management","data-model-kind":v.value?.modelKind||"text"},[o(Ie,'],
  ['l.id===y.value?(d(),m("div",Re,[o(u(H),{size:10}),e[22]||(e[22]=s("span",null,"默认",-1))])):_("",!0)', 'renovelModelDefault(l,y.value)?(d(),m("div",Re,[o(u(H),{size:10}),s("span",null,renovelVideoModel(l)?"默认视频模型":renovelImageModel(l)?"默认图像模型":"默认",1)])):_("",!0)', 'renovelModelDefault(l,y.value)?(d(),m("div",Re,[o(u(H),{size:10}),s("span",null,renovelImageModel(l)?"默认图像模型":"默认",1)])):_("",!0)'],
  ['v.value.id===y.value?(d(),m("span",ts,[o(u(H),{size:10}),e[26]||(e[26]=f(" 默认 ",-1))])):_("",!0)', 'renovelModelDefault(v.value,y.value)?(d(),m("span",ts,[o(u(H),{size:10}),f(renovelVideoModel(v.value)?" 默认视频模型 ":renovelImageModel(v.value)?" 默认图像模型 ":" 默认 ",1)])):_("",!0)', 'renovelModelDefault(v.value,y.value)?(d(),m("span",ts,[o(u(H),{size:10}),f(renovelImageModel(v.value)?" 默认图像模型 ":" 默认 ",1)])):_("",!0)'],
  ['v.value.id!==y.value?(d(),m("button",{key:0,class:"toolbar-btn primary",onClick:e[4]||(e[4]=l=>pe(v.value.id))}', '!renovelVideoModel(v.value)&&!renovelImageModel(v.value)&&v.value.id!==y.value?(d(),m("button",{key:0,class:"toolbar-btn primary",onClick:e[4]||(e[4]=l=>pe(v.value.id))}', '!renovelImageModel(v.value)&&v.value.id!==y.value?(d(),m("button",{key:0,class:"toolbar-btn primary",onClick:e[4]||(e[4]=l=>pe(v.value.id))}'],
  [textParameters, `renovelImageModel(v.value)?${imageParameters}:${textParameters}`],
  ['placeholder:"选择提供商",class:"field-input"', 'placeholder:"选择提供商",triggerProps:{contentClass:"renovel-image-provider-menu"},class:"field-input"'],
]);
