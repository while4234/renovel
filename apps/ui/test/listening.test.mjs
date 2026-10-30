import test from "node:test";
import assert from "node:assert/strict";
import { build } from "esbuild";
import { fileURLToPath } from "node:url";
import { readFile } from "node:fs/promises";
import { verifyNativeVoice, catalog } from "../../../scripts/listening-package.mjs";
const root = fileURLToPath(new URL("../../../", import.meta.url));
const result = await build({ absWorkingDir: root, entryPoints: ["apps/ui/src/listening/reader.ts"], bundle: true, write: false, format: "esm", platform: "node", target: "es2022" });
const { mapParagraphs } = await import(`data:text/javascript;base64,${Buffer.from(result.outputFiles[0].text).toString("base64")}`);
const voiceModule = await build({ absWorkingDir: root, entryPoints: ["apps/ui/src/listening/voice-preferences.ts"], bundle: true, write: false, format: "esm", platform: "node", target: "es2022" });
const { filterVoices, readVoicePreferences, loadVoicePreferences, saveVoicePreferences } = await import(`data:text/javascript;base64,${Buffer.from(voiceModule.outputFiles[0].text).toString("base64")}`);
const paragraph = (textContent, caption = false) => ({ textContent, closest: () => caption ? {} : null });
test("listening offsets preserve emoji, repeated paragraphs and blank lines around illustrations", () => {
  const text = "  😀第一句。\r\n\r\n重复的句子。\n重复的句子。";
  const parts = mapParagraphs(text, [paragraph("  😀第一句。"), paragraph("这是图注", true), paragraph("重复的句子。"), paragraph("重复的句子。")]);
  assert.equal(parts.length, 3);
  assert.equal(parts[1].start, text.indexOf("重复的句子。"));
  assert.equal(parts[2].start, text.lastIndexOf("重复的句子。"));
  for (const part of parts) assert.equal(text.slice(part.start, part.end), part.node.textContent);
});
test("a stale or partial visual chapter is never highlighted with new source offsets", () => {
  assert.deepEqual(mapParagraphs("新的正文。", [paragraph("旧的正文。")]), []);
  assert.deepEqual(mapParagraphs("第一段\n第二段", [paragraph("第二段")]), []);
  assert.deepEqual(mapParagraphs("第一段\n第二段", [paragraph("第一段")]), []);
});
test("package verification rejects a mislabeled lite artifact and catalog preserves verified voice identities", async () => {
  assert.throws(() => verifyNativeVoice(root, Buffer.from("RENOVEL_LISTENING_PACKAGE_FULL_V1"), "lite"), /does not identify/);
  assert.equal(verifyNativeVoice(root, Buffer.from("RENOVEL_LISTENING_PACKAGE_LITE_V1"), "lite").defaultModel, null);
  const models = catalog(root);
  assert.equal(models.length, 4); assert.deepEqual(models[0].voices.map(v => v.id), [57]);
  for (const model of models.filter(model => model.family === "kokoro")) { assert.equal(model.voices.length, 55); assert.ok(model.voices.every(v => v.id >= 3 && v.id <= 57)); }
  const melo = models.find(model => model.id === "vits-melo-tts-zh_en");
  assert.equal(melo.family, "vits");
  assert.equal(melo.defaultSpeakerId, 0);
  assert.deepEqual(melo.voices.map(voice => [voice.id, voice.sourceName]), [[0, "ZH"]]);
  assert.equal(melo.license, "MIT");
  for (const file of ["model.onnx", "tokens.txt", "lexicon.txt", "dict/", "date.fst", "number.fst", "phone.fst", "LICENSE"]) assert.ok(melo.files.includes(file), file);
  assert.equal(new URL(melo.url).pathname, "/k2-fsa/sherpa-onnx/releases/download/tts-models/vits-melo-tts-zh_en.tar.bz2");
  assert.match(melo.sha256, /^[a-f0-9]{64}$/);
  assert.ok(melo.installedBytes > melo.downloadBytes);
  const scripts = JSON.parse(await readFile(new URL("../../../package.json", import.meta.url), "utf8")).scripts;
  for (const name of ["build:desktop:installer", "build:android:release"]) assert.ok(!scripts[name].includes("--full"));
  for (const name of ["build:desktop:installer:full", "build:android:release:full"]) assert.ok(scripts[name].includes("--full"));
});
test("voice favorites and personal notes survive precision changes using official voice identities", () => {
  const [_, int8, standard] = catalog(root);
  const prefs = readVoicePreferences(JSON.stringify({ zf_017: { favorite: true, note: "适合晚上听" }, zf_001: { favorite: false, note: "另一种声音" } }));
  for (const model of [int8, standard]) {
    const matches = filterVoices(model.voices, prefs, "晚上", true);
    assert.equal(matches.length, 1);
    assert.equal(matches[0].sourceName, "zf_017");
    assert.equal(matches[0].id, 11, "official missing numbers must not shift speaker IDs");
    assert.equal(filterVoices(model.voices, prefs, "zf_001", true).length, 0);
  }
  assert.deepEqual(readVoicePreferences("broken json"), {});
  assert.deepEqual(readVoicePreferences('["invalid"]'), {});
  assert.deepEqual(readVoicePreferences('{"zf_017":{"favorite":"yes","note":5}}'), {});
});

test("unavailable or full preference storage does not interrupt audition selection", () => {
  const unavailable = () => { throw new DOMException("denied", "SecurityError"); };
  assert.deepEqual(loadVoicePreferences(unavailable), {});
  assert.equal(saveVoicePreferences(unavailable, {}), false);
  const storage = { getItem: () => null, setItem: () => { throw new DOMException("quota", "QuotaExceededError"); } };
  const preferences = { zf_001: { favorite: true, note: "晚上听" } };
  assert.equal(saveVoicePreferences(() => storage, preferences), false);
  assert.equal(preferences.zf_001.favorite, true);
});
