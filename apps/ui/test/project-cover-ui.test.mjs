import assert from 'node:assert/strict';
import { readFile, mkdir, writeFile } from 'node:fs/promises';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

const require = createRequire(import.meta.url);
let chromium;
try { ({ chromium } = require(process.env.RENOVEL_PLAYWRIGHT_MODULE || 'playwright')); }
catch (error) { if (process.env.RENOVEL_PLAYWRIGHT_MODULE) throw error; }

const root = fileURLToPath(new URL('../../..', import.meta.url));
const read = relative => readFile(new URL(relative, import.meta.url), 'utf8');
const assets = '../public/workbench/assets/';
const [runtime, projectList, shell, hooks, integrationCss] = await Promise.all([
  read(assets + 'index-BgQ00rP4.js'),
  read(assets + 'ProjectList-R3GfWTol.js'),
  read(assets + 'ManagementPageShell-C0pgEU4b.js'),
  read('../public/workbench/illustration-hooks.js'),
  read('../public/workbench/illustration-integration.css'),
]);
const runtimeExports = new Map(runtime.match(/export\{([^}]+)\};?\s*$/)[1].split(',').map(item => {
  const [local, name = local] = item.trim().split(/\s+as\s+/);
  return [name, local];
}));
function bindings(source, overrides = []) {
  return source.match(/^import\{([^}]+)\}from"\.\/index-BgQ00rP4\.js";/)[1].split(',').map(item => {
    const [name, local = name] = item.trim().split(/\s+as\s+/);
    return overrides.includes(local) ? '' : `const ${local}=window.ProjectCoverVue[${JSON.stringify(name)}];`;
  }).join('');
}

const shapes = [
  { id: 'landscape', name: '横向封面', width: 1200, height: 800 },
  { id: 'portrait', name: '竖向封面', width: 800, height: 1200 },
  { id: 'square', name: '方形封面', width: 1000, height: 1000 },
];
function fixtureImage({ id, width, height }) {
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${width}" height="${height}" viewBox="0 0 ${width} ${height}"><rect width="${width}" height="${height}" fill="#245e78"/><path d="M0 0H${width / 2}V${height}H0Z" fill="#cf744a"/><path d="M0 ${height * .72}H${width}V${height}H0Z" fill="#5a7d50"/><circle cx="${width / 2}" cy="${height * .38}" r="${Math.min(width, height) * .19}" fill="#f2c766"/><path d="M${width * .25} ${height * .82}L${width * .5} ${height * .53}L${width * .75} ${height * .82}Z" fill="#dce6ed"/><text x="${width / 2}" y="${height * .93}" text-anchor="middle" font-size="${Math.min(width, height) * .055}" font-family="sans-serif" fill="#fff">${id} ${width} × ${height}</text></svg>`;
  return `data:image/svg+xml;base64,${Buffer.from(svg).toString('base64')}`;
}
const projects = shapes.map(shape => ({
  id: shape.id, name: shape.name, status: 'pending', currentStage: 1,
  updatedAt: '2026-10-24T00:00:00Z', defaultMode: 'semi-auto',
  bookMetadata: { coverImage: fixtureImage(shape), description: '项目封面填满边框；原图保留完整。', totalChapters: 24 },
}));

const skinHarness = await build({ absWorkingDir: root, stdin: { resolveDir: root, loader: 'ts', contents: `
import {applySelection} from './packages/skin/src/apply';
import {createBuiltinSkin} from './packages/skin/src/model';
import {LEGACY_THEME_CSS} from './packages/skin/src/legacy-theme';
import {installSkinStyles} from './packages/skin/src/runtime';
window.projectCoverSkinCSS=LEGACY_THEME_CSS;
installSkinStyles(document,true);
window.setCoverTheme=mode=>{applySelection(document,{mode,schemaVersion:1,updatedAt:1,customSkinId:mode==='custom'?'fixture':null},mode==='custom'?{...createBuiltinSkin('dark'),id:'fixture'}:null);document.documentElement.style.setProperty('--renovel-skin-image','linear-gradient(125deg,#5b83a8,#bc9967 50%,#487a76)');};
` }, bundle: true, write: false, format: 'iife', platform: 'browser' });

