import assert from 'node:assert/strict';
import { webcrypto } from 'node:crypto';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import test from 'node:test';
import { build } from 'esbuild';

const root = fileURLToPath(new URL('../../..', import.meta.url));
async function moduleAt(relative) {
  const bundled = await build({ absWorkingDir: root, entryPoints: [path.join(root, relative)], bundle: true, format: 'esm', platform: 'node', target: 'es2022', write: false });
  return import(`data:text/javascript;base64,${Buffer.from(bundled.outputFiles[0].text).toString('base64')}`);
}
const [{ DESKTOP_BUNDLE_VERSION, VISION_BUNDLE_VERSION, encryptDesktopBundle, decryptDesktopBundle }, { createWorkbenchBridge }] = await Promise.all([
  moduleAt('apps/ui/src/desktop-bundle.ts'), moduleAt('apps/ui/src/workbench-bridge.ts'),
]);
const passphrase = 'fixture-passphrase';
const model = (sourceId, image = false) => ({ sourceId, provider: image ? 'custom_image' : 'custom', modelId: image ? 'remote-image' : 'remote-text', displayName: '同名连接', protocol: image ? 'openai_images' : 'openai_responses', modelKind: image ? 'image' : 'text', ...(image ? { generationModelId: 'remote-image', editModelId: 'remote-edit', editModelFollowsGeneration: false, imageCapability: { maxReferenceImages: 16 } } : { promptCacheCapability: 'ai2api_codex', promptCacheLayout: 'stable_system_v2', promptCacheScopeId: 'codex-pool-a' }), baseUrl: 'http://127.0.0.1:8787/v1', temperature: 0.7, maxTokens: 32000, timeout: 600, retryDelaySeconds: 5, reasoning: 'default', apiKey: image ? 'fixture-image-secret' : 'fixture-text-secret' });
const template = sourceId => ({ sourceId, name: '办公规则', content: JSON.stringify({ version: 2, id: `external-${sourceId}`, name: '办公规则', systemPrompt: '按照正常办公室场景起草提示词。', summaryPrompt: '总结事实。', identification: { categories: [] }, rewriting: { commonPrompt: '', categoryPrompts: {} } }) });
const allDefaults = {
  imageModelId: 'source-image', illustrationPromptModelId: 'source-text', summaryModelId: 'source-text', rewriteModelId: 'source-text',
  illustrationPromptTemplateId: 'source-template', summaryTemplateId: 'source-template', rewriteTemplateId: 'source-template-2',
};
const payload = (defaults = allDefaults) => ({ version: DESKTOP_BUNDLE_VERSION, models: [model('source-text'), model('source-image', true)], templates: [template('source-template'), template('source-template-2')], ...(defaults === undefined ? {} : { defaults }) });
const targetDefaults = { imageModelId: 'target-image', illustrationPromptModelId: 'target-text', summaryModelId: 'target-text', rewriteModelId: 'target-text', illustrationPromptTemplateId: 'target-template', summaryTemplateId: 'target-template', rewriteTemplateId: 'target-template' };
const originalWindows = new WeakMap();

// Frozen format fixtures use the actual AES-GCM/PBKDF2 envelope, including old versions.
async function rawEnvelope(value, version = value.version) {
  const salt = new Uint8Array(16).fill(7), iv = new Uint8Array(12).fill(4);
  const material = await webcrypto.subtle.importKey('raw', new TextEncoder().encode(passphrase), 'PBKDF2', false, ['deriveKey']);
  const key = await webcrypto.subtle.deriveKey({ name: 'PBKDF2', salt, iterations: 210000, hash: 'SHA-256' }, material, { name: 'AES-GCM', length: 256 }, false, ['encrypt']);
  const cipher = await webcrypto.subtle.encrypt({ name: 'AES-GCM', iv }, key, new TextEncoder().encode(JSON.stringify(value)));
  return new TextEncoder().encode(JSON.stringify({ kind: 'renovel-desktop-bundle', version, kdf: 'PBKDF2-SHA-256', iterations: 210000, salt: Buffer.from(salt).toString('base64'), iv: Buffer.from(iv).toString('base64'), ciphertext: Buffer.from(cipher).toString('base64') }));
}

