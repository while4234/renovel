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
const code = `import React from 'react';import {createRoot} from 'react-dom/client';
import {BatchImageRecovery} from './apps/ui/src/illustrations/image-recovery';
const job={id:'original',status:'unknown',request:{parameters:{recovery:{protocol:'jobs',state:''},imageError:{
code:'image_create_attempts_exhausted',summary:'本轮上传尝试已用完，可恢复原任务继续查询或上传',clientStage:'recovery_guard',timeoutSeconds:0,
serviceHost:'reprise-gorgeous-undocked.ngrok-free.dev',modelId:'seedream-5.0-pro-i2i',operationId:'7303de75-cac6-4de9-9f2a-07da62c75363',
gatewayReceivedBytes:2523136,gatewayExpectedBytes:3407299}}}};
const client={path:()=>'/fixture',request:async()=>({job}),recover:async()=>{}};
createRoot(document.getElementById('app')).render(<section className="ri-batch-scene-status"><article><div><strong>场景任务</strong><span>待核查</span></div>
<BatchImageRecovery jobId="original" projectId="project" client={client}/></article></section>);`;
const bundle = await build({absWorkingDir:root,stdin:{contents:code,loader:'tsx',resolveDir:root},bundle:true,platform:'browser',format:'iife',write:false,define:{'process.env.NODE_ENV':'"production"'}});
const css = await readFile(new URL('../src/illustrations/styles.css', import.meta.url),'utf8');

test('expanded batch diagnostics use the full mobile width without stretching the load button', {skip:!chromium}, async t => {
  const browser = await chromium.launch({headless:true,...(process.env.RENOVEL_PLAYWRIGHT_CHANNEL?{channel:process.env.RENOVEL_PLAYWRIGHT_CHANNEL}:{})});
  t.after(()=>browser.close());
  const page = await browser.newPage();
  const errors=[]; page.on('pageerror',e=>errors.push(e.message));
  await page.setContent('<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"></head><body style="margin:12px"><div id="app"></div></body></html>');
  await page.addStyleTag({content:css}); await page.addScriptTag({content:bundle.outputFiles[0].text});
  await page.getByRole('button',{name:'查看错误与恢复',exact:true}).click();
  await page.locator('.ri-image-diagnostic summary').click();
  for(const [width,height] of [[320,740],[390,844],[402,874],[440,956],[844,390],[320,280]]) {
    await page.setViewportSize({width,height});
    const button=await page.getByRole('button',{name:'查看错误与恢复',exact:true}).boundingBox();
    const detail=await page.locator('.ri-image-diagnostic').boundingBox();
    const wrapper=await page.locator('.ri-batch-image-recovery').boundingBox();
    assert.ok(detail.y>=button.y+button.height,'details must be below the button');
    assert.ok(button.height<80,'load button must not stretch alongside the entire diagnostic');
    assert.ok(detail.width>=wrapper.width-2,'diagnostic must use the full card width');
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth>innerWidth),false);
    assert.match(await page.locator('.ri-image-diagnostic').innerText(),/2523136 \/ 3407299/);
  }
  assert.deepEqual(errors,[]);
});
