import { useEffect, useRef, useState } from "react";
import { createRequestId } from "../request-id";
import { AssetImage, Empty, Notice, Pager } from "./components";
import { ImageStyleSelector, PromptModelSelector } from "./generation-settings";
import type { IllustrationClient } from "./client";
import type { Scene, StyleId, Workspace } from "./types";

type Mode = "t2v" | "i2v";
type Frame = { kind: "scene_asset" | "upload"; id: string };
type VideoInput = {
  sceneId: string; sceneRevision: string; mode: Mode; durationSeconds: number; aspectRatio: string;
  styleId: StyleId | null; participantCharacterIds: string[]; firstFrame: Frame | null;
  userInstructions: string; promptModelId: string | null; promptTemplateId: string | null; videoModelId: string | null;
};
type Draft = { id: string; effectivePrompt: string; input: VideoInput };
type DraftState = { input: VideoInput; prompt: string; draftId: string | null; draftedFor: string };
type VideoJob = {
  id: string; sceneId: string; status: string; revision: number; providerRequestId?: string; blobHash?: string;
  error?: string; input: { request: { input: VideoInput; prompt: string }; modelName: string; chapterTitle?: string; categoryName?: string };
};
type Choice = { id: string; name: string; modelKind?: string; provider?: string };
type Defaults = { videoModelId?: string; videoPromptTemplateId?: string };

const labels: Record<string, string> = {
  queued: "等待提交", uploading: "上传首帧", waiting_slot: "等待包月名额", submitting: "提交中",
  polling: "LinSeek 排队或生成中", downloading: "保存成片", succeeded: "已完成",
  failed: "生成失败", cancelled: "已取消", unknown: "提交结果待核对", paused: "待恢复",
  download_failed: "成片保存失败",
};
const recoverable = new Set(["unknown", "paused", "download_failed"]);
const cancellable = new Set(["queued", "uploading", "waiting_slot"]);
const api = (project: string, route: string) => "/api/projects/" + encodeURIComponent(project) + "/videos" + route;
const errorText = (error: unknown) => error instanceof Error ? error.message : String(error);

function videoDraftKey(project: string, scene: Scene, mode: Mode): string {
  return ["renovel.scene-video.v1", project, scene.id, scene.source.summaryRevisionId, mode].join(".");
}

function loadDraft(project: string, scene: Scene, mode: Mode): DraftState {
  try {
    const raw = localStorage.getItem(videoDraftKey(project, scene, mode));
    if (raw) return JSON.parse(raw) as DraftState;
  } catch { /* Private browsing can disable local draft persistence. */ }
  return {
    prompt: "", draftId: null, draftedFor: "",
    input: {
      sceneId: scene.id, sceneRevision: scene.source.summaryRevisionId, mode,
      durationSeconds: 5, aspectRatio: "16:9", styleId: mode === "t2v" ? "photorealistic" : null,
      participantCharacterIds: scene.draft?.charactersConfirmed ? scene.draft.characterIds : scene.candidateCharacterIds,
      firstFrame: null, userInstructions: "", promptModelId: null, promptTemplateId: null, videoModelId: null,
    },
  };
}

