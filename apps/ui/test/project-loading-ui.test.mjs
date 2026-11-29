import assert from 'node:assert/strict';
import { readFile, mkdir } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';
import { patchLegacyProjectStoreSource, patchLegacyProjectListSource, patchLegacyWizardSource } from '../../../scripts/patch-legacy-project-loading.mjs';

const root = fileURLToPath(new URL('../../..', import.meta.url));
const read = relative => readFile(new URL(relative, import.meta.url), 'utf8');
const assets = '../public/workbench/assets/';
const [runtime, storeSource, listSource, wizardSource, overlayCss] = await Promise.all([
  read(assets + 'index-BgQ00rP4.js'),
  read(assets + 'project-CxYZdS6r.js'),
  read(assets + 'ProjectList-R3GfWTol.js'),
  read(assets + 'Wizard-DMWAeO_F.js'),
  read('../../../packages/skin/src/project-overlays.css'),
]);

test('project loading patches are idempotent and reject changed bundle anchors', () => {
  for (const [patch, source] of [[patchLegacyProjectStoreSource, storeSource], [patchLegacyProjectListSource, listSource], [patchLegacyWizardSource, wizardSource]]) {
    const patched = patch(source);
    assert.equal(patch(patched), patched);
    assert.throws(() => patch('unexpected bundle'), /anchor/);
    assert.throws(() => patch(source + source), /anchor/);
  }
});

test('the wizard store acknowledges the committed project without parsing or reloading the workspace', async () => {
  const from = storeSource.indexOf('async createProject(r){');
  const actionSource = storeSource.slice(from, storeSource.indexOf(',async parseProjectBook(r){', from));
  const calls = [];
  const action = new Function('o', 'a', 'return ({' + actionSource + '}).createProject;')(async (command, args) => {
    calls.push(command);
    assert.equal(args.data.exportFormat, 'epub');
    return { success: true, data: { id: 'new-project' } };
  }, value => value);
  const store = {
    loading: false,
    catalogueRevision: 0,
    projects: [{ id: 'running-project', status: 'running' }, { id: 'new-project' }],
    parseProjectBook() { assert.fail('a committed source and split must not be parsed again'); },
  };
  assert.equal((await action.call(store, { exportFormat: 'epub' })).id, 'new-project');
  assert.deepEqual(calls, ['create_project']);
  assert.deepEqual(store.projects.map(project => project.id), ['running-project', 'new-project']);
  assert.equal(store.catalogueRevision, 1);
  assert.equal(store.loading, false);
});

function deletionMethod(source) {
  const start = source.indexOf('async deleteProject(r){');
  const end = source.indexOf(',clearError()', start);
  assert.ok(start > 0 && end > start);
  return source.slice(start, end);
}

test('the retained delete action isolates the pending project and preserves projects on rejected or failed requests', async () => {
  for (const outcome of ['success', 'denied', 'transport-error']) {
    let settle;
    const pending = new Promise((resolve, reject) => { settle = outcome === 'transport-error' ? reject : resolve; });
    const action = new Function('o', 'l', '__vite__mapDeps', `return ({${deletionMethod(storeSource)}}).deleteProject;`)(
      async command => { assert.equal(command, 'delete_project'); return pending; },
      async () => ({ usePipelineStore: () => ({ clearProjectState() {} }) }),
      value => value,
    );
    const store = { loading: false, deletingProjects: {}, catalogueRevision: 0, error: null, projects: [{ id: 'qa' }], currentProject: { id: 'qa' }, currentChapters: [{ id: 'one' }] };
    const result = action.call(store, 'qa');
    assert.equal(store.loading, false);
    assert.equal(store.deletingProjects.qa, true);
    assert.equal(await action.call(store, 'qa'), false);
    settle(outcome === 'success' ? { success: true } : outcome === 'denied' ? { success: false, error: { message: '仍有进行中的图片任务' } } : new Error('连接中断'));
    assert.equal(await result, outcome === 'success');
    assert.equal(store.loading, false);
    assert.equal(store.deletingProjects.qa, undefined);
    assert.equal(store.projects.length, outcome === 'success' ? 0 : 1);
    assert.equal(store.currentChapters.length, outcome === 'success' ? 0 : 1);
    if (outcome !== 'success') assert.match(store.error, /图片任务|连接中断/);
  }
});

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || 'playwright')); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }

