import assert from "node:assert/strict";
import {readFile} from "node:fs/promises";
import {createRequire} from "node:module";
import test from "node:test";
import {build} from "esbuild";

const require=createRequire(import.meta.url);
let chromium;
try { ({chromium}=require(process.env.RENOVEL_PLAYWRIGHT_MODULE||"playwright")); }
catch(error) { if(process.env.RENOVEL_PLAYWRIGHT_MODULE)throw error; }

test('merge statistics distinguish loading and failure from zero without blocking original export', {skip:!chromium}, async t => {
  const runtime = await readFile(new URL('../public/workbench/assets/index-BgQ00rP4.js',import.meta.url),'utf8');
  const progress = await readFile(new URL('../public/workbench/assets/Progress-DLX7DR-T.js',import.meta.url),'utf8');
  const browser = await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page = await browser.newPage({viewport:{width:390,height:844}});
  page.setDefaultTimeout(6000);
  const errors=[];page.on('pageerror',e=>errors.push(e.stack));
  t.after(()=>{ if(errors.length)t.diagnostic(JSON.stringify(errors)); });
  await page.setContent('<div id="app"></div>');
  const exports = runtime.match(/export\{([^}]+)\};?\s*$/)[1].split(',').map(item=>{const [local,name=local]=item.trim().split(/\s+as\s+/);return [name,local];});
  await page.addScriptTag({type:'module',content:runtime.slice(0,runtime.indexOf('const Gr=pp(XT)'))+`\nwindow.MergeVue={createApp:pp,${exports.map(([name,local])=>`${JSON.stringify(name)}:${local}`).join(',')}};`});
  await page.waitForFunction(()=>!!window.MergeVue);
  const bindings = progress.match(/import\{([^}]+)\}from"\.\/index-BgQ00rP4\.js";/)[1].split(',').map(item=>{const [name,local=name]=item.trim().split(/\s+as\s+/);return ["z","Z","_e","Y","k","et","is","os","qt","Jt","Kt"].includes(local)?"":`const ${local}=window.MergeVue[${JSON.stringify(name)}];`;}).join('');
  const start=progress.indexOf('ti={class:"stage-panel"}'),end=progress.indexOf('ki=le($i',start);
  assert.ok(start>0&&end>start);
  await page.addScriptTag({content:`(()=>{
    ${bindings}
    const _e=()=>({currentProject:{id:'qa',status:'pending'},currentChapters:[{id:'one'}]});
    const Y={COMPLETED:'completed'},k={COMPLETED:6};
    const icon={render:()=>e('span')},et=icon,is=icon,os=icon,qt=icon,Jt=icon,Kt=icon;
    const z={error:()=>{},warning:()=>{}};
    window.exports=[];
    const Z=(command,args)=>command==='get_export_statistics'?new Promise(resolve=>{window.finishStats=resolve;}):(window.exports.push(args.format),Promise.resolve({success:true,data:'saved'}));
    const ${progress.slice(start,end).replace(/,$/,';')}
    window.MergeVue.createApp($i).mount('#app');
  })()`});
  await page.getByText('正在计算导出统计…',{exact:true}).waitFor();
  assert.equal(await page.locator('.word-growth').isVisible(),false);
  await page.getByRole('button',{name:'导出纯文字 TXT',exact:true}).click();
  assert.deepEqual(await page.evaluate(()=>window.exports),['txt']);
  await page.evaluate(()=>window.finishStats({success:false,error:{message:'连接中断'}}));
  await page.getByText('连接中断',{exact:true}).waitFor();
  assert.equal(await page.locator('.word-growth').isVisible(),false);
  await page.getByRole('button',{name:'导出图文 EPUB',exact:true}).click();
  await page.getByRole('button',{name:'重试统计',exact:true}).click();
  await page.evaluate(()=>window.finishStats({success:true,data:{rewritten:0,original:457,total:457,originalCount:1457514,outputCount:1457514}}));
  await page.getByText('原文 457',{exact:true}).waitFor();
  assert.deepEqual(await page.locator('.growth-details .detail-value').allTextContents(),['145.8万','145.8万']);
  assert.deepEqual(await page.evaluate(()=>window.exports),['txt','epub']);
  assert.deepEqual(errors,[]);
});

