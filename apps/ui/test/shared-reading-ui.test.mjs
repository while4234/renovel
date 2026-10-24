import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || 'playwright')); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }
const root = fileURLToPath(new URL('../../..', import.meta.url));
const read = path => readFile(new URL(path, import.meta.url), 'utf8');
const skinHarness = await build({absWorkingDir:root,stdin:{resolveDir:root,loader:'ts',contents:`
import {applySelection} from './packages/skin/src/apply';
import {createBuiltinSkin} from './packages/skin/src/model';
import {LEGACY_THEME_CSS} from './packages/skin/src/legacy-theme';
window.readingSkinCSS=LEGACY_THEME_CSS;
window.setReadingTheme=mode=>applySelection(document,{mode,schemaVersion:1,updatedAt:1,customSkinId:mode==='custom'?'test':null},mode==='custom'?{...createBuiltinSkin('dark'),id:'test'}:null);
`},bundle:true,write:false,format:'iife',platform:'browser'});

async function render(t) {
  const browser = await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page = await browser.newPage({viewport:{width:1280,height:800}}); page.setDefaultTimeout(6000);
  const errors=[];page.on('pageerror',error=>errors.push(error.message));
  t.after(()=>assert.deepEqual(errors,[]));
  await page.setContent('<!doctype html><html><body style="margin:0"><div id="merge-app"></div><div class="compare-dialog" data-v-c82f16c7><div class="arco-modal-wrapper"><div class="arco-modal"><div class="arco-modal-header">办公室章节 · 内容对比</div><div class="arco-modal-body"><div id="compare-app"></div></div></div></div></div></body></html>');
  await page.addScriptTag({content:skinHarness.outputFiles[0].text});
  await page.evaluate(()=>window.setReadingTheme('light'));
  // The runtime's shared reading style is installed before retained and lazy-loaded CSS.
  await page.addStyleTag({content:await page.evaluate(()=>window.readingSkinCSS)});
  await page.addStyleTag({content:await read('../../../packages/skin/src/reading.css')});
  for (const file of ['assets/index-tAdUFASl.css','mobile.css','assets/Progress-BU3DqSiX.css']) {
    await page.addStyleTag({content:await read('../public/workbench/'+file)});
  }
  await page.addStyleTag({content:'* { transition:none !important; animation:none !important; } #merge-app { height:100vh; } @media(min-width:901px){.compare-dialog{position:fixed;inset:0}.compare-dialog .arco-modal-wrapper{display:flex;justify-content:center;align-items:center;height:100%}.compare-dialog .arco-modal{width:95vw;position:static;top:auto}.compare-dialog .arco-modal-body{padding:0}}'});
  const runtime=await read('../public/workbench/assets/index-BgQ00rP4.js');
  const mount=runtime.indexOf('const Gr=pp(XT)'); assert.ok(mount>0);
  await page.addScriptTag({type:'module',content:runtime.slice(0,mount)+'\nwindow.ReadingTestVue={createApp:pp,ie:Y,S:v,w:A,e:Q,ne:Ee,de:xt,p:$,te:I,U:le,ee:ie,A:ll,O:xe,le:sh,K:D,q:Be,Se:ot,D:d,Q:ee,Nt:tn,X:he,re:qe};'});
  await page.waitForFunction(()=>Boolean(window.ReadingTestVue));
  const progress=await read('../public/workbench/assets/Progress-DLX7DR-T.js');
  const compareStart=progress.indexOf('ma={class:"chapter-compare"}'),compareEnd=progress.indexOf('Pa=le(Na',compareStart);
  const diffStart=progress.indexOf('var dt={exports:{}};'),diffEnd=progress.indexOf('var pa=dt.exports',diffStart);
  const mergeStart=progress.indexOf('gn={class:"stage-container"}'),mergeEnd=progress.indexOf('Mn=le(Rn',mergeStart);
  assert.ok(compareStart>0&&compareEnd>compareStart&&diffStart>0&&diffEnd>diffStart&&mergeEnd>mergeStart);
  await page.addScriptTag({content:`(()=>{
    const {createApp,ie,S,w,e,ne,de,p,te,U,ee,A,O,le,K,q,Se,D,Q,Nt,X,re}=window.ReadingTestVue;
    const ge=value=>value.length,k={MERGE_BOOK:5,COMPLETED:6},Y={COMPLETED:'completed'},x={COMPLETED:'completed'},ss={render:()=>e('span')};
    const _e=()=>({currentProject:{id:'qa',status:'pending'},currentChapters:[]}),ke=()=>({initEventListeners(){},fetchStatus(){}});
    const z={success(){},error:message=>{throw Error(message)}};
    const text='办公室中，两位成年同事在桌边查看案卷。\\n窗边透入柔和日光，资料按顺序放在桌面上。';
    const rewritten='办公室中，两位成年同事在桌边整理案卷。\\n窗边透入柔和日光，资料按顺序放在桌面上。';
    window.readingCalls=[];
    const Z=async(command,args)=>{window.readingCalls.push({command,args});return command==='get_chapter_reader_content'?{success:true,data:{content:rewritten,source:'original',wordCount:rewritten.length,illustratedHtml:'<p>办公室中，两位成年同事在桌边整理案卷。</p><p>窗边透入柔和日光，资料按顺序放在桌面上。</p>'}}:{success:true}};
    ${progress.slice(diffStart,diffEnd)}
    const _a=dt.exports;
    const ${progress.slice(compareStart,compareEnd).replace(/,$/,';')}
    const Compare=le(Na,[['__scopeId','data-v-8638be5a']]);
    const ${progress.slice(mergeStart,mergeEnd).replace(/,$/,';')}
    const app=createApp({setup:()=>()=>D(Compare,{originalContent:text,rewrittenContent:rewritten,chapterId:'chapter-1',onSaved:value=>{window.savedReadingText=value}})});
    app.component('a-tooltip',{props:['content'],setup:(props,{slots})=>()=>e('span',{'data-tooltip':props.content},slots.default?.())});
    app.component('a-button',{setup:(_,{slots,attrs})=>()=>e('button',attrs,slots.default?.())});
    app.mount('#compare-app');
    const merge=createApp({setup:()=>()=>D(Rn,{projectId:'qa',selectedChapter:{id:'chapter-1',title:'办公室章节'}})});
    merge.component('a-skeleton',{render:()=>e('div',{},'加载中')});merge.component('a-empty',{render:()=>e('div',{},'暂无正文')});merge.mount('#merge-app');
  })()`});
  await page.locator('.renovel-illustrated-reader > p').first().waitFor();
  await page.locator('.rewritten-panel .compare-paragraph').first().waitFor();
  return page;
}

