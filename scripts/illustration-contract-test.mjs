import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import path from "node:path";
import ts from "typescript";
import { generateIllustrationContract } from "./illustration-contract.mjs";

const camel = (value) => value.replace(/_([a-z])/g, (_, letter) => letter.toUpperCase());
const typeOf = (value) => value === null ? "null" : Array.isArray(value) ? "array" : typeof value;

/** Validator for the explicitly supported subset used by the contract tests. */
export function validateIllustrationValue(schema, definition, value) {
  const validate = (rule, actual) => {
    if (!rule) throw new Error("Unresolved illustration schema reference");
    if (rule.$ref) return validate(schema.$defs[rule.$ref.split("/").at(-1)], actual);
    if (rule.oneOf && rule.oneOf.filter((item) => validate(item, actual)).length !== 1) return false;
    if (rule.anyOf && !rule.anyOf.some((item) => validate(item, actual))) return false;
    if (rule.allOf && !rule.allOf.every((item) => validate(item, actual))) return false;
    if (Object.hasOwn(rule, "const") && actual !== rule.const) return false;
    if (rule.enum && !rule.enum.includes(actual)) return false;
    const acceptsType = (type) => type === "integer" ? Number.isInteger(actual) : typeOf(actual) === type;
    if (rule.type && !(Array.isArray(rule.type) ? rule.type.some(acceptsType) : acceptsType(rule.type))) return false;
    if (typeof actual === "number" && (!Number.isFinite(actual) || (rule.minimum !== undefined && actual < rule.minimum) || (rule.maximum !== undefined && actual > rule.maximum))) return false;
    if (typeof actual === "string") {
      if (rule.minLength !== undefined && [...actual].length < rule.minLength) return false;
      if (rule.maxLength !== undefined && [...actual].length > rule.maxLength) return false;
      if (rule.pattern && !new RegExp(rule.pattern).test(actual)) return false;
      if (rule.format === "uuid" && !/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(actual)) return false;
    }
    if (Array.isArray(actual)) {
      if (rule.minItems !== undefined && actual.length < rule.minItems) return false;
      if (rule.maxItems !== undefined && actual.length > rule.maxItems) return false;
      if (rule.uniqueItems && new Set(actual.map((item) => JSON.stringify(item))).size !== actual.length) return false;
      if (rule.items && !actual.every((item) => validate(rule.items, item))) return false;
    }
    if (actual !== null && typeof actual === "object" && !Array.isArray(actual)) {
      if ((rule.required ?? []).some((key) => !Object.hasOwn(actual, key))) return false;
      for (const [key, child] of Object.entries(actual)) {
        if (rule.properties?.[key] && !validate(rule.properties[key], child)) return false;
        if (rule.additionalProperties === false && !Object.hasOwn(rule.properties ?? {}, key)) return false;
      }
    }
    return true;
  };
  return validate(schema.$defs[definition], value);
}

function propertiesOf(schema, definition) {
  if (definition.$ref) return propertiesOf(schema, schema.$defs[definition.$ref.split("/").at(-1)]);
  return Object.assign({}, definition.properties, ...(definition.oneOf ?? definition.anyOf ?? definition.allOf ?? []).map((item) => propertiesOf(schema, item)));
}

function checkRustFields(schema, source) {
  const records = new Map([...source.matchAll(/pub struct (\w+)\s*\{([\s\S]*?)\n\}/g)].map((match) => [match[1], match[2]]));
  for (const [name, definition] of Object.entries(schema.$defs)) {
    const rust = definition["x-rust"];
    if (!rust || rust === "IllustratedBlock") continue;
    assert(records.has(rust), `Rust DTO missing for ${name}: ${rust}`);
    const fields = [...records.get(rust).matchAll(/pub\s+(\w+)\s*:\s*([^,\n]+),/g)];
    const flattenedInput = /#\[serde\(flatten\)\]\s*pub input\s*:\s*IllustrationInput/.test(records.get(rust));
    const names = fields.flatMap(([, field, type]) => flattenedInput && field === "input" && type === "IllustrationInput"
      ? Object.keys(propertiesOf(schema, schema.$defs.IllustrationInput)) : [camel(field)]);
    assert.deepEqual(Object.keys(propertiesOf(schema, definition)).sort(), names.sort(), `${name} fields differ from the Rust DTO`);
  }
  assert.match(source, /rename_all_fields\s*=\s*"camelCase"/, "IllustratedBlock fields must use camelCase");
  assert(Object.hasOwn(propertiesOf(schema, schema.$defs.IllustratedBlock), "placementId"));
}