function harness(t, { source = false, web = false, failModel = 0, wrongKind = false, failTemplate = false, skippedTemplate = false, missingTemplateId = false, failCredential = false } = {}) {
  if (!originalWindows.has(t)) {
    originalWindows.set(t, globalThis.window);
    t.after(() => { globalThis.window = originalWindows.get(t); });
  }
  const records = source ? [model('source-text'), model('source-image', true)].map(row => ({ id: row.sourceId, provider: row.provider, modelId: row.modelId, displayName: row.displayName, protocol: row.protocol, configJson: JSON.stringify(row), credentialRef: `credential-${row.sourceId}`, revision: 1 })) : [
    { id: 'target-text', provider: 'custom', modelId: 'target-remote-text', displayName: '同名连接', protocol: 'openai_responses', configJson: '{}', revision: 1 },
    { id: 'target-image', provider: 'custom_image', modelId: 'target-remote-image', displayName: '已有图像连接', protocol: 'openai_images', configJson: '{}', revision: 1 },
  ];
  const documents = new Map((source ? [template('source-template'), template('source-template-2')] : [template('target-template')]).map(row => [row.sourceId, JSON.parse(row.content)]));
  let config = { revision: 1, providerJson: JSON.stringify({ otherSetting: 'preserved', defaults: source ? allDefaults : targetDefaults }), credentialRefsJson: '[]' };
  const requests = [], savedCredentials = new Map(), nativeCalls = [];
  let exportedBytes = null, created = 0, importedTemplates = 0;
  globalThis.window = { location: { origin: 'http://fixture.invalid' }, prompt: () => passphrase, __TAURI_INTERNALS__: { invoke: async (command, args) => {
    nativeCalls.push(command);
    if (command === 'native_get_credential') return args.credentialRef.includes('image') ? 'fixture-image-secret' : 'fixture-text-secret';
    if (command === 'native_set_credential') {
      if (failCredential) throw Error('Fixture credential store unavailable');
      savedCredentials.set(args.credentialRef, args.secret); return;
    }
    if (command === 'native_choose_save_file') return { path: 'D:/fixture-bundle.json' };
    if (command === 'native_write_file') { exportedBytes = Uint8Array.from(args.bytes); return; }
    throw Error(`Unexpected native command ${command}`);
  } } };
  if (web) delete globalThis.window.__TAURI_INTERNALS__;
  const bridge = createWorkbenchBridge({
    requestJson: async (url, init = {}) => {
      const method = init.method || 'GET';
      requests.push({ url, method }); // No credentials or request bodies enter the test log.
      if (url === '/api/config-bundle/export') {
        assert.equal(JSON.parse(init.body).passphrase, passphrase);
        return { bundle: JSON.parse(new TextDecoder().decode(await encryptDesktopBundle(payload(), passphrase))), modelCount: 2, templateCount: 2 };
      }
      if (url === '/api/models' && method === 'GET') return { models: structuredClone(records) };
      if (url.endsWith('/test')) { assert.equal(JSON.parse(init.body).mode, 'hydrate'); return {}; }
      if (url === '/api/models' && method === 'POST') {
        created += 1;
        if (created === failModel) throw Error('Fixture model rejected');
        const body = JSON.parse(init.body), id = `imported-model-${created}`;
        const saved = { ...body, id, revision: 1, credentialRef: `imported-credential-${created}` };
        delete saved.apiKey;
        if (wrongKind && body.protocol === 'openai_images') { saved.protocol = 'openai_responses'; saved.provider = 'custom'; saved.configJson = '{}'; }
        records.push(saved);
        return { model: structuredClone(saved) };
      }
      if (url === '/api/templates' && method === 'GET') return { templates: [...documents].map(([id, document]) => ({ id, name: document.name })) };
      if (url === '/api/templates' && method === 'POST') {
        importedTemplates += 1;
        if (failTemplate) throw Error('Fixture template rejected');
        const body = JSON.parse(init.body); assert.equal(body.conflictStrategy, 'rename');
        if (skippedTemplate) return { status: 'skipped', template: { id: 'target-template' } };
        if (missingTemplateId) return { status: 'created', template: {} };
        const document = JSON.parse(body.content), id = `imported-template-${importedTemplates}`;
        const saved = { ...document, id: `reassigned-external-${id}`, name: `${document.name} (${importedTemplates})` };
        documents.set(id, saved);
        return { status: 'renamed', template: { id, name: saved.name } };
      }
      if (url.startsWith('/api/templates/') && url.endsWith('/document')) return { document: structuredClone(documents.get(decodeURIComponent(url.split('/')[3]))) };
      if (url === '/api/global-config' && method === 'GET') return { config: structuredClone(config) };
      if (url === '/api/global-config' && method === 'PUT') {
        const body = JSON.parse(init.body); assert.equal(body.expectedRevision, config.revision);
        config = { ...config, ...body, revision: config.revision + 1 };
        return { config: structuredClone(config) };
      }
      throw Error(`Unexpected request ${method} ${url}`);
    },
    authFetch: async () => { throw Error('No provider request allowed'); },
    iframe: () => ({ contentWindow: { postMessage() {} } }),
  });
  return { bridge, requests, nativeCalls, records, documents, savedCredentials, exportBytes: () => exportedBytes, defaults: () => JSON.parse(config.providerJson).defaults, provider: () => JSON.parse(config.providerJson), importBytes: bytes => bridge.invoke('import_desktop_bundle', { filePath: bridge.registerFile('fixture.json', bytes) }) };
}

