import test from 'node:test';
import assert from 'node:assert/strict';
import { build } from 'esbuild';
const result = await build({ entryPoints: ['src/illustrations/background-job-layout.ts'], bundle: true, platform: 'node', format: 'esm', write: false });
const layout = await import(`data:text/javascript;base64,${Buffer.from(result.outputFiles[0].text).toString('base64')}`);

test('task dialog stays within the visual viewport when keyboard reduces available height', () => {
  assert.deepEqual(layout.clampTaskPanelViewport({left:0,top:0,width:390,height:420},390,844),{left:0,top:0,width:390,height:420});
  assert.deepEqual(layout.clampTaskPanelViewport({left:0,top:24,width:844,height:366},844,390),{left:0,top:24,width:844,height:366});
});
test('panned and resized viewport bounds cannot put the task dialog outside its frame', () => {
  assert.deepEqual(layout.clampTaskPanelViewport({left:-2,top:-1,width:900,height:800},320,640),{left:0,top:0,width:320,height:640});
  assert.deepEqual(layout.clampTaskPanelViewport({left:10,top:600,width:320,height:200},320,640),{left:10,top:600,width:310,height:40});
});