function routeOperations(source) {
  const operations = new Map();
  for (const match of source.matchAll(/\.route\(\s*"([^"]+)"\s*,/g)) {
    let cursor = match.index + match[0].length;
    let depth = 1;
    let expression = "";
    while (cursor < source.length && depth > 0) {
      const character = source[cursor++];
      if (character === "(") depth += 1;
      if (character === ")") depth -= 1;
      if (depth > 0) expression += character;
    }
    for (const method of expression.matchAll(/\b(get|post|put|patch|delete)\(\s*(\w+(?:::\w+)*)\s*\)/g)) {
      const route = match[1].replace(/\{(\w+)\}/g, (_, field) => `{${camel(field)}}`);
      operations.set(`${method[1].toUpperCase()} ${route}`, method[2]);
    }
  }
  return operations;
}

function checkTypes(root) {
  const generated = path.join(root, "packages/contracts/src/illustration.ts");
  const runtime = path.join(root, "packages/contracts/src/runtime.ts");
  const virtual = path.join(root, "contracts/.illustration-typecheck.ts");
  const fixture = `import type { PromptDraftCreateRequest, IllustratedBlock, ImageJobStatus, IllustrationResponseFor } from "../packages/contracts/src/illustration";
const text: PromptDraftCreateRequest = { purpose: "cover", mode: "text_to_image", styleId: "photorealistic" };
const edit: PromptDraftCreateRequest = { purpose: "cover", mode: "image_to_image", styleId: null, referenceAssetIds: ["id"], imageModelId: "model-id" };
// @ts-expect-error Image editing cannot select a text-to-image style.
const invalidEdit: PromptDraftCreateRequest = { purpose: "cover", mode: "image_to_image", styleId: "photorealistic", referenceAssetIds: ["id"] };
// @ts-expect-error Text-to-image requires one of the explicit four styles.
const invalidText: PromptDraftCreateRequest = { purpose: "cover", mode: "text_to_image" };
const abandoned: ImageJobStatus = "abandoned";
const textBlock: IllustratedBlock = { type: "text", text: "example" };
type Reader = IllustrationResponseFor<"GET /api/projects/{projectId}/illustrations/chapters/{chapterId}/reader">;
const reader: Reader = { reader: { chapterId: "1", outputHash: "hash", rewriteRevisionId: null, blocks: [textBlock], unresolvedPlacementIds: [] } };
void [text, edit, invalidEdit, invalidText, abandoned, reader];`;
  const options = { noEmit: true, strict: true, skipLibCheck: true, target: ts.ScriptTarget.ES2022, module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler };
  const host = ts.createCompilerHost(options);
  const original = host.getSourceFile.bind(host);
  const isVirtual = (file) => path.normalize(file).toLowerCase() === path.normalize(virtual).toLowerCase();
  const originalExists = host.fileExists.bind(host);
  host.fileExists = (file) => isVirtual(file) || originalExists(file);
  host.getSourceFile = (file, ...args) => isVirtual(file) ? ts.createSourceFile(file, fixture, options.target, true) : original(file, ...args);
  const diagnostics = ts.getPreEmitDiagnostics(ts.createProgram([generated, runtime, virtual], options, host));
  assert.equal(diagnostics.length, 0, ts.formatDiagnosticsWithColorAndContext(diagnostics, { getCanonicalFileName: (file) => file, getCurrentDirectory: () => root, getNewLine: () => "\n" }));
}