test('v3 encrypts credentials and source/default IDs, round trips them, and rejects a wrong password or tampering', async () => {
  const original = payload(), bytes = await encryptDesktopBundle(original, passphrase);
  const json = new TextDecoder().decode(bytes), envelope = JSON.parse(json);
  assert.equal(envelope.version, 3, 'v1/v2 readers reject rather than silently discard defaults');
  assert.doesNotMatch(json, /fixture-image-secret|source-image|illustrationPromptModelId/);
  assert.deepEqual(await decryptDesktopBundle(bytes, passphrase), original);
  await assert.rejects(decryptDesktopBundle(bytes, 'wrong-password'), /密码错误或文件已损坏/);
  envelope.ciphertext = (envelope.ciphertext.startsWith('A') ? 'B' : 'A') + envelope.ciphertext.slice(1);
  await assert.rejects(decryptDesktopBundle(new TextEncoder().encode(JSON.stringify(envelope)), passphrase), /密码错误或文件已损坏/);
});

test('bridge export/import maps defaults after resource creation without overwriting same-named destination connections', async t => {
  const source = harness(t, { source: true });
  const exported = await source.bridge.invoke('export_desktop_bundle');
  assert.equal(exported.success, true);
  const bytes = source.exportBytes();
  const exportedPayload = await decryptDesktopBundle(bytes, passphrase);
  assert.deepEqual(exportedPayload.defaults, allDefaults);
  assert.equal(exportedPayload.models[1].modelKind, 'image', 'protocol is authoritative when catalog omits modelKind');
  assert.deepEqual(exportedPayload.templates.map(row => row.sourceId), ['source-template', 'source-template-2']);
  const destination = harness(t);
  const before = structuredClone(destination.records);
  const imported = await destination.importBytes(bytes);
  assert.equal(imported.success, true, JSON.stringify(imported.error));
  assert.deepEqual(destination.records.slice(0, 2), before);
  assert.deepEqual(destination.records.slice(2).map(row => row.displayName), ['同名连接（导入 2）', '同名连接（导入 3）']);
  assert.deepEqual(destination.defaults(), {
    imageModelId: 'imported-model-2', illustrationPromptModelId: 'imported-model-1', summaryModelId: 'imported-model-1', rewriteModelId: 'imported-model-1',
    illustrationPromptTemplateId: 'imported-template-1', summaryTemplateId: 'imported-template-1', rewriteTemplateId: 'imported-template-2',
  });
  assert.equal(destination.provider().otherSetting, 'preserved');
  assert.deepEqual(imported.data.templates, ['办公规则 (1)', '办公规则 (2)']);
  assert.equal(destination.savedCredentials.get('imported-credential-1'), 'fixture-text-secret');
  assert.equal(destination.savedCredentials.get('imported-credential-2'), 'fixture-image-secret');
  assert.equal(JSON.parse(destination.records[3].configJson).editModelFollowsGeneration, false);
  const importedCache = JSON.parse(destination.records[2].configJson);
  assert.equal('promptCacheCapability' in importedCache, false);
  assert.equal('promptCacheLayout' in importedCache, false);
  assert.equal('promptCacheScopeId' in importedCache, false);
  assert.deepEqual(destination.requests.at(-1), { url: '/api/global-config', method: 'PUT' });
  assert.equal(destination.requests.filter(row => row.url === '/api/global-config' && row.method === 'PUT').length, 1);
});

