import { useEffect, useState } from "react";
import type { ListeningSnapshot, TtsModelStatus } from "@renovel/contracts/listening";
import { listening, request } from "./client";
import { Voices } from "./voices";

const labels: Record<string, string> = { absent: "未安装", downloading: "下载中", verifying: "校验中", installing: "安装并检查语音", ready: "已安装", error: "需要重试" };
const size = (bytes: number) => `${(bytes / 1048576).toFixed(1)} MiB`;
export type ModelAction = (action: () => Promise<unknown>) => Promise<void>;

export function Models({ snapshot, onClose, onChanged }: { snapshot: ListeningSnapshot | null; onClose(): void; onChanged(): void }) {
  const [models, setModels] = useState<TtsModelStatus[]>([]);
  const [error, setError] = useState("");
  const [voiceModel, setVoiceModel] = useState<string | null>(null);
  useEffect(() => {
    let alive = true;
    const load = async () => {
      try { const value = await listening.models(); if (alive) setModels(value); }
      catch (e) { if (alive) setError(String(e)); }
    };
    void load(); const timer = setInterval(load, 700);
    return () => { alive = false; clearInterval(timer); };
  }, []);
  const run: ModelAction = async action => {
    try { setError(""); await action(); onChanged(); setModels(await listening.models()); }
    catch (e) { setError(e instanceof Error ? e.message : String(e)); }
  };
  const close = () => {
    if (snapshot?.preview) void run(() => listening.command({ action: "stop" }));
    onClose();
  };
  const selectedModel = models.find(model => model.manifest.id === voiceModel);
  return <div className="rl-modal-mask">
    {selectedModel ? <Voices model={selectedModel.manifest} snapshot={snapshot} error={error} run={run} onBack={() => setVoiceModel(null)} /> :
      <section className="rl-modal" role="dialog" aria-modal="true" aria-label="音色与模型">
        <header><div><h2>音色与模型</h2><p>本地合成 · 中文朗读</p></div><button onClick={close} aria-label="关闭音色与模型">关闭</button></header>
        <div className="rl-modal-content">
          <p className="rl-hint">模型下载一次，应用更新后继续使用。试听会暂停听书，并保留原位置。</p>
          <label className="rl-field rl-buffer-setting">提前合成段数
            <select aria-label="提前合成段数" value={snapshot?.prefetchSegments ?? 3} onChange={event => void run(() => listening.command({ action: "prefetch", segments: Number(event.target.value) }))}>
              {[1, 2, 3, 4, 6, 8].map(count => <option key={count} value={count}>{count} 段{count === 3 ? "（默认）" : ""}</option>)}
            </select>
          </label>
          <p className="rl-hint">边播放边准备后续正文；段数越多，使用的音频缓存越多。</p>
          {error && <p className="rl-error" role="alert">{error}</p>}
          {models.map(model => <ModelCard key={model.manifest.id} model={model} snapshot={snapshot} run={run} choose={() => setVoiceModel(model.manifest.id)} />)}
        </div>
      </section>}
  </div>;
}

function ModelCard({ model, snapshot, run, choose }: { model: TtsModelStatus; snapshot: ListeningSnapshot | null; run: ModelAction; choose(): void }) {
  const item = model.manifest;
  const [deleting, setDeleting] = useState(false);
  const busy = ["downloading", "verifying", "installing"].includes(model.state);
  const currentModel = snapshot?.modelId === item.id;
  const voice = item.voices.find(value => value.id === (currentModel ? snapshot.speakerId : item.defaultSpeakerId)) ?? item.voices[0];
  const selected = currentModel && !snapshot?.preview;
  return <article className="rl-model-card">
    <div className="rl-model-heading"><h3>{item.name}</h3><span>{labels[model.state] ?? model.state}</span></div>
    <p>{item.resourceTier} · {item.voices.length} 种中文音色</p>
    <p className="rl-hint">{item.family === "kokoro" ? "INT8 与标准版使用同一组音色。可试听比较，并收藏喜欢的声音。" : item.voices[0].description}</p>
    <p className="rl-hint">下载 {size(item.downloadBytes)} · 安装空间预留 {size(item.installedBytes)}<br />版本 {item.revision} · 许可 {item.license}</p>
    <button className="rl-source-link" onClick={() => void run(() => request("listening_open_source", { modelId: item.id }))}>官方介绍 ↗</button>
    {busy && <><progress max={item.downloadBytes} value={model.receivedBytes} aria-label={`${item.name}下载进度`} /><p className="rl-hint">{labels[model.state]} · {size(model.receivedBytes)} / {size(item.downloadBytes)}</p></>}
    {model.error && <p className="rl-error" role="alert">{model.error}</p>}
    {model.state === "ready" ? <>
      <div className="rl-voice-summary"><div><strong>{voice.name}</strong><small>{voice.sourceName}</small></div><button onClick={choose}>挑选音色</button></div>
      <div className="rl-actions">
        <button onClick={() => void run(() => listening.command({ action: "preview", modelId: item.id, speakerId: voice.id }))}>试听</button>
        <button className="rl-primary" disabled={selected} onClick={() => void run(() => listening.command({ action: "voice", modelId: item.id, speakerId: voice.id }))}>{selected ? "正在使用" : "使用此音色"}</button>
      </div>
      <div className="rl-actions"><button onClick={() => void run(() => listening.model("repair", item.id))}>检查并修复</button><button disabled={currentModel} onClick={() => setDeleting(true)}>删除模型</button></div>
      {deleting && <div className="rl-delete"><p>删除此模型后，再次使用需要重新下载。</p><div className="rl-actions"><button onClick={() => void run(async () => { await listening.model("delete", item.id); setDeleting(false); })}>确认删除</button><button onClick={() => setDeleting(false)}>取消</button></div></div>}
    </> : <div className="rl-actions">{busy ? <button onClick={() => void run(() => listening.model("cancel", item.id))}>取消下载</button> : <button className="rl-primary" onClick={() => void run(() => listening.model("install", item.id))}>{model.state === "error" ? "重试下载" : "下载并安装"}</button>}</div>}
  </article>;
}