test("title-only annotations settle after their own DOM mutations and survive unrelated updates", {skip:!chromium}, async t => {
  const source = await readFile(new URL('../public/workbench/bridge.js', import.meta.url), 'utf8');
  const browser = await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(() => browser.close());
  const page = await browser.newPage({viewport:{width:390,height:844}});
  const errors = [];
  page.on('pageerror', error => errors.push(error.message));
  await page.setContent(`<nav class="chapter-navigation"><div class="chapter-title">其他章节</div></nav>
    <main class="stage-main-view"><h2 class="chapter-title">第一章 地图</h2><div><div class="prose-content"><p>整理地图。</p></div></div></main>`);
  // Exercise the production observer, scheduler, selection and async renderer
  // together. Requests resolve later so a repeated cleanup is visibly observable.
  const start = source.indexOf('function installSceneAnnotationStyles()');
  const end = source.lastIndexOf('})();');
  assert.ok(start > 0 && end > start);
  await page.addScriptTag({content:`(() => {
    const location = {hash:'#/progress/test-project'}, roleText = element => element?.textContent || '';
    window.annotationRequests = [];
    const bridge = () => ({invoke:async (command,args) => {
      window.annotationRequests.push({command,args});
      await new Promise(resolve => setTimeout(resolve,40));
      return {success:true,data:command==='get_project'?{chapters:[
        {id:'chapter-a',title:'第一章 地图',rewriteReason:{markers:[{categoryName:'地图',source:{startQuote:'整理地图。'}}]}},
        {id:'chapter-b',title:'第二章 等候',rewriteReason:{markers:[{categoryName:'等候',source:{startQuote:'门外等候。'}}]}}
      ]}:{content:args.id==='chapter-b'?'门外等候。':'整理地图。'}};
    }});
    ${source.slice(start,end)}
  })();`});
  await page.locator('.renovel-scene-annotations').waitFor();
  await page.evaluate(() => {
    window.retainedPanel = document.querySelector('.renovel-scene-annotations');
    window.panelRemovals = 0;
    const observer = new MutationObserver(records => {
      for (const record of records) for (const node of record.removedNodes) {
        if (node === window.retainedPanel) window.panelRemovals += 1;
      }
    });
    observer.observe(document.querySelector('.stage-main-view'), {childList:true,subtree:true});
  });
  for (let pass = 0; pass < 4; pass += 1) {
    await page.evaluate(() => document.body.append(document.createElement('span')));
    await page.waitForTimeout(300);
  }
  assert.deepEqual(await page.evaluate(() => ({
    retained:document.querySelector('.renovel-scene-annotations')===window.retainedPanel,
    removals:window.panelRemovals,
    calls:window.annotationRequests.map(request=>request.command),
  })), {retained:true,removals:0,calls:['get_project','get_chapter_original_content']});
  await page.evaluate(() => {
    document.querySelector('.stage-main-view .chapter-title').textContent = '第二章 等候';
    document.querySelector('.prose-content').innerHTML = '<p>门外等候。</p>';
  });
  await page.waitForFunction(() => document.querySelector('.renovel-scene-annotation-tag')?.textContent === '等候');
  assert.equal(await page.locator('.renovel-scene-annotation-text').innerText(), '门外等候。');
  assert.equal(await page.locator('.renovel-scene-annotations').count(), 1);
  assert.deepEqual(errors, []);
});

