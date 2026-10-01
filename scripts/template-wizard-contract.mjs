/**
 * Contract checks for the template import and project-wizard upload boundary.
 *
 * This script intentionally reports metadata only.  It never prints imported
 * prompt text, TXT contents, keys, or response bodies.  Run it from the
 * repository root, optionally passing `--fixture <path>` for an external
 * template export.
 */

import { readFile } from "node:fs/promises";
import { access } from "node:fs/promises";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const defaultFixture = process.env.RENOVEL_TEMPLATE_FIXTURE
  ?? "D:\\ainovel\\novel\\通用NSFW-GPT.json";

function fail(message) {
  throw new Error(message);
}

function requireText(text, marker, description) {
  if (!text.includes(marker)) fail(`missing ${description}`);
}

function parseNestedObject(envelope, field) {
  if (typeof envelope[field] !== "string") fail(`${field} must be a JSON string`);
  let value;
  try {
    value = JSON.parse(envelope[field]);
  } catch {
    fail(`${field} contains invalid JSON`);
  }
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    fail(`${field} must decode to an object`);
  }
  return value;
}

async function checkExternalTemplate(fixturePath) {
  try {
    await access(fixturePath);
  } catch {
    return { fixture: "skipped", reason: "file not found" };
  }

  const bytes = await readFile(fixturePath);
  if (bytes.length > 2 * 1024 * 1024) fail("template exceeds the import byte limit");
  let text;
  try {
    text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
  } catch {
    fail("template is not valid UTF-8");
  }
  let envelope;
  try {
    envelope = JSON.parse(text);
  } catch {
    fail("template is not valid JSON");
  }
  if (!envelope || typeof envelope !== "object" || Array.isArray(envelope)) {
    fail("template top level must be an object");
  }

  for (const field of ["name", "rewriteTemplate", "identifyTemplate", "breakthroughTemplate"]) {
    if (!(field in envelope)) fail(`template is missing ${field}`);
  }
  if (typeof envelope.name !== "string" || envelope.name.trim() === "") {
    fail("template name must be non-empty");
  }

  const rewriting = parseNestedObject(envelope, "rewriteTemplate");
  if (typeof rewriting.commonPrompt !== "string") fail("rewriteTemplate.commonPrompt is missing");
  if (!rewriting.categoryPrompts || typeof rewriting.categoryPrompts !== "object" || Array.isArray(rewriting.categoryPrompts)) {
    fail("rewriteTemplate.categoryPrompts is missing");
  }
  const identification = parseNestedObject(envelope, "identifyTemplate");
  if (!Array.isArray(identification.categories)) fail("identifyTemplate.categories is missing");
  for (const category of identification.categories) {
    if (!category || typeof category !== "object") fail("template category must be an object");
    for (const field of ["id", "name", "conditions"]) {
      if (typeof category[field] !== "string" || category[field].trim() === "") {
        fail(`template category is missing ${field}`);
      }
    }
  }

  // Return only structural metadata.  Prompt values are deliberately omitted.
  return {
    fixture: "validated",
    bytes: bytes.length,
    sourceFormat: envelope.schemaVersion === undefined ? "v1" : "v2",
    hasOptionalSummary: typeof envelope.summaryTemplate === "string",
    categoryCount: identification.categories.length,
    categoryPromptCount: Object.keys(rewriting.categoryPrompts).length,
  };
}

async function checkSourceContracts() {
  const server = await readFile(path.join(root, "apps", "server", "src", "lib.rs"), "utf8");
  const app = await readFile(path.join(root, "apps", "ui", "src", "App.tsx"), "utf8");

  requireText(server, '"/api/templates", get(list_templates).post(create_template)', "template list/import route");
  requireText(server, '"/api/project-wizard/drafts/{draft_id}/source"', "wizard source route");
  requireText(server, "body: Bytes", "binary upload body");
  requireText(server, 'get("x-file-name")', "upload filename header");
  const corsHeaderLists = [...server.matchAll(/access-control-allow-headers[\s\S]{0,220}?x-file-name/g)];
  if (corsHeaderLists.length < 2) fail("both native and Web CORS must allow x-file-name");

  requireText(app, "/api/templates", "template API client route");
  requireText(app, "x-file-name", "frontend upload filename header");
  requireText(app, "arrayBuffer()", "frontend binary upload body");
  requireText(app, "project-wizard/drafts/", "frontend wizard source route");
  requireText(app, "response.ok", "frontend upload HTTP error handling");

  return { server: "upload/template route markers present", ui: "binary upload/error markers present" };
}

const fixtureArgIndex = process.argv.indexOf("--fixture");
const fixturePath = fixtureArgIndex >= 0
  ? process.argv[fixtureArgIndex + 1]
  : defaultFixture;
if (fixtureArgIndex >= 0 && !fixturePath) fail("--fixture requires a path");

const result = {
  template: await checkExternalTemplate(fixturePath),
  contracts: await checkSourceContracts(),
};
console.log(JSON.stringify(result));