const exported = new Map(runtime.match(/export\{([^}]+)\};?\s*$/)[1].split(',').map(item => {
  const [local, name = local] = item.trim().split(/\s+as\s+/);
  return [name, local];
}));
function runtimeBindings(source, overrides = []) {
  return source.match(/^import\{([^}]+)\}from"\.\/index-BgQ00rP4\.js";/)[1].split(',').map(item => {
    const [name, local = name] = item.trim().split(/\s+as\s+/);
    return overrides.includes(local) ? '' : `const ${local}=window.ProjectLoadingVue[${JSON.stringify(name)}];`;
  }).join('');
}
const skinHarness = await build({ absWorkingDir: root, stdin: { resolveDir: root, loader: 'ts', contents: `
import {applySelection} from './packages/skin/src/apply';
import {createBuiltinSkin} from './packages/skin/src/model';
import {LEGACY_THEME_CSS} from './packages/skin/src/legacy-theme';
import {installSkinStyles} from './packages/skin/src/runtime';
window.projectSkinCSS=LEGACY_THEME_CSS;
installSkinStyles(document,true);
window.setProjectTheme=mode=>{applySelection(document,{mode,schemaVersion:1,updatedAt:1,customSkinId:mode==='custom'?'fixture':null},mode==='custom'?{...createBuiltinSkin('dark'),id:'fixture'}:null);document.documentElement.style.setProperty('--renovel-skin-image','linear-gradient(125deg, #5b83a8, #bc9967 50%, #487a76)');};
` }, bundle: true, write: false, format: 'iife', platform: 'browser' });

async function pageFor(t) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  page.setDefaultTimeout(6000);
  const errors = []; page.on('pageerror', error => errors.push(error.message));
  page.on('console', message => { if (message.type() === 'error') errors.push(message.text()); });
  t.after(() => assert.deepEqual(errors, []));
  await page.route('**/*', route => route.abort());
  await page.setContent('<!doctype html><html><body style="margin:0"><div id="project-app"></div></body></html>');
  const mount = runtime.indexOf('const Gr=pp(XT)'); assert.ok(mount > 0);
  await page.addScriptTag({ type: 'module', content: runtime.slice(0, mount) + `\nwindow.ProjectLoadingVue={createApp:pp,Spin:Bc,${[...exported].map(([name, local]) => `${JSON.stringify(name)}:${local}`).join(',')}};` });
  await page.waitForFunction(() => Boolean(window.ProjectLoadingVue));
  await page.addScriptTag({ content: skinHarness.outputFiles[0].text });
  await page.evaluate(() => window.setProjectTheme('custom'));
  await page.addStyleTag({ content: await page.evaluate(() => window.projectSkinCSS) });
  // Shared overrides load first; later lazy CSS must not restore hard-coded masks.
  await page.addStyleTag({ content: overlayCss });
  for (const file of ['index-tAdUFASl.css', 'ProjectList-BDCRcxrS.css', 'Wizard-DA7O3k4k.css', 'Progress-BU3DqSiX.css']) {
    await page.addStyleTag({ content: (await read(assets + file)).replace(/@import[^;]*;/g, '') });
  }
  await page.addStyleTag({ content: await read('../public/workbench/mobile.css') });
  await page.addStyleTag({ content: 'body{background:linear-gradient(125deg,#597892,#ad986f)} *{animation:none!important;transition:none!important} .test-project-shell{padding:24px;min-height:70vh;display:grid;grid-template-columns:260px 1fr;gap:20px}.test-project-shell>.arco-spin{min-height:60vh}.test-project-shell .side{height:auto}' });
  return page;
}

async function mountWizard(page) {
  const start = wizardSource.indexOf('ba={class:"wizard-page"}'), end = wizardSource.indexOf('Xa=X(Na', start);
  assert.ok(start > 0 && end > start);
  await page.addScriptTag({ content: `(()=>{
    ${runtimeBindings(wizardSource, ['bt', 'A'])}
    const V=window.ProjectLoadingVue,bt=()=>({push:path=>window.projectNavigation.push(path)});
    window.projectNavigation=[];window.projectMessages=[];window.projectCreateCalls=0;
    const A={success:message=>window.projectMessages.push({kind:'success',message}),error:message=>window.projectMessages.push({kind:'error',message})};
    const kt=()=>({createProject:()=>{window.projectCreateCalls++;return new Promise((resolve,reject)=>{window.settleCreation=success=>success?resolve({id:'created-qa'}):reject(Error('创建请求失败'));});}});
    const G=()=>({execute:async()=>true});
    const icon={render:()=>t('span',{'aria-hidden':'true'})},Zt=icon,Wt=icon,Yt=icon,Kt=icon,xt=icon;
    const step={props:['formData'],setup:props=>{props.formData.modelId='qa-text-model';return()=>t('section',{class:'step-content'},[t('div',{class:'content-header'},[t('h1',{class:'step-title'},'确认项目配置')]),t('div',{class:'content-body'},[t('div',{class:'panel-card'},'用于隔离 UI 验证的安全项目资料')])]);}};
    const gt=step,ga=step,ss=step,Gs=step,co=step,Ro=step;
    const ${wizardSource.slice(start, end).replace(/,$/, ';')}
    V.createApp(X(Na,[['__scopeId','data-v-ccc60cc9']])).mount('#project-app');
  })()` });
  for (let i = 0; i < 4; i++) await page.getByRole('button', { name: '下一步', exact: true }).click();
}