export function VideoPanel({ project, scene, title, workspace, client, reused }: {
  project: string; scene: Scene; title: string; workspace: Workspace; client: IllustrationClient;
  reused?: { input: VideoInput; prompt: string };
}) {
  const [draft, setDraft] = useState(() => {
    if (reused && reused.input.sceneRevision === scene.source.summaryRevisionId) {
      return { ...reused, draftId: null, draftedFor: JSON.stringify(reused.input) };
    }
    return loadDraft(project, scene, "t2v");
  });
  const [catalog, setCatalog] = useState<{ models: Choice[]; templates: Choice[]; defaults: Defaults }>({ models: [], templates: [], defaults: {} });
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(1);
  const [history, setHistory] = useState<Draft[] | null>(null);
  const [refresh, setRefresh] = useState(0);
  const [uploadedPreview, setUploadedPreview] = useState("");
  const command = useRef(false);
  const input = draft.input;
  const inputKey = JSON.stringify(input);
  const keyRef = useRef(inputKey);
  keyRef.current = inputKey;
  const selectedAssets = workspace.assets.filter(asset => asset.purpose === "scene" && asset.targetId === scene.id && asset.byteLen <= 20 * 1024 * 1024);
  const selectedAsset = input.firstFrame?.kind === "scene_asset" ? selectedAssets.find(asset => asset.id === input.firstFrame?.id) : undefined;
  const eligible = new Set([...scene.candidateCharacterIds, ...(scene.draft?.characterIds ?? [])]);
  const characters = workspace.characterIndex.filter(character => eligible.has(character.id));
  const matches = characters.filter(character => [character.name, ...character.aliases].some(name => name.toLowerCase().includes(query.trim().toLowerCase())));
  const selectedModel = input.videoModelId ?? catalog.defaults.videoModelId;
  const canDraft = input.mode === "t2v" || Boolean(selectedAsset || input.firstFrame?.kind === "upload");
  const stale = Boolean(draft.prompt && draft.draftedFor !== inputKey);

  useEffect(() => {
    try { localStorage.setItem(videoDraftKey(project, scene, draft.input.mode), JSON.stringify(draft)); } catch { /* The current draft stays in memory. */ }
  }, [project, scene, draft]);
  useEffect(() => {
    let active = true;
    void Promise.all([
      client.command<{ models: Choice[] }>("list_ai_models"),
      client.command<{ templates: Choice[] }>("list_video_prompt_templates"),
      client.command<{ defaults: Defaults }>("get_global_defaults"),
    ]).then(([models, templates, defaults]) => {
      if (active) setCatalog({ models: models.models ?? [], templates: templates.templates ?? [], defaults: defaults.defaults });
    }).catch(reason => { if (active) setError(errorText(reason)); });
    return () => { active = false; };
  }, [client]);

  const uploadId = input.firstFrame?.kind === "upload" ? input.firstFrame.id : "";
  useEffect(() => {
    let active = true;
    setUploadedPreview("");
    if (uploadId) {
      void client.command<string>("video_media_url", { path: api(project, "/frames/" + uploadId + "/content") })
        .then(url => { if (active) setUploadedPreview(url); }).catch(reason => { if (active) setError(errorText(reason)); });
    }
    return () => { active = false; };
  }, [client, project, uploadId]);

  const patch = (value: Partial<VideoInput>) => setDraft(current => ({ ...current, input: { ...current.input, ...value } }));
  const run = async (name: string, operation: () => Promise<void>) => {
    if (command.current) return;
    command.current = true;
    setBusy(name); setError(""); setNotice("");
    try { await operation(); } catch (reason) { setError(errorText(reason)); }
    finally { command.current = false; setBusy(""); }
  };
  const save = async (prompt?: string) => {
    const result = await client.request<Draft>("POST", api(project, "/drafts"), { input, effectivePrompt: prompt });
    if (keyRef.current === inputKey) {
      setDraft({ input, prompt: result.effectivePrompt, draftId: result.id, draftedFor: inputKey });
      setNotice(prompt === undefined ? "提示词已起草，可以编辑后生成。" : "已保存提示词。");
    } else {
      setNotice("输入已更新，返回的提示词已保存在历史中。");
    }
    setHistory(null);
  };
  const generate = async () => {
    const body = { input, prompt: draft.prompt, draftId: draft.draftId };
    const pendingKey = videoDraftKey(project, scene, input.mode) + ".pending";
    const intent = JSON.stringify(body);
    let requestId = createRequestId();
    try {
      const pending = JSON.parse(localStorage.getItem(pendingKey) ?? "null");
      if (pending?.intent === intent) requestId = pending.requestId;
      localStorage.setItem(pendingKey, JSON.stringify({ requestId, intent }));
    } catch { /* The backend still deduplicates within this request. */ }
    await client.request<VideoJob>("POST", api(project, "/jobs"), { ...body, requestId });
    try { localStorage.removeItem(pendingKey); } catch { /* The persisted request remains safe to replay. */ }
    setRefresh(value => value + 1);
    setNotice("视频任务已加入后台。");
  };
  const applyHistory = (saved: { input: VideoInput; prompt: string; draftId?: string }) => {
    if (saved.input.sceneRevision !== scene.source.summaryRevisionId) {
      setError("场景识别结果已更新，请根据当前场景重新起草。");
      return;
    }
    setDraft({ input: saved.input, prompt: saved.prompt, draftId: saved.draftId ?? null, draftedFor: JSON.stringify(saved.input) });
    setHistory(null);
  };

  const videoModels = catalog.models.filter(model => model.modelKind === "video");
  const selectedDefaultModel = videoModels.find(model => model.id === catalog.defaults.videoModelId);
  return <section className="ri-video-panel">
    <header><p className="ri-eyebrow">场景视频</p><h2>{title}</h2></header>
    <div className="ri-mode-selector ri-tabs" aria-label="视频生成模式">
      {(["t2v", "i2v"] as const).map(mode => <button type="button" key={mode} aria-pressed={input.mode === mode}
        className={input.mode === mode ? "ri-active" : ""} disabled={Boolean(busy)}
        onClick={() => { setDraft(loadDraft(project, scene, mode)); setHistory(null); }}>{mode === "t2v" ? "文生视频" : "图生视频"}</button>)}
    </div>
    <div className="ri-video-specs">
      <label className="ri-field"><span>视频模型</span><select value={input.videoModelId ?? ""} onChange={event => patch({ videoModelId: event.target.value || null })}>
        <option value="">{selectedDefaultModel ? "默认 · " + selectedDefaultModel.name : "使用默认视频模型"}</option>
        {videoModels.map(model => <option key={model.id} value={model.id}>{model.name}</option>)}
      </select></label>
      <label className="ri-field"><span>画面比例</span><select value={input.aspectRatio} onChange={event => patch({ aspectRatio: event.target.value })}>
        {["16:9","9:16","1:1"].map(ratio => <option key={ratio}>{ratio}</option>)}
      </select></label>
      <label className="ri-field"><span>分辨率</span><select value="480p" disabled><option>480p</option></select></label>
      <label className="ri-field"><span>时长</span><select value={input.durationSeconds} onChange={event => patch({ durationSeconds: Number(event.target.value) })}>
        {Array.from({ length: 11 }, (_, index) => index + 5).map(seconds => <option key={seconds} value={seconds}>{seconds} 秒</option>)}
      </select></label>
    </div>
    {!selectedModel && <p className="ri-hint">到模型管理接入「LinSeek 视频」并设置默认视频模型。</p>}
    <PromptModelSelector value={input.promptModelId ?? ""} options={catalog.models.filter(model => model.modelKind === "text")} onChange={id => patch({ promptModelId: id || null })} />
    <label className="ri-field"><span>视频提示词模板</span><select value={input.promptTemplateId ?? ""} onChange={event => patch({ promptTemplateId: event.target.value || null })}>
      <option value="">{catalog.defaults.videoPromptTemplateId ? "使用默认视频提示词模板" : "通用场景视频"}</option>
      {catalog.templates.map(template => <option key={template.id} value={template.id}>{template.name}</option>)}
    </select></label>
    {input.mode === "t2v"
      ? <ImageStyleSelector selected={input.styleId ? [input.styleId] : []} onChange={value => patch({ styleId: value[0] })} />
      : <fieldset className="ri-video-frame"><legend>首帧图片</legend>
        <label className="ri-field"><span>从当前场景插图选择</span><select value={selectedAsset?.id ?? ""} onChange={event => patch({ firstFrame: event.target.value ? { kind: "scene_asset", id: event.target.value } : null })}>
          <option value="">{selectedAssets.length ? "选择一张场景插图" : "当前场景暂无可用插图"}</option>
          {selectedAssets.map((asset, index) => <option key={asset.id} value={asset.id}>{"插图 " + (index + 1) + " · " + asset.width + " × " + asset.height}</option>)}
        </select></label>
        <div className="ri-actions"><button type="button" disabled={Boolean(busy)} onClick={() => void run("upload", async () => {
          const uploaded = await client.command<{ id: string } | null>("upload_video_frame", { path: api(project, "/frames/" + encodeURIComponent(scene.id)) });
          if (uploaded) patch({ firstFrame: { kind: "upload", id: uploaded.id } });
        })}>{busy === "upload" ? "上传中…" : "上传首帧"}</button>
          {input.firstFrame && <button type="button" onClick={() => patch({ firstFrame: null })}>移除首帧</button>}
        </div>
        {selectedAsset && <AssetImage asset={selectedAsset} client={client} thumbnail label="所选场景插图首帧" />}
        {uploadedPreview && <img className="ri-video-frame-preview" src={uploadedPreview} alt="上传的首帧图片" />}
      </fieldset>}
    <fieldset className="ri-video-characters"><legend>场景中的角色</legend>
      <div className="ri-search"><input aria-label="搜索本场景角色" placeholder="搜索本场景角色" value={query} onChange={event => { setQuery(event.target.value); setPage(1); }} /></div>
      <div className="ri-actions">{characters.filter(character => input.participantCharacterIds.includes(character.id)).map(character =>
        <button key={character.id} type="button" aria-label={"移除角色 " + character.name} onClick={() => patch({
          participantCharacterIds: input.participantCharacterIds.filter(id => id !== character.id),
        })}>{character.name} ×</button>)}</div>
      {matches.slice((page-1)*5,page*5).map(character => <label key={character.id} className="ri-check"><input type="checkbox"
        checked={input.participantCharacterIds.includes(character.id)} onChange={event => patch({
          participantCharacterIds: event.target.checked ? [...input.participantCharacterIds,character.id] : input.participantCharacterIds.filter(id => id !== character.id),
        })} />{character.name}</label>)}
      {matches.length > 5 && <Pager page={page} totalPages={Math.ceil(matches.length/5)} total={matches.length} onChange={setPage} />}
      {!matches.length && <p className="ri-hint">没有匹配角色。</p>}
    </fieldset>
    <label className="ri-field"><span>生成要求（可选）</span><textarea value={input.userInstructions} maxLength={8000} placeholder="补充动作、运镜、服饰或声音要求"
      onChange={event => patch({ userInstructions: event.target.value })} /></label>
    <div className="ri-actions">
      <button type="button" disabled={Boolean(busy) || !canDraft} onClick={() => void run("draft", () => save())}>{busy === "draft" ? "正在起草…" : "生成提示词"}</button>
      <button type="button" disabled={Boolean(busy)} onClick={() => void run("history", async () => {
        setHistory(await client.request<Draft[]>("GET", api(project, "/scenes/" + encodeURIComponent(scene.id) + "/drafts")));
      })}>历史提示词</button>
    </div>
    {history && <section className="ri-prompt-history"><div className="ri-section-heading"><h3>历史提示词</h3><button type="button" onClick={() => setHistory(null)}>收起</button></div>
      {history.length ? history.map(saved => <article key={saved.id}>
        <p className="ri-hint">{saved.input.durationSeconds} 秒 · {saved.input.aspectRatio} · {saved.input.mode === "t2v" ? "文生视频" : "图生视频"}</p>
        <p>{saved.effectivePrompt.slice(0,120)}</p>
        <button type="button" onClick={() => applyHistory({ input:saved.input,prompt:saved.effectivePrompt,draftId:saved.id })}>载入此版</button>
      </article>) : <p className="ri-hint">还没有保存的提示词。</p>}
    </section>}
    <label className="ri-field"><span>视频提示词</span><textarea rows={5} maxLength={8000} value={draft.prompt} placeholder="起草或手写可提交的镜头提示词"
      onChange={event => { const prompt = event.target.value; setDraft(current => ({ ...current, prompt, draftId: current.draftedFor === inputKey ? current.draftId : null, draftedFor: inputKey })); }} /></label>
    {stale && <Notice>生成条件已变化，请重新起草或核对并编辑提示词。</Notice>}
    <div className="ri-actions">
      <button type="button" disabled={Boolean(busy) || !canDraft || !draft.prompt.trim()} onClick={() => void run("save", () => save(draft.prompt))}>保存提示词</button>
      <button type="button" className="ri-primary" disabled={Boolean(busy) || !canDraft || !selectedModel || stale || !draft.prompt.trim()}
        onClick={() => void run("generate", generate)}>{busy === "generate" ? "提交中…" : "生成场景视频"}</button>
    </div>
    <Notice error>{error}</Notice><Notice>{notice}</Notice>
    <VideoRecords key={scene.id} client={client} project={project} sceneId={scene.id} refresh={refresh}
      onReuse={job => applyHistory({ input:job.input.request.input,prompt:job.input.request.prompt })} />
  </section>;
}