test('comparison and merged prose share typography, paragraph spacing and gutters across themes and viewports',{skip:!chromium},async t=>{
  const page=await render(t);
  for (const theme of ['light','dark','custom']) {
    await page.evaluate(theme=>window.setReadingTheme(theme),theme);
    for (const [width,height] of [[320,740],[390,844],[402,874],[440,956],[844,390],[1280,800],[1920,1080]]) {
      await page.setViewportSize({width,height});
      const measured=await page.evaluate(()=>{
        const css=selector=>{const element=document.querySelector(selector),s=getComputedStyle(element);return {font:s.fontFamily,size:s.fontSize,line:s.lineHeight,color:s.color,letter:s.letterSpacing,word:s.wordSpacing,gap:s.marginBottom,left:s.paddingLeft,right:s.paddingRight,top:s.paddingTop,bottom:s.paddingBottom,width:element.getBoundingClientRect().width,shadow:s.boxShadow}};
        return {merge:css('.prose-content'),compare:css('.rewritten-panel .text-layer'),mergeParagraph:css('.renovel-illustrated-reader > p'),compareParagraph:css('.rewritten-panel .compare-paragraph'),mergeGutter:css('.stage-content-inner'),panel:css('.rewritten-panel'),container:css('.compare-container'),bodyWidth:document.documentElement.clientWidth,scrollWidth:document.documentElement.scrollWidth};
      });
      for (const property of ['font','size','line','color','letter','word']) assert.equal(measured.compare[property],measured.merge[property],`${theme}/${width}: ${property}`);
      for (const property of ['font','size','line','color','gap']) assert.equal(measured.compareParagraph[property],measured.mergeParagraph[property],`${theme}/${width}: paragraph ${property}`);
      for (const property of ['left','right','top','bottom']) assert.equal(measured.compare[property],measured.mergeGutter[property],`${theme}/${width}: gutter ${property}`);
      assert.equal(measured.panel.shadow,'none',`${theme}/${width}: no nested panel shadow`);
      assert.equal(measured.container.left,'0px');assert.equal(measured.container.right,'0px');
      assert.ok(measured.scrollWidth<=measured.bodyWidth,`${theme}/${width}: no horizontal overflow`);
      if(width<=900)assert.ok(measured.compare.width>=width-1,`${theme}/${width}: comparison fills available width ${JSON.stringify(measured)}`);
    }
  }
});

test('the actual comparison component retains diff, edit and save behavior with shared reading styles',{skip:!chromium},async t=>{
  const page=await render(t);
  for(const width of [1280,390]) {
    await page.setViewportSize({width,height:800});
    await page.locator('[data-tooltip="编辑模式"] .toggle-item').click();
    const edit=page.locator('.rewritten-panel .text-layer.editable'); await edit.waitFor();
    await edit.fill('办公室中，两位成年同事整理资料并完成记录。\n自然窗光照在桌面。');
    await page.getByRole('button',{name:'保存修改',exact:true}).click();
    await page.waitForFunction(()=>window.savedReadingText?.includes('完成记录'));
    await page.locator('[data-tooltip="对比视图"] .toggle-item').click();
    assert.equal(await page.locator('.text-layer.editable').count(),0);
    assert.ok(await page.locator('.rewritten-panel .diff-ins').count()>0);
  }
  const writes=await page.evaluate(()=>window.readingCalls.filter(call=>call.command==='save_rewritten_content'));
  assert.equal(writes.length,2);
  assert.ok(writes.every(call=>call.args.id==='chapter-1'&&call.args.data.content.includes('完成记录')));
});