test("legacy merge renderer mounts text and illustrations after async loading and chapter changes",{skip:!chromium},async t=>{
  const runtime=await readFile(new URL('../public/workbench/assets/index-BgQ00rP4.js',import.meta.url),'utf8');
  const mount=runtime.indexOf('const Gr=pp(XT)');
  assert.ok(mount>0);
  const browser=await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page=await browser.newPage();
  const errors=[];page.on('pageerror',e=>errors.push(e.message));
  await page.setContent('<!doctype html><html><body><div id="app"></div></body></html>');
  // Reuse the bundled Vue runtime, without booting the application or its native bridge.
  await page.addScriptTag({type:'module',content:runtime.slice(0,mount)+'\nwindow.MergeTestVue={createApp:pp,ie:Y,S:v,w:A,e:Q,ne:Ee,de:xt,p:$,te:I,U:le,ee:ie,A:ll,O:xe,le:sh,K:D,q:Be,Se:ot,D:d,Q:ee,Nt:tn};'});
  await page.waitForFunction(()=>Boolean(window.MergeTestVue));
  const progress=await readFile(new URL('../public/workbench/assets/Progress-DLX7DR-T.js',import.meta.url),'utf8');
  const start=progress.indexOf('gn={class:"stage-container"}');
  const end=progress.indexOf('Mn=le(Rn',start);
  assert.ok(start>0&&end>start);
  const component='const '+progress.slice(start,end).replace(/,$/,';');
  await page.addScriptTag({content:`(()=>{
    const {createApp,ie,S,w,e,ne,de,p,te,U,ee,A,O,le,K,q,Se,D,Q,Nt}=window.MergeTestVue;
    const _e=()=>({currentProject:{id:'qa',status:'pending'},currentChapters:[]});
    const ke=()=>({initEventListeners(){},fetchStatus(){}});
    const ge=value=>value.length,k={MERGE_BOOK:5,COMPLETED:6},Y={COMPLETED:'completed'},x={COMPLETED:'completed'},ss={render:()=>e('span')};
    const z={error:message=>{throw Error(message)}};
    const Z=async(command,args)=>new Promise(resolve=>{window[command==='get_chapter_reader_illustrations'?'resolveImages':'resolveReader']=()=>resolve({success:true,data:{content:'正文 '+args.id,illustratedHtml:args.id==='chapter-2'?'<p>前文</p><figure class="renovel-inline-illustration"><img alt="插图" src="data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=" /></figure><p>后文</p>':'',source:'original',wordCount:12}})});
    ${component}
    const chapter=K({id:'chapter-2',title:'第三章'});window.selectChapter=id=>{chapter.value={id,title:id}};
    const app=createApp({setup:()=>()=>D(Rn,{projectId:'qa',selectedChapter:chapter.value})});
    app.component('a-skeleton',{render:()=>e('div',{class:'test-loading'},'加载中')});
    app.component('a-empty',{render:()=>e('div',{class:'test-empty'},'暂无正文')});
    app.mount('#app');
  })()`});
  await page.waitForFunction(()=>Boolean(window.resolveReader));
  await page.evaluate(()=>window.resolveReader());
  await page.getByText('正文 chapter-2',{exact:true}).waitFor();
  assert.equal(await page.locator('.renovel-inline-illustration img').count(),0,'text must appear before delayed illustrations');
  await page.evaluate(()=>window.resolveImages());
  await page.locator('.renovel-inline-illustration img').waitFor();
  assert.equal(await page.locator('.prose-content').innerText(),'前文\n\n后文');
  await page.evaluate(()=>window.selectChapter('chapter-1'));
  await page.waitForFunction(()=>document.querySelector('.chapter-title')?.textContent==='chapter-1');
  await page.evaluate(()=>window.resolveReader());
  await page.getByText('正文 chapter-1',{exact:true}).waitFor();
  assert.equal(await page.locator('.renovel-inline-illustration img').count(),0);
  await page.evaluate(()=>window.selectChapter('chapter-2'));
  await page.waitForFunction(()=>document.querySelector('.chapter-title')?.textContent==='chapter-2');
  await page.evaluate(()=>window.resolveReader());
  await page.getByText('正文 chapter-2',{exact:true}).waitFor();
  assert.equal(await page.locator('.renovel-inline-illustration img').count(),0,'text must appear before delayed illustrations');
  await page.evaluate(()=>window.resolveImages());
  await page.locator('.renovel-inline-illustration img').waitFor();
  assert.deepEqual(errors,[]);
});