async function render(t) {
  const browser = await chromium.launch({ headless: true, ...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL ? { channel: process.env.RENOVEL_PLAYWRIGHT_CHANNEL } : {}) });
  t.after(() => browser.close());
  const page = await browser.newPage({ viewport: { width: 1280, height: 800 } });
  page.setDefaultTimeout(6000);
  const errors = []; page.on('pageerror', error => errors.push(error.message));
  t.after(() => assert.deepEqual(errors, []));
  await page.route('**/*', route => route.abort());
  await page.setContent('<!doctype html><html><body style="margin:0"><div id="project-app"></div></body></html>');
  const mount = runtime.indexOf('const Gr=pp(XT)'); assert.ok(mount > 0);
  await page.addScriptTag({ type: 'module', content: runtime.slice(0, mount) + `\nwindow.ProjectCoverVue={createApp:pp,Spin:Bc,${[...runtimeExports].map(([name, local]) => `${JSON.stringify(name)}:${local}`).join(',')}};` });
  await page.waitForFunction(() => Boolean(window.ProjectCoverVue));
  await page.addScriptTag({ content: skinHarness.outputFiles[0].text });
  await page.addScriptTag({ content: hooks });
  await page.evaluate(() => window.setCoverTheme('light'));
  await page.addStyleTag({ content: (await read(assets + 'index-tAdUFASl.css')).replace(/@import[^;]*;/g, '') });
  await page.addStyleTag({ content: await page.evaluate(() => window.projectCoverSkinCSS) });
  // Integration loads before the lazy Vue styles, as in the packaged workbench.
  await page.addStyleTag({ content: integrationCss });
  for (const file of ['ManagementPageShell-Q9GHkIot.css', 'ProjectList-BDCRcxrS.css']) {
    await page.addStyleTag({ content: await read(assets + file) });
  }
  await page.addStyleTag({ content: await read('../public/workbench/mobile.css') });
  await page.addStyleTag({ content: '*{animation:none!important;transition:none!important}' });
  await page.addScriptTag({ content: `(()=>{${bindings(shell)} ${shell.slice(shell.indexOf('const L=')).replace(/export\{Z as M,L as S\};?\s*$/, '')} window.ProjectCoverShell=Z;})()` });
  await page.addScriptTag({ content: `(()=>{
    ${bindings(projectList, ['ut'])}
    const Vue=window.ProjectCoverVue,ut=()=>({push(){}}),icon={render:()=>s('span',{'aria-hidden':'true'})};
    const n={PENDING:'pending',RUNNING:'running',COMPLETED:'completed',ERROR:'error'},L={COMPLETED:0,MERGE_BOOK:5},pt=icon,kt=icon,W=icon,bt=icon,Nt=icon,K=icon;
    const store=Vue.q({projects:${JSON.stringify(projects)},loading:false,error:null,deletingProjects:{},fetchProjects:async()=>{},projectById:id=>store.projects.find(p=>p.id===id)});
    window.projectCoverStore=store;
    const ft=()=>store,gt=()=>({initEventListeners(){},fetchStatus(){}}),_t={render:()=>null},Pt=window.ProjectCoverShell;
    ${projectList.slice(projectList.indexOf('const yt=')).replace(/export\{Pe as default\};?\s*$/, '')}
    const app=Vue.createApp(Pe);
    app.component('a-spin',Vue.Spin);
    app.component('a-input',{setup:()=>()=>s('input',{'aria-label':'搜索项目'})});
    app.component('a-select',{setup:(_,{slots})=>()=>s('select',{},slots.default?.())});
    app.component('a-option',{setup:(_,{slots})=>()=>s('option',{},slots.default?.())});
    app.mount('#project-app');
  })()` });
  await page.locator('.cover-img').waitFor();
  await page.waitForFunction(() => [...document.querySelectorAll('.cover-img,.thumb-img')].every(image => image.complete && image.naturalWidth > 0));
  return page;
}