export function VideoRecords({ client, project, sceneId, refresh = 0, assetsOnly, onReuse, onOpenScene }: {
  client: IllustrationClient; project: string; sceneId?: string; refresh?: number; assetsOnly?: boolean;
  onReuse?: (job: VideoJob) => void; onOpenScene?: (sceneId: string, reused: { input: VideoInput; prompt: string }) => void;
}) {
  const [jobs, setJobs] = useState<VideoJob[]>([]);
  const [selected, setSelected] = useState<{ id: string; url: string } | null>(null);
  const [error, setError] = useState("");
  const [readError, setReadError] = useState("");
  const [pending, setPending] = useState("");
  const [page, setPage] = useState(1);
  useEffect(() => {
    let active = true;
    let timer = 0;
    const read = async () => {
      try {
        if (!document.hidden) {
          const result = await client.request<VideoJob[]>("GET", api(project, "/jobs" + (sceneId ? "?sceneId=" + encodeURIComponent(sceneId) : "")));
          if (active) {
            setJobs(previous => {
              const current = new Map(previous.map(job => [job.id,job]));
              return result.map(job => (current.get(job.id)?.revision ?? 0) > job.revision ? current.get(job.id)! : job);
            });
            setReadError("");
          }
        }
      } catch (reason) { if (active) setReadError(errorText(reason)); }
      if (active) timer = window.setTimeout(() => void read(),5000);
    };
    void read();
    return () => { active = false; window.clearTimeout(timer); };
  }, [client, project, sceneId, refresh]);
  const action = async (job: VideoJob, operation: () => Promise<void>) => {
    if (pending) return;
    setPending(job.id); setError("");
    try { await operation(); } catch (reason) { setError(errorText(reason)); } finally { setPending(""); }
  };
  const mutate = (job: VideoJob, operation: string) => action(job, async () => {
    const saved = await client.request<VideoJob>("POST", api(project, "/jobs/" + job.id + "/" + operation));
    setJobs(previous => previous.map(item => item.id === saved.id ? saved : item));
  });
  const visible = assetsOnly ? jobs.filter(job => job.blobHash) : jobs;
  const pages = Math.max(1, Math.ceil(visible.length/5));
  const currentPage = Math.min(page,pages);
  return <section className="ri-video-records">
    {sceneId && <h3>场景视频记录</h3>}
    <Notice error>{error || readError}</Notice>
    {!visible.length && <Empty title={assetsOnly ? "暂无已保存视频" : "暂无视频任务"}>场景视频生成后会显示在这里。</Empty>}
    {visible.slice((currentPage-1)*5,currentPage*5).map(job => <article className="ri-video-job" key={job.id}>
      <strong>{job.input.chapterTitle ?? "场景视频"}{job.input.categoryName ? " · " + job.input.categoryName : ""}</strong>
      <p className="ri-hint">{labels[job.status] ?? job.status} · {job.input.request.input.durationSeconds} 秒 · {job.input.request.input.aspectRatio} · 480p</p>
      {job.error && <Notice error>{job.error}{job.providerRequestId ? " · " + job.providerRequestId : ""}</Notice>}
      <div className="ri-actions">
        {job.blobHash && <><button type="button" disabled={Boolean(pending)} onClick={() => void action(job, async () => {
          const url = await client.command<string>("video_media_url", { path: api(project, "/jobs/" + job.id + "/content") });
          setSelected({ id: job.id, url });
        })}>播放视频</button>
        <button type="button" disabled={Boolean(pending)} onClick={() => void action(job, async () => {
          await client.command("save_video_asset", { projectId: project, jobId: job.id });
        })}>下载 MP4</button></>}
        {recoverable.has(job.status) && <button type="button" disabled={Boolean(pending)} onClick={() => void mutate(job, "recover")}>{job.status === "download_failed" ? "重新保存成片" : "恢复任务"}</button>}
        {cancellable.has(job.status) && <button type="button" disabled={Boolean(pending)} onClick={() => void mutate(job, "cancel")}>取消等待</button>}
        {onReuse && <button type="button" onClick={() => onReuse(job)}>复用提示词</button>}
        {onOpenScene && <button type="button" onClick={() => onOpenScene(job.sceneId, { input:job.input.request.input,prompt:job.input.request.prompt })}>打开场景</button>}
      </div>
      {selected?.id === job.id && <div className="ri-video-player"><video src={selected.url} controls playsInline preload="metadata" onError={() => setError("无法播放视频，可以尝试下载成片。")} />
        <button type="button" onClick={() => setSelected(null)}>关闭播放</button>
      </div>}
    </article>)}
    {pages > 1 && <Pager page={currentPage} totalPages={pages} total={visible.length} onChange={setPage} />}
  </section>;
}