test("legacy chapter navigation fallback keeps illustration order and replaces prior content", {skip:!chromium}, async t => {
  const bridge = await readFile(new URL('../public/workbench/bridge.js', import.meta.url), 'utf8');
  const start = bridge.indexOf('function currentProjectId(');
  const end = bridge.indexOf('function mergeReaderLoadChapter(', start);
  assert.ok(start > 0 && end > start);
  const browser = await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page = await browser.newPage();
  await page.setContent('<div class="stage-main-view"><h2 class="chapter-title"></h2><span class="source-tag"></span><div class="stage-content-scroll" style="height:100px;overflow:auto"><div class="prose-content" style="min-height:1200px">旧章</div></div></div>');
  await page.addScriptTag({content:`
    const parentWindow=window,roleText=element=>element?.textContent||'',syncMergeReader=()=>{};
    // Load the production reader state and helpers as one unit, including
    // chapter order and saved-progress handling used by the fallback renderer.
    ${bridge.slice(start,end)}
    window.renderFallback=mergeReaderRenderContent;
  `});
  await page.evaluate(()=>window.renderFallback({content:'纯文本后备',illustratedHtml:'<p>前文</p><figure><img alt="插图" /></figure><p>后文</p>',unresolvedPlacementIds:['stale'],source:'original'},{id:'chapter-2',title:'第三章'}));
  assert.deepEqual(await page.locator('.renovel-illustrated-reader > *').evaluateAll(nodes=>nodes.map(node=>node.tagName)),['P','FIGURE','P']);
  assert.equal(await page.locator('.renovel-illustration-warning').count(),1);
  assert.equal(await page.locator('.chapter-title').innerText(),'第三章');
  await page.evaluate(()=>window.renderFallback({content:'新章正文',source:'rewrite'},{id:'chapter-3',title:'第四章'}));
  assert.equal(await page.locator('.prose-content').innerText(),'新章正文');
  assert.equal(await page.locator('figure,.renovel-illustration-warning').count(),0);
  assert.equal(await page.locator('.source-tag').innerText(),'AI改写');
  assert.equal(await page.locator('.stage-main-view').getAttribute('data-renovel-reader-chapter-id'),'chapter-3');

  // A background rewrite completion can cause the same selected chapter to
  // be rendered again. The reader must keep the user's position in that
  // chapter instead of applying the chapter-change reset.
  await page.evaluate(() => {
    const scroll = document.querySelector('.stage-content-scroll');
    scroll.scrollTop = 180;
    window.savedReaderScroll = scroll.scrollTop;
  });
  await page.evaluate(() => window.renderFallback({ content: '同章刷新后的正文', source: 'rewrite' }, { id: 'chapter-3', title: '第四章' }));
  await page.waitForFunction(() => document.querySelector('.stage-content-scroll')?.scrollTop === window.savedReaderScroll);
  assert.equal(await page.locator('.stage-content-scroll').evaluate(element => element.scrollTop), await page.evaluate(() => window.savedReaderScroll));
});