test('project covers fill their frames for landscape, portrait and square sources across sizes and themes', { skip: !chromium }, async t => {
  const page = await render(t);
  const evidence = process.env.RENOVEL_PROJECT_COVER_SCREENSHOTS;
  if (evidence) await mkdir(evidence, { recursive: true });
  const measurements = [];
  for (const theme of ['light', 'dark', 'custom']) {
    await page.evaluate(theme => window.setCoverTheme(theme), theme);
    for (const [width, height] of [[320, 740], [390, 844], [1280, 800]]) {
      await page.setViewportSize({ width, height });
      for (const shape of shapes) {
        await page.locator('.project-item', { has: page.locator('.name', { hasText: shape.name }) }).click();
        await page.waitForFunction(id => document.querySelector('.cover-img').src === window.projectCoverStore.projects.find(project => project.id === id).bookMetadata.coverImage, shape.id);
        await page.waitForFunction(shape => { const image=document.querySelector('.cover-img');return image.complete && image.naturalWidth===shape.width && image.naturalHeight===shape.height; }, shape);
        const measured = await page.evaluate(() => ({
          images: [...document.querySelectorAll('.cover-img,.thumb-img')].map(image => {
            const style=getComputedStyle(image),frame=image.parentElement;
            return {fit:style.objectFit,position:style.objectPosition,transform:style.transform,display:style.display,width:image.getBoundingClientRect().width,height:image.getBoundingClientRect().height,frameWidth:frame.clientWidth,frameHeight:frame.clientHeight,overflow:getComputedStyle(frame).overflow,natural:[image.naturalWidth,image.naturalHeight]};
          }), overflow: document.documentElement.scrollWidth > innerWidth,
        }));
        assert.equal(measured.images.length, 4);
        for (const image of measured.images) {
          assert.equal(image.fit, 'cover', `${theme}/${width}/${shape.id}`);
          assert.equal(image.position, '50% 50%');
          assert.equal(image.transform, 'none');
          assert.equal(image.display, 'block');
          assert.equal(image.overflow, 'hidden');
          assert.ok(Math.abs(image.width-image.frameWidth)<1 && Math.abs(image.height-image.frameHeight)<1, JSON.stringify(image));
        }
        assert.equal(measured.overflow, false, `${theme}/${width}/${shape.id}: no horizontal overflow`);
        measurements.push({ theme, width, height, shape: shape.id, ...measured });
        if (evidence) await page.screenshot({ path: `${evidence}/cover-${theme}-${width}-${shape.id}.png`, fullPage: true });
      }
    }
  }
  if (evidence) await writeFile(`${evidence}/layout-measurements.json`, JSON.stringify(measurements, null, 2));
});

test('desktop project details keep their actions reachable when the cover stacks above them', { skip: !chromium }, async t => {
  const page = await render(t);
  for (const theme of ['light', 'dark', 'custom']) {
    await page.evaluate(theme => window.setCoverTheme(theme), theme);
    for (const [width, height] of [[960, 640], [1024, 768], [1180, 720], [1280, 800]]) {
      await page.setViewportSize({ width, height });
      const detail = page.locator('.main .detail');
      const geometry = await detail.evaluate(element => ({
        height: element.clientHeight,
        scrollHeight: element.scrollHeight,
        overflow: getComputedStyle(element).overflowY,
        heroHeight: element.querySelector('.detail-hero').clientHeight,
        heroContentHeight: element.querySelector('.detail-hero').scrollHeight,
      }));
      assert.equal(geometry.overflow, 'auto', `${theme}/${width}: scroll surface`);
      assert.ok(geometry.height > 100, `${theme}/${width}: usable detail pane`);
      assert.ok(geometry.heroContentHeight <= geometry.heroHeight + 1, `${theme}/${width}: card content not clipped`);
      await detail.hover();
      await page.mouse.wheel(0, geometry.scrollHeight);
      await page.waitForFunction(() => {
        const container = document.querySelector('.main .detail');
        return container.scrollTop + container.clientHeight >= container.scrollHeight - 2;
      });
      const reachable = await page.locator('.detail .hero-actions button').evaluateAll(buttons => buttons.map(button => {
        const box = button.getBoundingClientRect(), pane = button.closest('.detail').getBoundingClientRect();
        return box.height >= 32 && box.top >= Math.max(0, pane.top) && box.bottom <= Math.min(innerHeight, pane.bottom) + 1;
      }));
      assert.ok(reachable.length >= 3);
      assert.ok(reachable.every(Boolean), `${theme}/${width}: buttons reachable by wheel`);
    }
  }
});