async function mountProjectList(page) {
  const body = listSource.slice(listSource.indexOf('const yt=')).replace(/export\{Pe as default\};?\s*$/, '');
  await page.addScriptTag({ content: `(()=>{
    ${runtimeBindings(listSource, ['ut'])}
    const Vue=window.ProjectLoadingVue,ut=()=>({push(){}}),icon={render:()=>s('span',{'aria-hidden':'true'})};
    const n={PENDING:'pending',RUNNING:'running',COMPLETED:'completed',ERROR:'error'},L={COMPLETED:0,MERGE_BOOK:5},pt=icon,kt=icon,W=icon,bt=icon,Nt=icon,K=icon;
    window.projectDeleteCalls=0;
    const o=async()=>{window.projectDeleteCalls++;return new Promise((resolve,reject)=>{window.settleDeletion=outcome=>outcome==='success'?resolve({success:true}):outcome==='denied'?resolve({success:false,error:{message:'仍有进行中的图片任务'}}):reject(Error('删除连接中断'));});};
    const importPipeline=async()=>({usePipelineStore:()=>({clearProjectState(){}})});
    const action=new Function('o','l','__vite__mapDeps',${JSON.stringify(`return ({${deletionMethod(storeSource)}}).deleteProject;`)})(o,importPipeline,value=>value);
    const project={id:'delete-qa',name:'待删除的验收项目',status:'pending',currentStage:1,updatedAt:'2026-10-24T00:00:00Z',defaultMode:'semi-auto'};
    const store=Vue.q({projects:[project],loading:false,deletingProjects:{},catalogueRevision:0,error:null,currentProject:project,currentChapters:[],fetchProjects:async()=>{},projectById:id=>store.projects.find(p=>p.id===id),deleteProject:action});
    window.projectFixtureStore=store;
    const ft=()=>store,gt=()=>({initEventListeners(){},fetchStatus(){}}),_t={render:()=>null};
    const Pt={setup:(_,{slots})=>()=>s('div',{class:'test-project-shell'},[s('aside',{},[slots.actions?.(),slots.sidebar?.()]),...slots.default?.()??[]])};
    ${body}
    const app=Vue.createApp(Pe);
    app.component('a-spin',Vue.Spin);
    app.component('a-input',{setup:()=>()=>s('input',{'aria-label':'搜索项目'})});
    app.component('a-select',{setup:(_,{slots})=>()=>s('select',{},slots.default?.())});
    app.component('a-option',{setup:(_,{slots})=>()=>s('option',{},slots.default?.())});
    app.mount('#project-app');
  })()` });
}

test('actual wizard clears its creation overlay after success or failure and ignores a second submission', { skip: !chromium }, async t => {
  for (const success of [false, true]) {
    const page = await pageFor(t); await mountWizard(page);
    await page.getByRole('button', { name: '开始创建', exact: true }).evaluate(button => { button.click(); button.click(); });
    await page.locator('.creating-overlay').waitFor();
    assert.equal(await page.evaluate(() => window.projectCreateCalls), 1);
    assert.equal(await page.locator('.creating-overlay').getAttribute('aria-busy'), 'true');
    await page.evaluate(success => window.settleCreation(success), success);
    await page.locator('.creating-overlay').waitFor({ state: 'detached' });
    const result = await page.evaluate(() => ({ messages: window.projectMessages, navigation: window.projectNavigation }));
    assert.equal(result.messages.at(-1).kind, success ? 'success' : 'error');
    assert.equal(result.navigation.length, success ? 1 : 0);
    if (!success) assert.match(result.messages.at(-1).message, /创建请求失败/);
    await page.close();
  }
});

