import { useEffect, useState } from "react";
import { inferModelCapability, normalizeServerCapability, reasoningLabels, type ModelProtocol, type ReasoningSelection } from "../model-capabilities";
import { asRecord, type IllustrationClient } from "./client";
import { Notice } from "./components";
import { ModelPicker } from "./model-picker";
import { changeEditBinding, changeGenerationBinding, followGenerationBinding, matchingImageCapability, MODEL_PROVIDERS, modelConfig, modelFormFromRecord, newModelForm, storedImageCapability, type ImageCapabilityMetadata, type ModelForm, type RemoteImageModel } from "./model-state";

export function ModelEditor({ modelId, provider = "custom_image", client, onChanged }: {
  modelId?: string; provider?: string; client: IllustrationClient; onChanged: () => void;
}) {
  const [form, setForm] = useState(() => newModelForm(provider));
  const [models, setModels] = useState<RemoteImageModel[]>([]);
  const [savedRecord, setSavedRecord] = useState<Record<string, unknown> | null>(null);
  const [imageCapability, setImageCapability] = useState<ImageCapabilityMetadata | null>(null);
  const [isDefault, setIsDefault] = useState(false);
  const [defaultModelId, setDefaultModelId] = useState("");
  const [savedId, setSavedId] = useState(modelId ?? "");
  const [busy, setBusy] = useState("loading"), [error, setError] = useState(""), [notice, setNotice] = useState("");
  const image = form.provider === "custom_image";
  const video = form.provider === "linseek_video";
  const modelLabel = video ? "视频" : image ? "图像" : "文本";
  useEffect(() => {
    let active = true;
    void Promise.all([client.command<{ models: unknown[] }>("list_ai_models"), client.command<{ defaults: { imageModelId?: string; videoModelId?: string } }>("get_global_defaults")]).then(([catalog, defaults]) => {
      if (!active) return;
      const videoModel = provider === "linseek_video" || asRecord(catalog.models.find(raw => asRecord(raw).id === modelId)).modelKind === "video";
      const currentDefault = videoModel ? defaults.defaults.videoModelId : defaults.defaults.imageModelId;
      setDefaultModelId(currentDefault ?? "");
      setIsDefault(Boolean(modelId && currentDefault === modelId));
      if (!modelId) return;
      const value = asRecord(catalog.models.find(raw => asRecord(raw).id === modelId));
      if (!value.id) throw new Error("模型配置不存在，请刷新模型列表");
      setForm(modelFormFromRecord(value)); setSavedRecord(value); setImageCapability(storedImageCapability(value));
    }).catch(reason => { if (active) setError(reason.message ?? String(reason)); }).finally(() => { if (active) setBusy(""); });
    return () => { active = false; };
  }, [client, modelId, provider]);

  const inferred = inferModelCapability(form.provider, form.model, form.protocol);
  const capability = savedRecord && savedRecord.model === form.model && savedRecord.provider === form.provider && savedRecord.protocol === form.protocol
    ? normalizeServerCapability(savedRecord, inferred) : inferred;
  const selectedImageCapability = matchingImageCapability(form, models, imageCapability);
  const config = modelConfig(form, savedId, selectedImageCapability);
  const choices = MODEL_PROVIDERS.filter(item => !savedId || ((item.id === "custom_image") === image && (item.id === "linseek_video") === video));
  if (!choices.some(item => item.id === form.provider)) choices.push({ id: form.provider, label: form.provider });
  const [connectionError, setConnectionError] = useState<unknown>(null);
  const update = (patch: Partial<ModelForm>) => {
    setForm(value => ({ ...value, ...patch })); setError(""); setNotice(""); setConnectionError(null);
    if (patch.baseUrl !== undefined || patch.apiKey !== undefined || patch.provider !== undefined || patch.protocol !== undefined) { setModels([]); setImageCapability(null); }
  };
  const changeProvider = (next: string) => {
    if (savedId && ((next === "custom_image") !== image || (next === "linseek_video") !== video)) return;
    if (next === "linseek_video" || video) {
      update({ ...newModelForm(next), name: form.name }); setIsDefault(false); return;
    }
    const protocol = newModelForm(next).protocol;
    update({ provider: next, protocol, ...(!form.baseUrl && next === "ollama" ? { baseUrl: "http://localhost:11434" } : {}) });
  };
  const run = async (operation: string, action: () => Promise<void>) => {
    setBusy(operation); setError(""); setNotice("");
    try { await action(); } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); } finally { setBusy(""); }
  };
  const loadModels = () => run("catalog", async () => {
    const result = await client.command<RemoteImageModel[]>("get_ai_models", { config });
    setModels([...new Map(result.filter(item => item.id).map(item => [item.id, item])).values()]);
    setNotice(result.length ? `已刷新 ${result.length} 个${image ? "图像" : "文本"}模型候选；当前模型 ID 保持不变。` : "没有找到可用模型候选。当前 ID 已保留，也可以手动填写服务商支持的模型 ID。");
  });
  const testVision = () => run("vision", async () => {
    const result = await client.command<{ ok: boolean; message: string }>("test_ai_image_input", { id: savedId });
    if (!result.ok) throw new Error(result.message);
    setNotice(result.message);
  });
  const save = () => run("save", async () => {
    const result = await client.command<{ model: Record<string, unknown> & { id: string } }>(savedId ? "update_ai_model" : "create_ai_model", { ...(savedId ? { id: savedId } : {}), data: config });
    setSavedId(result.model.id); setSavedRecord({ ...config, ...result.model }); setForm(value => ({ ...value, apiKey: "", credentialRef: String(result.model.credentialRef ?? value.credentialRef ?? "") }));
    if ((image || video) && isDefault) {
      await client.command("save_global_defaults", { defaults: { [video ? "videoModelId" : "imageModelId"]: result.model.id } });
      setDefaultModelId(result.model.id);
    }
    onChanged(); setNotice(modelLabel + "模型配置已保存。");
  });
  const chooseGeneration = (id: string) => { setForm(value => changeGenerationBinding(value, id, matchingImageCapability({ ...value, generationModelId: id }, models, imageCapability))); setError(""); setNotice(""); };
  const chooseEdit = (id: string) => { setForm(value => changeEditBinding(value, id)); setError(""); setNotice(""); };
  const canConnect = Boolean(form.baseUrl.trim() || form.provider === "ollama");
  const numbersValid = Number.isFinite(form.timeout) && form.timeout >= 1 && form.timeout <= 3600 && (image || video || (
    Number.isFinite(form.temperature) && form.temperature >= 0 && form.temperature <= 2 && Number.isInteger(form.maxTokens) && form.maxTokens >= 1 &&
    Number.isFinite(form.retryDelaySeconds) && form.retryDelaySeconds >= 0 && form.retryDelaySeconds <= 3600));
  const canSave = !busy && form.name.trim() && canConnect && (image ? form.generationModelId : form.model).trim() && numbersValid;
  return <div className="ri-model-editor" data-model-kind={video ? "video" : image ? "image" : "text"}>
    <p className="ri-eyebrow">模型服务</p><h2>{savedId ? "编辑" : "接入"}{modelLabel}模型</h2>
    <p className="ri-hint ri-model-kind">{savedId ? "此连接的模型类别保持不变；接入其他类别请新增模型。" : "选择服务提供商后，配置对应的文本、图像或视频模型。"}</p>
    <fieldset className="ri-model-fields" disabled={Boolean(busy)}>
      <div className="ri-form-grid"><label className="ri-field"><span>自定义名称 <b>*</b></span><input autoComplete="off" value={form.name} onChange={event => update({ name: event.target.value })} placeholder={image ? "例如：AI2API 生图" : "例如：AI2API 总结"} /></label>
        <label className="ri-field"><span>服务提供商 <b>*</b></span><select value={form.provider} disabled={Boolean(savedId && (image || video))} onChange={event => changeProvider(event.target.value)}>{choices.map(item => <option value={item.id} key={item.id}>{item.label}</option>)}</select></label></div>
      {!image && !video && form.provider !== "ollama" && form.provider !== "anthropic" ? <label className="ri-field"><span>文本协议</span><select value={form.protocol} onChange={event => update({ protocol: event.target.value as ModelProtocol })}><option value="openai_chat_completions">OpenAI Chat Completions</option><option value="openai_responses">OpenAI Responses</option>{form.protocol === "anthropic_messages" ? <option value="anthropic_messages">Anthropic Messages</option> : null}</select></label> : null}
      {form.provider !== "ollama" ? <label className="ri-field"><span>API Key{savedId ? "（留空保留已保存的密钥）" : ""}</span><input type="password" autoComplete="new-password" value={form.apiKey} onChange={event => update({ apiKey: event.target.value })} placeholder={savedId ? "输入新值可替换；留空不修改" : "填写服务商提供的 API Key"} /></label> : null}
      <label className="ri-field"><span>Base URL <b>*</b></span><input type="text" inputMode="url" value={form.baseUrl} readOnly={video} onChange={event => update({ baseUrl: event.target.value })} placeholder={form.provider === "ollama" ? "http://localhost:11434" : "http://127.0.0.1:8787/v1"} /><small className="ri-hint">实际服务主机：{(() => { try { return new URL(form.baseUrl).host; } catch { return "请填写有效服务地址"; } })()}</small></label>
      {!video && <div className="ri-actions"><button type="button" disabled={Boolean(busy) || !canConnect} onClick={() => void loadModels()}>{busy === "catalog" ? "正在获取…" : image ? "获取图像模型列表" : "获取模型列表"}</button><span className="ri-hint">仅刷新候选，不替换已填写的模型 ID</span></div>}
      {video ? <><label className="ri-field"><span>模型 ID</span><input value="minimax-h3" readOnly /></label>
        <p className="ri-hint">MiniMax H3 包月 · 480p · 5–15 秒。连接测试核对项目权限和零费用报价。</p></> : image ? <><div className="ri-form-grid"><ModelPicker label="文生图模型 ID" required value={form.generationModelId} models={models} onChange={chooseGeneration} placeholder="选择或填写实际文生图模型 ID" />
        <ModelPicker label="图生图模型 ID" value={form.editModelId} models={models} onChange={chooseEdit} placeholder="默认使用相同 ID；也可独立修改" /></div>
        <div className="ri-model-link-state" role="status"><p>{form.editModelFollowsGeneration ? (form.generationModelId && !form.editModelId ? "当前模型仅支持文生图，图生图 ID 保持为空；切换模型后继续自动跟随。" : "图生图 ID 正在跟随文生图：选择或修改文生图时，两者使用完全相同的 ID。") : "图生图 ID 已独立设置：刷新列表或修改文生图不会覆盖它。"}</p>{!form.editModelFollowsGeneration ? <button type="button" onClick={() => { setForm(value => followGenerationBinding(value, selectedImageCapability)); setNotice(""); }}>恢复跟随文生图 ID</button> : <p className="ri-hint">直接修改图生图 ID 即可独立设置；不会自动添加任何后缀。</p>}</div>
        <p className="ri-hint">分别绑定服务商的文生图和图生图模型。连接测试不会生成图片。</p>
      </> : <><ModelPicker label="模型 ID" required value={form.model} models={models} onChange={id => {
        const next = inferModelCapability(form.provider, id, form.protocol);
        update({ model: id, ...(!next.reasoningOptions.includes(form.reasoning) ? { reasoning: "default" } : {}) });
      }} placeholder="选择或填写实际文本模型 ID" />
        <section className="ri-model-text-settings"><h3>文本参数</h3><label className="ri-field"><span>思考深度</span><select value={form.reasoning} disabled={!capability.reasoningSupported} onChange={event => update({ reasoning: event.target.value as ReasoningSelection })}>{capability.reasoningOptions.map(option => <option key={option} value={option}>{reasoningLabels[option]}</option>)}</select></label>
          {capability.reasoningSupported && capability.reasoningHint ? <p className="ri-hint">{capability.reasoningHint}</p> : null}
          {!capability.reasoningSupported ? <p className="ri-hint">当前模型未识别到可配置的思考深度，保持模型默认行为。</p> : null}
          <div className="ri-form-grid"><label className="ri-field"><span>Temperature</span><input type="number" min={0} max={2} step={0.1} value={form.temperature} onChange={event => update({ temperature: Number(event.target.value) })} /></label><label className="ri-field"><span>Max Tokens</span><input type="number" min={1} step={1} value={form.maxTokens} onChange={event => update({ maxTokens: Number(event.target.value) })} /></label></div>
        </section></>}
      {!video && <div className="ri-form-grid"><label className="ri-field"><span>超时（秒）</span><input type="number" min={1} max={3600} value={form.timeout} onChange={event => update({ timeout: Number(event.target.value) })} /></label>{!image ? <label className="ri-field"><span>重试间隔（秒）</span><input type="number" min={0} max={3600} value={form.retryDelaySeconds} onChange={event => update({ retryDelaySeconds: Number(event.target.value) })} /></label> : null}</div>}
      {image || video ? <label className="ri-check"><input type="checkbox" checked={isDefault} disabled={Boolean(savedId && savedId === defaultModelId)} onChange={event => setIsDefault(event.target.checked)} />{savedId && savedId === defaultModelId ? "当前默认" + modelLabel + "模型" : "设为默认" + modelLabel + "模型"}</label> : null}
      {!image && !video && savedId && <div className="ri-actions">
        <button type="button" onClick={() => void testVision()}>{busy === "vision" ? "正在测试识图…" : "测试识图"}</button>
        <span className="ri-hint">使用已保存的连接和合成测试图</span>
      </div>}
    </fieldset>
    <Notice error>{error}</Notice><Notice>{notice}</Notice>
    <ImageErrorDetails value={connectionError} /><footer className="ri-actions"><button type="button" disabled={Boolean(busy) || !canConnect} onClick={() => void run("test", async () => { const result = await client.command<{ success: boolean; message: string; latencyMs: number; errorDetail?: unknown }>("test_ai_connection", { config }); setConnectionError(result.errorDetail ?? null); if (!result.success) throw new Error(result.message); setNotice(`${result.message} · ${result.latencyMs}ms`); })}>{busy === "test" ? "正在测试…" : "测试连接"}</button><button type="button" className="ri-primary" disabled={!canSave} onClick={() => void save()}>{busy === "save" ? "正在保存…" : "保存模型"}</button></footer>
  </div>;
}
import { ImageErrorDetails } from "./image-recovery";