test("merged reader removes only a confirmed placement, retries failure, and prevents duplicate deletion", {skip:!chromium}, async t => {
  const compiled = await build({entryPoints:[new URL('../src/illustration-reader.ts',import.meta.url).pathname.replace(/^\/(\w:)/,'$1')],bundle:true,write:false,format:'esm',platform:'node'});
  const {illustrationReaderHtml} = await import(`data:text/javascript;base64,${Buffer.from(compiled.outputFiles[0].text).toString('base64')}`);
  const projectId='11111111-1111-4111-8111-111111111111', placementId='22222222-2222-4222-8222-222222222222';
  const html=await illustrationReaderHtml([{type:'text',text:'前文不变'}, {type:'image',asset:{id:'retained-asset'},placementId}, {type:'text',text:'后文不变'}],async()=> 'blob:local/retained-asset',projectId);
  const browser=await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page=await browser.newPage();
  await page.setContent(`<div class="renovel-illustrated-reader">${html}</div>`);
  await page.addScriptTag({content:`window.requests=[];window.changes=[];window.__TAURI_INTERNALS__={invoke:(command,args)=>{window.requests.push({command,...args});return new Promise(resolve=>{window.finishDelete=resolve;});}};window.addEventListener('renovel:illustrations:changed',e=>window.changes.push(e.detail));`});
  await page.addScriptTag({content:await readFile(new URL('../public/workbench/illustration-hooks.js',import.meta.url),'utf8')});
  await page.getByRole('button',{name:'移除插图',exact:true}).click();
  await page.getByRole('button',{name:'取消',exact:true}).click();
  assert.equal(await page.evaluate(()=>window.requests.length),0);
  await page.getByRole('button',{name:'移除插图',exact:true}).click();
  await page.getByRole('button',{name:'确认移除',exact:true}).click();
  await page.evaluate(()=>document.querySelector('[data-illustration-remove="confirm"]').dispatchEvent(new MouseEvent('click',{bubbles:true})));
  assert.equal(await page.evaluate(()=>window.requests.length),1);
  await page.evaluate(()=>window.finishDelete({success:false,error:{message:'临时失败'}}));
  await page.getByRole('status').filter({hasText:'临时失败'}).waitFor();
  assert.equal(await page.locator('figure').count(),1);
  assert.deepEqual(await page.locator('.paragraph').allTextContents(),['前文不变','后文不变']);
  await page.getByRole('button',{name:'确认移除',exact:true}).click();
  await page.evaluate(()=>window.finishDelete({success:true,data:{deleted:true}}));
  await page.waitForFunction(()=>!document.querySelector('figure'));
  const actual=await page.evaluate(()=>({requests:window.requests,changes:window.changes}));
  assert.equal(actual.requests.length,2);
  assert.ok(actual.requests.every(r=>r.command==='illustration_request' && r.method==='DELETE' && r.path===`/api/projects/${projectId}/illustrations/placements/${placementId}`));
  assert.deepEqual(actual.changes,[{projectId,kind:'placement'}]);
  assert.deepEqual(await page.locator('.paragraph').allTextContents(),['前文不变','后文不变']);
});

test("legacy merged reader prefers the authenticated parent bridge", {skip:!chromium}, async t => {
  const compiled = await build({entryPoints:[new URL('../src/illustration-reader.ts',import.meta.url).pathname.replace(/^\/(\w:)/,'$1')],bundle:true,write:false,format:'esm',platform:'node'});
  const {illustrationReaderHtml} = await import(`data:text/javascript;base64,${Buffer.from(compiled.outputFiles[0].text).toString('base64')}`);
  const projectId='33333333-3333-4333-8333-333333333333', placementId='44444444-4444-4444-8444-444444444444';
  const html=await illustrationReaderHtml([{type:'text',text:'前文'}, {type:'image',asset:{id:'parent-asset'},placementId}, {type:'text',text:'后文'}],async()=> 'blob:local/parent-asset',projectId);
  const browser=await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page=await browser.newPage();
  await page.setContent(`<div class="renovel-illustrated-reader">${html}</div>`);
  await page.addScriptTag({content:`window.requests=[];window.__TAURI_INTERNALS__={invoke:()=>new Promise(()=>{})};window.__RENOVEL_WORKBENCH__={invoke:(command,args)=>{window.requests.push({command,...args});return Promise.resolve({success:true,data:{deleted:true}});}};`});
  await page.addScriptTag({content:await readFile(new URL('../public/workbench/illustration-hooks.js',import.meta.url),'utf8')});
  await page.getByRole('button',{name:'移除插图',exact:true}).click();
  await page.getByRole('button',{name:'确认移除',exact:true}).click();
  await page.waitForFunction(()=>!document.querySelector('figure'));
  assert.deepEqual(await page.evaluate(()=>window.requests),[{
    command:'illustration_request',
    method:'DELETE',
    path:`/api/projects/${projectId}/illustrations/placements/${placementId}`,
  }]);
});