export async function checkIllustrationContracts(root) {
  const schema = JSON.parse(await readFile(path.join(root, "contracts/illustration.schema.json"), "utf8"));
  const generated = await readFile(path.join(root, "packages/contracts/src/illustration.ts"), "utf8");
  assert.equal(generated, generateIllustrationContract(schema), "Generated illustration DTOs are stale");
  for (const match of JSON.stringify(schema).matchAll(/"\$ref":"#\/\$defs\/([^"/]+)"/g)) assert(schema.$defs[match[1]], `Unresolved schema reference ${match[1]}`);
  const domain = await readFile(path.join(root, "crates/domain/src/illustrations.rs"), "utf8");
  const tasks = await readFile(path.join(root, "crates/storage/src/illustration_prompt_tasks.rs"), "utf8");
  checkRustFields(schema, `${domain}\n${tasks}`);
  const featureRoutes = routeOperations((await Promise.all(["apps/server/src/illustrations.rs", "apps/server/src/illustrations/smart_merge.rs"].map(file => readFile(path.join(root, file), "utf8")))).join("\n"));
  for (const [operation, handler] of featureRoutes) assert.equal(schema["x-http-operations"][operation]?.handler, handler, `Public contract missing route ${operation}`);
  const modelRoutes = routeOperations(await readFile(path.join(root, "apps/server/src/lib.rs"), "utf8"));
  for (const [operation, definition] of Object.entries(schema["x-http-operations"])) {
    const routes = operation.includes("/api/models") ? modelRoutes : featureRoutes;
    assert.equal(routes.get(operation), definition.handler, `Contract route not implemented: ${operation}`);
  }
  const uuid = "00000000-0000-4000-8000-000000000001";
  assert.equal(schema.$defs.CharacterMergeStart.properties.inputTokenLimit.default, 50000);
  assert(validateIllustrationValue(schema, "CharacterMergeStart", { requestId: "explicit", modelId: uuid }));
  assert(validateIllustrationValue(schema, "CharacterMergeStart", { requestId: "default", modelId: null }));
  assert(!validateIllustrationValue(schema, "CharacterMergeStart", { requestId: "invalid", modelId: "bad-id" }));
  assert(validateIllustrationValue(schema, "CharacterMergeStart", { requestId: "legacy-client" }));
  for (const inputTokenLimit of [10000, 50000, 100000, Number.MAX_SAFE_INTEGER]) {
    assert(validateIllustrationValue(schema, "CharacterMergeStart", { requestId: "new-client", inputTokenLimit }));
  }
  for (const inputTokenLimit of [null, "50000", 0, -1, 1.5, Number.MAX_SAFE_INTEGER + 1]) {
    assert(!validateIllustrationValue(schema, "CharacterMergeStart", { requestId: "new-client", inputTokenLimit }));
  }
  const merge = { targetCharacterId: uuid, expectedSourceRevision: 1, expectedTargetRevision: 2 };
  assert(validateIllustrationValue(schema, "CharacterMergeRequest", merge));
  assert(!validateIllustrationValue(schema, "CharacterMergeRequest", { ...merge, expectedSourceRevision: 0 }));
  assert(!validateIllustrationValue(schema, "CharacterMergeRequest", { targetCharacterId: uuid }));
  assert(!validateIllustrationValue(schema, "CharacterMergeRequest", { ...merge, targetCharacterId: "invalid" }));
  const recovery = { version: 1, uncertainAssetIds: [uuid], restoredCharacterIds: [], requiresSceneConfirmation: true };
  assert(validateIllustrationValue(schema, "CharacterIdentityRecovery", recovery));
  assert(!validateIllustrationValue(schema, "CharacterIdentityRecovery", { ...recovery, uncertainAssetIds: ["invalid"] }));
  assert(!validateIllustrationValue(schema, "CharacterIdentityRecovery", { ...recovery, sourceNovelText: "not exposed" }));
  const coverage = { availableChapters: 3000, includedChapters: 12, characters: [{ characterId: uuid, availableAliases: 150, includedAliases: 6, availableFacts: 2000, includedFacts: 10 }], compacted: true };
  assert(validateIllustrationValue(schema, "PromptMaterialCoverage", coverage));
  assert(!validateIllustrationValue(schema, "PromptMaterialCoverage", { ...coverage, includedChapters: -1 }));
  assert(!validateIllustrationValue(schema, "PromptMaterialCoverage", { ...coverage, characters: [{ ...coverage.characters[0], characterId: "invalid" }] }));
  assert(!schema.$defs.IllustrationPromptContext.required.includes("materialBudget"), "Legacy drafts must remain readable without a frozen material budget");
  assert(!schema.$defs.IllustrationPromptContext.required.includes("materialCoverage"), "Legacy drafts must remain readable without new coverage metadata");
  assert.equal(schema.$defs.IllustrationPromptContext.properties.materialBudget.minimum, 512);
  assert.equal(schema.$defs.IllustrationPromptContext.properties.materialBudget.maximum, 12000);
  const valid = { purpose: "cover", mode: "text_to_image", styleId: "japanese_anime", requestedSize: "1536x1024" };
  assert(validateIllustrationValue(schema, "PromptDraftCreateRequest", valid));
  assert(!validateIllustrationValue(schema, "PromptDraftCreateRequest", { ...valid, styleId: "unknown-style" }));
  assert(!validateIllustrationValue(schema, "PromptDraftCreateRequest", { ...valid, referenceAssetIds: [uuid] }));
  assert(!validateIllustrationValue(schema, "PromptDraftCreateRequest", { ...valid, mode: "image_to_image", referenceAssetIds: [uuid] }));
  const edit = { ...valid, mode: "image_to_image", styleId: null, referenceAssetIds: [uuid], imageModelId: uuid };
  assert(validateIllustrationValue(schema, "PromptDraftCreateRequest", edit));
  assert(!validateIllustrationValue(schema, "PromptDraftCreateRequest", { ...edit, imageModelId: undefined }));
  assert(!validateIllustrationValue(schema, "PromptDraftCreateRequest", { ...edit, imageModelId: "not-a-model-id" }));
  assert(!validateIllustrationValue(schema, "PromptDraftCreateRequest", { ...edit, referenceAssetIds: [] }));
  assert(!validateIllustrationValue(schema, "PromptDraftCreateRequest", { ...edit, referenceAssetIds: [uuid, uuid] }));
  assert(validateIllustrationValue(schema, "ImageJobStatus", "abandoned"));
  const overviewJob = { id: uuid, projectId: uuid, projectName: "Fixture", status: "running", purpose: "cover", targetId: null, assetId: null, error: null, createdAt: 1, updatedAt: 2 };
  assert(validateIllustrationValue(schema, "ImageJobOverviewResponse", { jobs: [overviewJob] }));
  const historySelection = { projectId: uuid, jobId: uuid, expectedStatus: "failed", expectedUpdatedAt: 2 };
  assert(validateIllustrationValue(schema, "ImageHistoryDeleteRequest", { jobs: [historySelection] }));
  assert(!validateIllustrationValue(schema, "ImageHistoryDeleteRequest", { jobs: [{ ...historySelection, expectedStatus: "invented" }] }));
  assert(!validateIllustrationValue(schema, "ImageHistoryDeleteRequest", { jobs: [{ projectId: uuid, jobId: uuid }] }));
  assert(validateIllustrationValue(schema, "ImageHistoryDeleteResult", { deletedJobIds: [uuid], deletedPromptDraftIds: [], skipped: [{ jobId: uuid, reason: "changed" }] }));
  assert(!validateIllustrationValue(schema, "ImageJobOverviewResponse", { jobs: [{ ...overviewJob, effectivePrompt: "not part of a global progress entry" }] }));
  assert(validateIllustrationValue(schema, "PromptTaskStatus", "interrupted"));
  assert(!validateIllustrationValue(schema, "PromptTaskStatus", "unknown"));
  assert(validateIllustrationValue(schema, "PromptDraftHistoryResponse", { drafts: [] }));
  assert(!validateIllustrationValue(schema, "PromptDraftHistoryResponse", { drafts: [null] }));
  assert(!validateIllustrationValue(schema, "PromptDraftEditRequest", { input: valid, effectivePrompt: "edit", expectedRevision: 0 }));
  assert(validateIllustrationValue(schema, "CoverUpdateRequest", { assetId: null }));
  assert(validateIllustrationValue(schema, "PrimaryPortraitUpdateRequest", { assetId: uuid }));
  assert(validateIllustrationValue(schema, "PrimaryPortraitUpdateRequest", { assetId: null }));
  assert(!validateIllustrationValue(schema, "PrimaryPortraitUpdateRequest", {}));
  assert(!validateIllustrationValue(schema, "PrimaryPortraitUpdateRequest", { assetId: "not-an-asset-id" }));
  assert(!validateIllustrationValue(schema, "CoverUpdateRequest", { assetId: null, thumbnailCrop: { x: 2, y: 0, scale: 1 } }));
  assert(validateIllustrationValue(schema, "CharacterPage", { items: [], page: 1, pageSize: 5, total: 0, totalPages: 1, summarizedChapters: 0 }));
  assert(!validateIllustrationValue(schema, "CharacterPage", { items: [], page: 1, pageSize: 10, total: 0, totalPages: 1, summarizedChapters: 0 }));
  const runtime = JSON.parse(await readFile(path.join(root, "contracts/runtime.schema.json"), "utf8"));
  assert(runtime.definitions.ExportSnapshot.properties.cover);
  assert(runtime.definitions.ExportSnapshot.properties.images);
  assert(runtime.definitions.ExportChapterSnapshot.properties.images);
  checkTypes(root);
  console.log(`Illustration contracts checked: ${Object.keys(schema.$defs).length} definitions, ${Object.keys(schema["x-http-operations"]).length} HTTP operations, 5 bridge commands.`);
}