test('saved crop updates both catalog images without a new source and does not crop full-image surfaces', { skip: !chromium }, async t => {
  const page = await render(t);
  await page.setViewportSize({ width: 390, height: 844 });
  const evidence = process.env.RENOVEL_PROJECT_COVER_SCREENSHOTS;
  if (evidence) await mkdir(evidence, { recursive: true });
  const originalSources = await page.evaluate(() => window.projectCoverStore.projects.map(project => project.bookMetadata.coverImage));
  for (const crop of [{ x: .2, y: .8, scale: 1.6 }, { x: .8, y: .25, scale: 1.2 }, null]) {
    await page.evaluate(crop => { window.projectCoverStore.projects[0].bookMetadata.thumbnailCrop = crop; }, crop);
    await page.waitForFunction(crop => [...document.querySelectorAll('.cover-img,.project-item:first-child .thumb-img')].every(image => image.style.objectPosition === (crop ? `${crop.x * 100}% ${crop.y * 100}%` : '')), crop);
    const styles = await page.locator('.cover-img,.project-item:first-child .thumb-img').evaluateAll(images => images.map(image => ({fit:getComputedStyle(image).objectFit,position:getComputedStyle(image).objectPosition,transform:image.style.transform,origin:image.style.transformOrigin})));
    assert.equal(styles.length, 2);
    for (const style of styles) {
      assert.equal(style.fit, 'cover');
      assert.equal(style.position, crop ? `${crop.x * 100}% ${crop.y * 100}%` : '50% 50%');
      assert.equal(style.transform, crop ? `scale(${crop.scale})` : '');
      assert.equal(style.origin, crop ? `${crop.x * 100}% ${crop.y * 100}%` : '');
    }
    if (evidence) await page.screenshot({ path: `${evidence}/crop-${crop ? crop.scale : 'cleared'}-390.png`, fullPage: true });
  }
  assert.deepEqual(await page.evaluate(() => window.projectCoverStore.projects.map(project => project.bookMetadata.coverImage)), originalSources);
  await page.addStyleTag({ content: await read('../src/illustrations/styles.css') });
  await page.evaluate(src => {
    const section=document.createElement('section');section.id='uncropped-surfaces';
    section.innerHTML=`<div class="ri-asset-preview"><div class="ri-image"><img alt="资产库" src="${src}"></div></div><div class="ri-image-modal"><div class="ri-image"><img alt="原图预览" src="${src}"></div></div><figure class="renovel-inline-illustration"><img alt="正文插图" src="${src}"></figure><img class="cover-img" alt="不相关封面类" src="${src}">`;
    document.body.appendChild(section);
  }, originalSources[0]);
  const preserved = await page.locator('#uncropped-surfaces img').evaluateAll(images => images.map(image => ({fit:getComputedStyle(image).objectFit,transform:getComputedStyle(image).transform,src:image.src})));
  assert.deepEqual(preserved.map(image => image.fit), ['contain', 'contain', 'contain', 'fill']);
  for (const image of preserved) { assert.equal(image.transform, 'none'); assert.equal(image.src, originalSources[0]); }
});