test('actual project delete UI only marks the selected project as pending and never reports rejected deletion as successful', { skip: !chromium }, async t => {
  for (const outcome of ['denied', 'transport-error', 'success']) {
    const page = await pageFor(t); await mountProjectList(page);
    await page.evaluate(theme => window.setProjectTheme(theme), outcome === 'denied' ? 'light' : outcome === 'transport-error' ? 'dark' : 'custom');
    assert.match(await page.locator('body').innerText(), /待删除的验收项目/, await page.locator('#project-app').innerHTML());
    await page.getByRole('button', { name: '删除', exact: true }).click();
    await page.locator('.arco-modal').getByRole('button', { name: '删除', exact: true }).click();
    const deleting = page.getByRole('button', { name: '删除中…', exact: true });
    await deleting.waitFor();
    assert.equal(await deleting.isDisabled(), true);
    assert.equal(await deleting.getAttribute('aria-busy'), 'true');
    assert.equal(await page.getByRole('button', { name: '新建工程' }).isEnabled(), true);
    assert.equal(await page.locator('.test-project-shell .arco-spin-mask').count(), 0);
    assert.equal(await page.evaluate(() => window.projectDeleteCalls), 1);
    await page.evaluate(outcome => window.settleDeletion(outcome), outcome);
    await deleting.waitFor({ state: 'detached' });
    await page.locator('.arco-modal').waitFor({ state: 'detached' });
    assert.equal(await page.evaluate(() => window.projectFixtureStore.loading), false);
    assert.equal(await page.evaluate(() => window.projectFixtureStore.projects.length), outcome === 'success' ? 0 : 1);
    if (outcome === 'success') await page.getByText('已删除', { exact: true }).waitFor();
    else {
      await page.getByText(outcome === 'denied' ? '仍有进行中的图片任务' : '删除连接中断', { exact: true }).waitFor();
      assert.equal(await page.getByText('已删除', { exact: true }).count(), 0);
    }
    await page.close();
  }
});

test('loading masks and wizard surfaces keep shared tokens after lazy CSS across themes and viewports', { skip: !chromium }, async t => {
  const page = await pageFor(t); await mountWizard(page);
  await page.getByRole('button', { name: '开始创建', exact: true }).click();
  await page.locator('.creating-overlay').waitFor();
  const evidence = process.env.RENOVEL_PROJECT_LOADING_SCREENSHOTS;
  if (evidence) await mkdir(evidence, { recursive: true });
  for (const theme of ['light', 'dark', 'custom']) {
    await page.evaluate(theme => window.setProjectTheme(theme), theme);
    for (const [width, height] of [[390, 844], [844, 390], [1280, 800]]) {
      await page.setViewportSize({ width, height });
      const measured = await page.evaluate(() => {
        const css = selector => { const el=document.querySelector(selector),s=getComputedStyle(el),r=el.getBoundingClientRect();return {background:s.backgroundColor,color:s.color,border:s.borderColor,blur:s.backdropFilter,width:r.width,height:r.height}; };
        const probe=document.createElement('div');probe.style.background='var(--surface-0)';probe.style.color='var(--text-primary)';document.body.appendChild(probe);const token={background:getComputedStyle(probe).backgroundColor,color:getComputedStyle(probe).color};probe.remove();
        return {overlay:css('.creating-overlay'),card:css('.creating-content'),sidebar:css('.wizard-sidebar'),main:css('.wizard-main'),container:css('.wizard-container'),token,screen:[innerWidth,innerHeight]};
      });
      assert.equal(measured.card.background, measured.token.background, `${theme}/${width}: shared card surface`);
      assert.equal(measured.card.color, measured.token.color, `${theme}/${width}: shared text color`);
      assert.equal(measured.sidebar.background, measured.token.background, `${theme}/${width}: wizard steps surface`);
      assert.equal(measured.main.background, measured.token.background, `${theme}/${width}: wizard content surface`);
      assert.match(measured.overlay.blur, /blur\(6px\)/);
      const alpha = Number(measured.overlay.background.match(/\/\s*([\d.]+)\)/)?.[1] ?? measured.overlay.background.match(/,\s*([\d.]+)\)$/)?.[1] ?? 1);
      assert.ok(alpha > 0 && alpha <= 0.33, `${theme}/${width}: translucent mask ${measured.overlay.background}`);
      assert.ok(measured.overlay.width >= width && measured.overlay.height >= height, `${theme}/${width}: full blocking mask`);
      if (theme === 'custom') assert.equal(measured.container.background, 'rgba(0, 0, 0, 0)');
      if (evidence && width === 1280) await page.screenshot({ path: `${evidence}/project-creation-${theme}.png` });
    }
  }
});