for (const version of [1, 2]) {
  test(`legacy v${version} imports resources without writing destination defaults`, async t => {
    const legacy = payload(); legacy.version = version; delete legacy.defaults;
    for (const row of [...legacy.models, ...legacy.templates]) delete row.sourceId;
    if (version === 2) legacy.models[1].modelKind = 'text'; // An old exporter could omit the top-level image classification.
    const destination = harness(t);
    const result = await destination.importBytes(await rawEnvelope(legacy));
    assert.equal(result.success, true, JSON.stringify(result.error));
    assert.deepEqual(destination.defaults(), targetDefaults);
    assert.equal(destination.requests.filter(row => row.url === '/api/global-config' && row.method === 'PUT').length, 0);
  });
}

test('v3 omitted default fields retain the destination values while configured fields map to imported IDs', async t => {
  const destination = harness(t);
  const result = await destination.importBytes(await encryptDesktopBundle(payload({ imageModelId: 'source-image' }), passphrase));
  assert.equal(result.success, true);
  assert.deepEqual(destination.defaults(), { ...targetDefaults, imageModelId: 'imported-model-2' });
});

test('v5 imports the default vision model independently of the prompt model', async t => {
  const bundle = { ...payload({ visionModelId: 'source-text' }), version: VISION_BUNDLE_VERSION };
  const destination = harness(t);
  const result = await destination.importBytes(await encryptDesktopBundle(bundle, passphrase));
  assert.equal(result.success, true, JSON.stringify(result.error));
  assert.deepEqual(destination.defaults(), { ...targetDefaults, visionModelId: 'imported-model-1' });
  await assert.rejects(encryptDesktopBundle({ ...bundle, defaults: { visionModelId: 'source-image' } }, passphrase));
});

test('v3 with no default section or an empty section does not write global defaults', async t => {
  for (const empty of [false, true]) {
    const source = payload({}); if (!empty) delete source.defaults;
    const destination = harness(t);
    const result = await destination.importBytes(await encryptDesktopBundle(source, passphrase));
    assert.equal(result.success, true);
    assert.deepEqual(destination.defaults(), targetDefaults);
    assert.equal(destination.requests.some(row => row.url === '/api/global-config' && row.method === 'PUT'), false);
  }
});

