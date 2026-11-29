import { readdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const assetsDir = path.join(root, "apps/ui/public/workbench/assets");

function replaceOnce(source, original, replacement, label) {
  const originalCount = source.split(original).length - 1;
  const replacementCount = source.split(replacement).length - 1;
  if (originalCount === 0 && replacementCount === 1) return source;
  if (originalCount !== 1 || replacementCount !== 0) {
    throw new Error(`${label}: expected one original or patched anchor, found ${originalCount}/${replacementCount}`);
  }
  return source.replace(original, replacement);
}

export function patchLegacyProjectStoreSource(source) {
  let patched = replaceOnce(source,
    'currentChapters:[],loading:!1,error:null}),getters',
    'currentChapters:[],loading:!1,error:null,deletingProjects:{},catalogueRevision:0}),getters',
    "project deletion state");
  patched = replaceOnce(patched,
    'try{const r=await o("list_projects");r.success',
    'try{const revision=this.catalogueRevision,r=await o("list_projects");if(revision!==this.catalogueRevision)return;r.success',
    "project catalogue revision");
  patched = replaceOnce(patched,
    'maxSceneExpansionCharacters:r.maxSceneExpansionCharacters,customPrompts',
    'maxSceneExpansionCharacters:r.maxSceneExpansionCharacters,exportFormat:r.exportFormat,customPrompts',
    "project creation export format");
  patched = replaceOnce(patched,
    'this.projects.push(s);try{await this.parseProjectBook(s.id)}catch(c){console.error("书籍解析失败:",c)}return s',
    'this.catalogueRevision++;this.projects=[...this.projects.filter(project=>project.id!==s.id),s];return s',
    "acknowledge committed project");
  const start = patched.indexOf('async deleteProject(r){');
  const end = patched.indexOf(',clearError()', start);
  if (start < 0 || end < 0 || patched.lastIndexOf('async deleteProject(r){') !== start) {
    throw new Error("project deletion anchor missing or duplicated");
  }
  const action = `async deleteProject(r){
    if(this.deletingProjects[r])return false;
    this.deletingProjects[r]=true;
    this.error=null;
    try{
      const response=await o("delete_project",{id:r});
      if(!response.success)throw new Error(response.error?.message||"删除项目失败");
      this.catalogueRevision++;
      this.projects=this.projects.filter(project=>project.id!==r);
      if(this.currentProject?.id===r){this.currentProject=null;this.currentChapters=[];}
      void l(async()=>{const{usePipelineStore}=await import("./pipeline-CB9O-Iho.js?v=20261016c");return{usePipelineStore}},__vite__mapDeps([0,1,2]))
        .then(({usePipelineStore})=>usePipelineStore().clearProjectState(r))
        .catch(error=>console.warn("清理已删除项目的任务缓存失败",error));
      return true;
    }catch(error){
      this.error=error instanceof Error?error.message:"删除项目失败";
      return false;
    }finally{
      delete this.deletingProjects[r];
    }
  }`;
  return patched.slice(0, start) + action + patched.slice(end);
}

export function patchLegacyProjectListSource(source) {
  let patched = replaceOnce(source,
    'nt(S,e=>{if(C.value)return;if(e.length===0)',
    'nt(S,e=>{if(e.length===0)',
    "project selection after delete");
  patched = replaceOnce(patched,
    'at=async e=>{dt.confirm',
    'at=e=>{if(g.deletingProjects[e.id])return;dt.confirm',
    "prevent duplicate project deletion");
  patched = replaceOnce(patched,
    'onOk:async()=>{const deleted=await g.deleteProject(e.id);deleted?vt.success("已删除"):vt.error(g.error||"删除项目失败")}',
    'onOk:()=>{void g.deleteProject(e.id).then(deleted=>{deleted?vt.success("已删除"):vt.error(g.error||"删除项目失败")})}',
    "project deletion feedback");
  const archiveActions = `actions:i(()=>[
    s("button",{class:"m-btn ghost",onClick:()=>window.__RENOVEL_PROJECT_ARCHIVES__?.openExport(P.value,p.value),disabled:!P.value.length},"导出项目包",8,["disabled"]),
    s("button",{class:"m-btn ghost",onClick:()=>window.__RENOVEL_PROJECT_ARCHIVES__?.openImport(async projects=>{
      g.catalogueRevision++;
      await H();
      if(g.error)throw new Error(g.error);
      const first=projects.find(project=>!project.alreadyImported);
      if(first){b.value="all";y.value="";p.value=first.projectId;}
    })},"导入项目包"),
    s("button",{class:"m-btn primary",onClick:$}`;
  patched = replaceOnce(patched,
    'actions:i(()=>[s("button",{class:"m-btn primary",onClick:$}',
    archiveActions,
    "project archive actions");
  for (const [before, after] of [
    ['class:"m-btn ghost",onClick:()=>window.__RENOVEL_ILLUSTRATIONS__?.open({projectId:o.value.id,view:"cover"})', 'class:"m-btn ghost",disabled:g.deletingProjects[o.value.id],onClick:()=>window.__RENOVEL_ILLUSTRATIONS__?.open({projectId:o.value.id,view:"cover"})'],
    ['class:"m-btn primary",onClick:t[3]||(t[3]=a=>U(o.value))', 'class:"m-btn primary",disabled:g.deletingProjects[o.value.id],onClick:t[3]||(t[3]=a=>U(o.value))'],
    ['class:"m-btn ghost",onClick:t[4]||(t[4]=a=>et(o.value))', 'class:"m-btn ghost",disabled:g.deletingProjects[o.value.id],onClick:t[4]||(t[4]=a=>et(o.value))'],
    ['class:"m-btn danger",onClick:t[5]||(t[5]=a=>at(o.value))},[l(d(Nt),{size:14}),t[32]||(t[32]=u(" 删除 ",-1))]', 'class:"m-btn danger",disabled:g.deletingProjects[o.value.id],"aria-busy":Boolean(g.deletingProjects[o.value.id]),onClick:t[5]||(t[5]=a=>at(o.value))},[l(d(Nt),{size:14}),u(g.deletingProjects[o.value.id]?" 删除中… ":" 删除 ")]'],
  ]) patched = replaceOnce(patched, before, after, "project action state");
  return patched;
}

export function patchLegacyWizardSource(source) {
  const guarded = replaceOnce(source,
    'u=async()=>{T.value=!0;try{const h=i.modelId;',
    'u=async()=>{if(T.value)return;T.value=!0;try{const h=i.modelId;',
    "wizard creation in flight guard");
  return replaceOnce(guarded,
    'La={key:0,class:"creating-overlay"}',
    'La={key:0,class:"creating-overlay",role:"status","aria-live":"polite","aria-busy":"true"}',
    "wizard creating status");
}

function patchLegacyProjectRouteSource(source) {
  const preloaded = replaceOnce(source, '"assets/ProjectList-R3GfWTol.js"', '"assets/ProjectList-R3GfWTol.js?v=2.2.0"', "project list preload version");
  return replaceOnce(preloaded, '"./ProjectList-R3GfWTol.js?v=20261002d"', '"./ProjectList-R3GfWTol.js?v=2.2.0"', "project list import version");
}

export async function patchLegacyProjectLoading(directory = assetsDir) {
  const files = await readdir(directory);
  const patches = [
    [/^project-[^/]+\.js$/, patchLegacyProjectStoreSource],
    [/^ProjectList-[^/]+\.js$/, patchLegacyProjectListSource],
    [/^Wizard-[^/]+\.js$/, patchLegacyWizardSource],
    [/^index-BgQ00rP4\.js$/, patchLegacyProjectRouteSource],
  ];
  for (const [pattern, patch] of patches) {
    const matching = files.filter(file => pattern.test(file));
    if (matching.length !== 1) throw new Error(`project loading patch expected one ${pattern} bundle, found ${matching.length}`);
    const filePath = path.join(directory, matching[0]);
    const source = await readFile(filePath, "utf8");
    const patched = patch(source);
    if (patched !== source) await writeFile(filePath, patched, "utf8");
  }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  await patchLegacyProjectLoading();
}
