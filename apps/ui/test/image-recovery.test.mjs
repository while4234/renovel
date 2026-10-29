import assert from "node:assert/strict";
import { build } from "esbuild";
import { fileURLToPath } from "node:url";
import test from "node:test";

const compiled = await build({ entryPoints:[fileURLToPath(new URL("../src/illustrations/image-recovery.tsx",import.meta.url))],bundle:true,format:"esm",platform:"node",write:false });
const { safeImageDiagnostic, canRecoverImageJob, imageJobDiagnostic } = await import(`data:text/javascript;base64,${Buffer.from(compiled.outputFiles[0].text).toString("base64")}`);

test("copied diagnostics exclude source inputs, credentials and signed result addresses", () => {
  const value = safeImageDiagnostic({code:"a2e_upload_failed",httpStatus:502,clientStage:"query",generationState:"not_started",requestId:"request-one",operationId:"operation-one",timeoutSeconds:30,
    prompt:"private prompt",references:["private image"],providerSnapshot:{apiKey:"private key"},legacyResultUrl:"https://private.example/?signature=secret",unexpected:{token:"secret"}});
  assert.equal(value.code,"a2e_upload_failed");
  assert.equal(value.requestId,"request-one");
  assert.equal(value.generationState,"not_started");
  assert.doesNotMatch(JSON.stringify(value),/private|secret|signature/);
});

test("only original recoverable jobs offer recovery; unknown upstream and expired jobs do not", () => {
  const job = (checkpoint,status="unknown") => ({status,request:{parameters:{recovery:checkpoint}}});
  assert.equal(canRecoverImageJob(job({protocol:"jobs",state:"generating"})),true);
  assert.equal(canRecoverImageJob(job({protocol:"jobs",state:"completed"})),true);
  for (const state of ["unknown","failed","expired"]) assert.equal(canRecoverImageJob(job({protocol:"jobs",state})),false);
  assert.equal(canRecoverImageJob(job({protocol:"legacy",firstSentAt:1})),false);
  assert.equal(canRecoverImageJob(job({protocol:"legacy",legacyResultUrl:"https://example/result"})),true);
  assert.equal(canRecoverImageJob(job({protocol:"jobs",state:"completed"},"succeeded")),false);
  const saving = {status:"unknown",request:{parameters:{imageError:{category:"save",code:"local_image_save_failed"}}}};
  assert.equal(canRecoverImageJob(saving),true);
  assert.equal(imageJobDiagnostic(saving).code,"local_image_save_failed");
});