test('dangling, duplicate, unsupported or wrong-kind default references are rejected before any resource mutation', async t => {
  const variants = [];
  const dangling = payload({ imageModelId: 'target-image' }); variants.push(dangling);
  const wrongKind = payload({ illustrationPromptModelId: 'source-image' }); variants.push(wrongKind);
  variants.push(payload({ imageModelId: 'source-text' }));
  const badTemplate = payload({ illustrationPromptTemplateId: 'missing-template' }); variants.push(badTemplate);
  const duplicate = payload(); duplicate.models[1].sourceId = duplicate.models[0].sourceId; variants.push(duplicate);
  const unknown = payload({ futureDefault: 'source-text' }); variants.push(unknown);
  for (const invalid of variants) {
    await assert.rejects(encryptDesktopBundle(invalid, passphrase));
    const destination = harness(t);
    const result = await destination.importBytes(await rawEnvelope(invalid));
    assert.equal(result.success, false);
    assert.deepEqual(destination.requests, [], 'validation precedes catalog hydration and all writes');
    assert.deepEqual(destination.defaults(), targetDefaults);
  }
});

for (const fault of [{ failModel: 2 }, { wrongKind: true }, { failTemplate: true }, { skippedTemplate: true }, { missingTemplateId: true }, { failCredential: true }]) {
  test(`resource import failure preserves every default: ${Object.keys(fault)[0]}`, async t => {
    const destination = harness(t, fault);
    const result = await destination.importBytes(await encryptDesktopBundle(payload(), passphrase));
    assert.equal(result.success, false);
    assert.deepEqual(destination.defaults(), targetDefaults);
    assert.equal(destination.requests.some(row => row.url === '/api/global-config' && row.method === 'PUT'), false);
    assert.doesNotMatch(JSON.stringify(result), /fixture-(?:image|text)-secret/);
  });
}

test('envelope/payload version mismatch and malformed source IDs cannot masquerade as legacy imports', async () => {
  await assert.rejects(decryptDesktopBundle(await rawEnvelope(payload(), 2), passphrase), /版本/);
  const malformed = payload(); delete malformed.models[0].sourceId;
  await assert.rejects(decryptDesktopBundle(await rawEnvelope(malformed), passphrase), /来源 ID/);
});

test('Web imports the native encrypted format and remaps all defaults without native credential commands', async t => {
  const destination = harness(t, { web: true });
  const imported = await destination.importBytes(await encryptDesktopBundle(payload(), passphrase));
  assert.equal(imported.success, true, JSON.stringify(imported.error));
  assert.equal(destination.records.length, 4);
  assert.equal(destination.documents.size, 3);
  assert.equal(destination.defaults().imageModelId, 'imported-model-2');
  assert.equal(destination.defaults().rewriteTemplateId, 'imported-template-2');
  assert.deepEqual(destination.nativeCalls, []);
});

test('Web exports only the encrypted server envelope as a browser download readable by native import', async t => {
  const previousDocument = globalThis.document;
  let downloadedBlob, filename;
  const originalCreate = URL.createObjectURL, originalRevoke = URL.revokeObjectURL;
  t.after(() => { globalThis.document = previousDocument; URL.createObjectURL = originalCreate; URL.revokeObjectURL = originalRevoke; });
  URL.createObjectURL = blob => { downloadedBlob = blob; return 'blob:fixture'; };
  URL.revokeObjectURL = () => {};
  t.mock.timers.enable({ apis: ['setTimeout'] });
  globalThis.document = {
    body: { appendChild() {} },
    createElement: () => ({ setAttribute() {}, append() {}, remove() {}, click() { filename = this.download; } }),
  };
  const source = harness(t, { source: true, web: true });
  const exported = await source.bridge.invoke('export_desktop_bundle');
  assert.equal(exported.success, true, JSON.stringify(exported.error));
  assert.equal(filename, 'renovel-desktop-bundle.json');
  assert.deepEqual(source.nativeCalls, []);
  assert.deepEqual(source.requests, [{ url: '/api/config-bundle/export', method: 'POST' }]);
  const bytes = new Uint8Array(await downloadedBlob.arrayBuffer());
  assert.doesNotMatch(new TextDecoder().decode(bytes), /fixture-text-secret/);
  const destination = harness(t);
  assert.equal((await destination.importBytes(bytes)).success, true);
  assert.equal(destination.savedCredentials.get('imported-credential-1'), 'fixture-text-secret');
  t.mock.timers.tick(5 * 60_000);
  t.mock.timers.tick(60_000);
});
