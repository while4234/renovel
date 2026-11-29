import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {createRequire} from "node:module";
import {fileURLToPath} from "node:url";
import test from "node:test";
import {build} from "esbuild";

const require=createRequire(import.meta.url);
let chromium;
try { ({chromium}=require(process.env.RENOVEL_PLAYWRIGHT_MODULE||"playwright")); }
catch(error) { if(process.env.RENOVEL_PLAYWRIGHT_MODULE)throw error; }

test("shell navigation leaves illustration panels immediately, including the already-active route",{skip:!chromium},async t=>{
  const root=fileURLToPath(new URL('../../..',import.meta.url));
  const bundle=await build({absWorkingDir:root,entryPoints:['apps/ui/src/illustrations/entry.tsx'],bundle:true,write:false,platform:'browser',format:'iife',loader:{'.css':'empty'},define:{'process.env.NODE_ENV':'"production"'}});
  const browser=await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page=await browser.newPage();
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  await page.route('**/*',route=>route.fulfill({contentType:'text/html; charset=utf-8',body:'<div class="sidebar-container"><div class="menu-items"><a class="menu-item" href="#/projects">我的项目</a><a class="menu-item" href="#/model-management">模型配置</a><a class="menu-item" href="#/prompt-management">提示词配置</a></div></div><div class="main-container">正文</div>'}));
  await page.goto('http://127.0.0.1:41739/nav-fixture#/projects');
  await page.addScriptTag({content:await readFile(new URL('../public/workbench/shell-overlay.js',import.meta.url),'utf8')});
  await page.evaluate(()=>{
    window.requests=[];
    window.__RENOVEL_WORKBENCH__={invoke:async(command,args)=>{
      window.requests.push({command,...args});
      if(command==='illustration_request'&&args.method==='GET')return {success:true,data:args.path==='/api/illustration-jobs'?{jobs:[]}:{projectName:'验收',characters:{items:[],page:1,pageSize:5,total:0,totalPages:1},characterIndex:[],assets:[],models:[],jobs:[],scenes:[],placements:[],cover:null}};
      if(command==='get_global_defaults')return {success:true,data:{defaults:{}}};
      throw Error('Unexpected mutation '+command);
    }};
  });
  await page.addScriptTag({content:bundle.outputFiles[0].text});
  for(const label of ['我的项目','模型配置','提示词配置']){
    await page.evaluate(()=>window.__RENOVEL_ILLUSTRATIONS__.open({projectId:'qa',view:'workspace'}));
    await page.getByRole('dialog',{name:'媒体工作台',exact:true}).waitFor();
    assert.equal(await page.locator('.main-container').evaluate(element=>element.inert),true);
    assert.equal(await page.getByRole('link',{name:label,exact:true}).count(),1,await page.locator('body').evaluate(body=>body.outerHTML));
    await page.getByRole('link',{name:label,exact:true}).click();
    await page.getByRole('dialog',{name:'媒体工作台',exact:true}).waitFor({state:'detached'});
    assert.equal(await page.locator('.main-container').evaluate(element=>element.inert),false);
  }
  assert.equal(await page.evaluate(()=>window.requests.some(call=>call.method&&call.method!=='GET')),false);
  assert.deepEqual(errors,[]);
});
