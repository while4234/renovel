import { useEffect, useMemo, useRef, useState } from "react";
import { createRequestId } from "../request-id";
import { AssetImage, Empty, Notice, Pager } from "./components";
import { ImageStyleSelector, PromptModelSelector } from "./generation-settings";
import { resolveCharacterId } from "./state";
import type { IllustrationClient } from "./client";
import type { Capabilities, ImageAsset, Scene, StyleId, Workspace } from "./types";

export const VIDEO_JOBS_CHANGED = "renovel:video-jobs-changed";
export const videoApi = (project: string, path: string) => "/api/projects/" + encodeURIComponent(project) + "/videos" + path;
const errorText = (reason: unknown) => reason instanceof Error ? reason.message : String(reason);
type Source = { kind: "custom" } | { kind: "scene"; sceneId: string; sceneRevision: string };
type Portrait = { characterId: string; assetId: string };
type Input = {
  source: Source; plot: string; portraits: Portrait[]; firstFrameAssetId: string | null;
  promptModelId: string | null; firstFrameTemplateId: string | null; videoTemplateId: string | null;
  visionModelId?: string | null;
  imageModelId: string | null; imageSize: string | null; imageResolution: string | null; styleId: StyleId;
  unknownStyleConfirmed: boolean; videoModelId: string | null; durationSeconds: number; aspectRatio: string;
};
type Draft = { id: string; input: Input; firstFramePrompt: string; videoPrompt: string };
type Observation = { id: string; assetId: string; modelId: string; modelRevision: number; description: string };
type Form = { input: Input; firstFramePrompt: string; videoPrompt: string; draftId: string | null; draftedFor: string; observation?: Observation };
type Operation = "frame_only" | "video_only" | "chain";
type FeedbackLocation = "form" | "frame" | "draft" | "submit";
type Feedback = { location: FeedbackLocation; message: string; error?: boolean };
type Choice = { id: string; name: string; modelKind?: string; provider?: string };
type Defaults = { imageModelId?: string; videoModelId?: string; illustrationPromptModelId?: string; visionModelId?: string; illustrationPromptTemplateId?: string; videoPromptTemplateId?: string };
type Catalog = { models: Choice[]; templates: Choice[]; defaults: Defaults };
export type ComposerReuse = Partial<Form>;

function scenePortraits(portraits: Portrait[], allowed: Set<string>, redirects?: Record<string, string>): Portrait[] {
  const seen = new Set<string>();
  return portraits.flatMap(portrait => {
    const characterId = resolveCharacterId(portrait.characterId, redirects);
    if (!allowed.has(characterId) || seen.has(characterId)) return [];
    seen.add(characterId);
    return [characterId === portrait.characterId ? portrait : { ...portrait, characterId }];
  });
}

function readLocal<T>(key: string): T | null {
  try { return JSON.parse(localStorage.getItem(key) ?? "null") as T | null; } catch { return null; }
}
function writeLocal(key: string, value: unknown) {
  try { localStorage.setItem(key, JSON.stringify(value)); } catch { /* The mounted form still retains the draft. */ }
}

function SelectChoice({ label, value, choices, defaultId, onChange }: {
  label: string; value: string | null; choices: Choice[]; defaultId?: string; onChange: (value: string | null) => void;
}) {
  const fallback = choices.find(item => item.id === defaultId);
  return <label className="ri-field"><span>{label}</span><select value={value ?? ""} onChange={event => onChange(event.target.value || null)}>
    <option value="">{fallback ? "默认 · " + fallback.name : "使用默认配置"}</option>
    {choices.map(choice => <option key={choice.id} value={choice.id}>{choice.name}</option>)}
  </select></label>;
}

export function FirstFrameLibrary({ project, client, selectedId, onSelect, onDeleted, refresh = 0 }: {
  project: string; client: IllustrationClient; selectedId?: string | null; onSelect?: (frame: ImageAsset) => void;
  onDeleted?: (id: string) => void; refresh?: number;
}) {
  const [frames, setFrames] = useState<ImageAsset[] | null>(null);
  const [error, setError] = useState("");
  const [confirm, setConfirm] = useState("");
  const [busy, setBusy] = useState(false);
  const [page, setPage] = useState(1);
  const [reload, setReload] = useState(0);
  useEffect(() => {
    let active = true;
    void client.request<ImageAsset[]>("GET", videoApi(project, "/first-frames")).then(value => {
      if (active) { setFrames(value); setError(""); }
    }).catch(reason => { if (active) setError(errorText(reason)); });
    return () => { active = false; };
  }, [client, project, refresh, reload]);
  const remove = async (id: string) => {
    if (busy) return;
    setBusy(true);
    try {
      const result = await client.request<{ deleted: boolean }>("DELETE", videoApi(project, "/first-frames/" + id));
      if (!result.deleted) throw new Error("未收到首帧删除确认");
      setFrames(current => current?.filter(frame => frame.id !== id) ?? []);
      setConfirm("");
      setError("");
      onDeleted?.(id);
    } catch (reason) { setError(errorText(reason)); }
    finally { setBusy(false); }
  };
  const count = frames?.length ?? 0, pages = Math.max(1, Math.ceil(count / 6)), current = Math.min(page, pages);
  return <section className="ri-video-frames" aria-label="首帧资产库">
    <div className="ri-section-heading"><h3>首帧资产库</h3><button type="button" onClick={() => setReload(value => value + 1)}>刷新首帧</button></div>
    <Notice error>{error}</Notice>
    {!frames && !error && <p role="status">正在读取首帧…</p>}
    {frames?.length === 0 && <Empty title="暂无首帧">可上传图片，或生成一张首帧后在此复用。</Empty>}
    <div className="ri-video-frame-grid">{frames?.slice((current - 1) * 6, current * 6).map(frame => <article key={frame.id} className="ri-video-job">
      <AssetImage asset={frame} client={client} thumbnail label="视频首帧" />
      <p className="ri-hint">{frame.width} × {frame.height}</p>
      <div className="ri-actions">
        {onSelect && <button type="button" aria-pressed={selectedId === frame.id} disabled={selectedId === frame.id || busy || frame.byteLen > 20 * 1024 * 1024} onClick={() => onSelect(frame)}>
          {selectedId === frame.id ? "已选首帧" : "使用这张首帧"}
        </button>}
        {confirm === frame.id ? <>
          <button type="button" disabled={busy} onClick={() => void remove(frame.id)}>确认删除首帧</button>
          <button type="button" disabled={busy} onClick={() => setConfirm("")}>取消</button>
        </> : <button type="button" disabled={busy} onClick={() => setConfirm(frame.id)}>删除首帧</button>}
      </div>
    </article>)}</div>
    {pages > 1 && <Pager page={current} totalPages={pages} total={count} onChange={setPage} />}
  </section>;
}

export function VideoComposer({ project, scene, title, workspace, client, reused, onOpenRecords }: {
  project: string; scene?: Scene; title: string; workspace: Workspace; client: IllustrationClient;
  reused?: ComposerReuse; onOpenRecords: () => void;
}) {
  const sourceKey = ["renovel.video-composer.v1", project, scene?.id ?? "custom", scene?.source.summaryRevisionId ?? ""].join(".");
  const [form, setForm] = useState<Form>(() => {
    const defaults: Form = { input: {
      source: scene ? { kind: "scene", sceneId: scene.id, sceneRevision: scene.source.summaryRevisionId } : { kind: "custom" },
      plot: "", portraits: [], firstFrameAssetId: null, imageModelId: null, imageSize: null, imageResolution: null,
      styleId: "japanese_anime", unknownStyleConfirmed: false, durationSeconds: 5, aspectRatio: "16:9",
      promptModelId: null, firstFrameTemplateId: null, videoTemplateId: null, videoModelId: null,
    }, firstFramePrompt: "", videoPrompt: "", draftId: null, draftedFor: "" };
    return reused ? { ...defaults, ...reused } : readLocal<Form>(sourceKey) ?? defaults;
  });
  const [catalog, setCatalog] = useState<Catalog>({ models: [], templates: [], defaults: {} });
  const [capability, setCapability] = useState<Capabilities | null>(null);
  const [capabilityError, setCapabilityError] = useState("");
  const [selected, setSelected] = useState<ImageAsset | null>(null);
  const [library, setLibrary] = useState(false);
  const [drafts, setDrafts] = useState<Draft[] | null>(null);
  const [busy, setBusy] = useState("");
  const [error, setError] = useState("");
  const [feedback, setFeedback] = useState<Feedback | null>(null);
  const [characterId, setCharacterId] = useState("");
  const inFlight = useRef(false);
  const redirects = workspace.characterRedirects;
  const allowedCharacters = useMemo(() => {
    if (!scene) return null;
    const ids = scene.draft?.charactersConfirmed && !scene.participantSelectionRequired
      ? scene.draft.characterIds : scene.candidateCharacterIds;
    return new Set((ids ?? []).map(id => resolveCharacterId(id, redirects)));
  }, [scene, redirects]);
  const input = useMemo(() => {
    if (!allowedCharacters) return form.input;
    const portraits = scenePortraits(form.input.portraits, allowedCharacters, redirects);
    return portraits.length === form.input.portraits.length && portraits.every((item, index) => item === form.input.portraits[index])
      ? form.input : { ...form.input, portraits };
  }, [allowedCharacters, form.input, redirects]);
  const key = JSON.stringify(input);
  const latestKey = useRef(key);
  latestKey.current = key;
  const imageModel = input.imageModelId ?? catalog.defaults.imageModelId ?? "";
  const usingFrame = Boolean(input.firstFrameAssetId);
  const defaultVisionModel = catalog.defaults.visionModelId ?? input.promptModelId ?? catalog.defaults.illustrationPromptModelId;
  const visionModel = input.visionModelId ?? defaultVisionModel;
  const observation = form.observation?.assetId === input.firstFrameAssetId && form.observation?.modelId === visionModel
    ? form.observation : undefined;
  const visionKey = JSON.stringify([input.firstFrameAssetId, visionModel]);
  const latestVisionKey = useRef(visionKey);
  latestVisionKey.current = visionKey;
  const mounted = useRef(true);
  const stale = Boolean(form.draftId && form.draftedFor !== key);

  useEffect(() => {
    mounted.current = true;
    return () => { mounted.current = false; };
  }, []);
  useEffect(() => {
    if (input !== form.input) {
      setForm(current => current === form ? { ...current, input } : current);
      return;
    }
    writeLocal(sourceKey, form);
  }, [sourceKey, form, input]);
  useEffect(() => {
    let active = true;
    void Promise.all([
      client.command<{ models: Choice[] }>("list_ai_models"),
      client.command<{ templates: Choice[] }>("list_video_prompt_templates"),
      client.command<{ defaults: Defaults }>("get_global_defaults"),
    ]).then(([models, templates, defaults]) => {
      if (active) setCatalog({ models: models.models ?? [], templates: templates.templates ?? [], defaults: defaults.defaults ?? {} });
    }).catch(reason => { if (active) setError(errorText(reason)); });
    return () => { active = false; };
  }, [client]);
  useEffect(() => {
    let active = true;
    setCapability(null);
    setCapabilityError("");
    if (imageModel && !usingFrame) {
      void client.capabilities(imageModel).then(value => { if (active) setCapability(value); })
        .catch(reason => { if (active) setCapabilityError(errorText(reason)); });
    }
    return () => { active = false; };
  }, [client, imageModel, usingFrame]);
  useEffect(() => {
    let active = true;
    if (input.firstFrameAssetId) {
      void client.request<ImageAsset[]>("GET", videoApi(project, "/first-frames")).then(frames => {
        if (active) setSelected(frames.find(frame => frame.id === input.firstFrameAssetId) ?? null);
      }).catch(reason => { if (active) setError(errorText(reason)); });
    } else setSelected(null);
    return () => { active = false; };
  }, [client, project, input.firstFrameAssetId]);

  const patch = (patch: Partial<Input>) => setForm(current => ({ ...current, input: { ...current.input, ...patch } }));
  const chooseFrame = (frame: ImageAsset) => { setSelected(frame); patch({ firstFrameAssetId: frame.id }); setLibrary(false); };
  const imageChoices = catalog.models.filter(model => model.modelKind === "image" || model.provider === "custom_image");
  const videoChoices = catalog.models.filter(model => model.modelKind === "video" || model.provider === "linseek_video");
  const textChoices = catalog.models.filter(model => !imageChoices.includes(model) && !videoChoices.includes(model));
  const roster = workspace.characterIndex.filter(character => !allowedCharacters || allowedCharacters.has(character.id)).map(character => ({ character,
    assets: workspace.assets.filter(asset => asset.purpose === "character" && resolveCharacterId(asset.targetId ?? "", redirects) === character.id),
  })).filter(item => item.assets.length);
  const availableCharacters = roster.filter(item => !input.portraits.some(selection => selection.characterId === item.character.id));
  const characterToAdd = availableCharacters.find(item => item.character.id === characterId);
  const limit = capability?.maxReferenceImages ?? null;
  const count = input.portraits.length;
  const allPortraitsAvailable = input.portraits.every(portrait => roster.some(item => item.character.id === portrait.characterId
    && item.assets.some(asset => asset.id === portrait.assetId)));
  const selectedFrame = selected?.id === input.firstFrameAssetId ? selected : null;
  const frameReady = Boolean(imageModel && capability && allPortraitsAvailable && (count
    ? capability.modes.includes("image_to_image") && limit !== null && count <= limit
    : scene && capability.modes.includes("text_to_image")));
  const hasPlot = Boolean(scene || input.plot.trim());
  const videoModel = input.videoModelId ?? catalog.defaults.videoModelId;
  const run = async (name: string, use: () => Promise<string | void>, location: FeedbackLocation = "form") => {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(name); setError(""); setFeedback(null);
    try {
      const message = await use();
      if (message) setFeedback({ location, message });
    } catch (reason) { setFeedback({ location, message: errorText(reason), error: true }); }
    finally { inFlight.current = false; setBusy(""); }
  };
  const feedbackAt = (location: FeedbackLocation) => feedback?.location === location
    ? <Notice error={feedback.error}>{feedback.message}</Notice> : null;
  const draftPair = async () => {
    const currentFrame = () => mounted.current && latestVisionKey.current === visionKey;
    const currentInput = () => currentFrame() && latestKey.current === key;
    let recognized = observation;
    try {
      if (input.firstFrameAssetId && !recognized) {
        setBusy("vision");
        const result = await client.request<Observation>("POST", videoApi(project, "/first-frames/" + input.firstFrameAssetId + "/observe"), {
          visionModelId: input.visionModelId ?? null,
          promptModelId: input.promptModelId,
        });
        if (!currentFrame()) return;
        recognized = result;
        setForm(current => ({ ...current, observation: result }));
      }
      if (!currentInput()) return;
      setBusy("draft");
      const draft = await client.request<Draft>("POST", videoApi(project, "/composer/drafts"),
        recognized ? { ...input, firstFrameObservationId: recognized.id } : input);
      if (!currentInput()) return;
      setForm(current => ({ ...current, firstFramePrompt: draft.firstFramePrompt, videoPrompt: draft.videoPrompt, draftId: draft.id, draftedFor: key }));
      setDrafts(null);
      return usingFrame ? "已根据首帧和剧情生成视频提示词。" : "已生成首帧和视频提示词。";
    } catch (reason) {
      if (!currentInput()) return;
      if (usingFrame && !recognized) throw new Error("首帧识别失败。" + errorText(reason));
      if (recognized && errorText(reason).includes("首帧或识图模型已更新，请重新识别首帧")) {
        setForm(current => ({ ...current, observation: undefined }));
        throw new Error("首帧或识图模型已更新。请再次点击「生成视频提示词」。");
      }
      throw reason;
    }
  };
  const saveDraft = async () => {
    const saved = await client.request<Draft>("PATCH", videoApi(project, "/composer/drafts/" + form.draftId), {
      firstFramePrompt: usingFrame ? "" : form.firstFramePrompt,
      videoPrompt: form.videoPrompt,
    });
    if (latestKey.current !== key) return;
    setForm(current => current.firstFramePrompt === form.firstFramePrompt && current.videoPrompt === form.videoPrompt
      ? { ...current, draftId: saved.id, firstFramePrompt: saved.firstFramePrompt, videoPrompt: saved.videoPrompt }
      : current);
    return "提示词草稿已保存到项目。";
  };
  const start = (operation: Operation) => run(operation, async () => {
    const body = { input, operation, draftId: form.draftId, firstFramePrompt: usingFrame ? "" : form.firstFramePrompt, videoPrompt: form.videoPrompt };
    const pendingKey = sourceKey + ".pending";
    const intent = JSON.stringify(body);
    const previous = readLocal<{ intent: string; requestId: string }>(pendingKey);
    const requestId = previous?.intent === intent ? previous.requestId : createRequestId();
    writeLocal(pendingKey, { intent, requestId });
    await client.request("POST", videoApi(project, "/jobs"), { ...body, requestId });
    writeLocal(pendingKey, null);
    window.dispatchEvent(new Event(VIDEO_JOBS_CHANGED));
    return `${operation === "frame_only" ? "首帧" : "视频"}任务已进入后台队列，可继续提交其他任务。`;
  }, "submit");
  const editPrompt = (field: "firstFramePrompt" | "videoPrompt", value: string) =>
    setForm(current => ({ ...current, [field]: value, ...(stale ? { draftId: null, draftedFor: "" } : {}) }));

  return <section className="ri-video-panel ri-video-composer" aria-label={scene ? "场景视频" : "定制视频"}>
    <header><h2>{title}</h2></header>
    {scene && <p className="ri-hint">{scene.evidence}</p>}
    <Notice error>{error || capabilityError}</Notice>{feedbackAt("form")}
    <div className="ri-video-specs">
      <SelectChoice label="视频模型" value={input.videoModelId} defaultId={catalog.defaults.videoModelId} choices={videoChoices} onChange={id => patch({ videoModelId: id })} />
      <label className="ri-field"><span>画面比例</span><select value={input.aspectRatio} onChange={event => patch({ aspectRatio: event.target.value })}>
        {["16:9", "9:16", "1:1"].map(ratio => <option key={ratio}>{ratio}</option>)}
      </select></label>
      <label className="ri-field"><span>时长（480p）</span><select value={input.durationSeconds} onChange={event => patch({ durationSeconds: Number(event.target.value) })}>
        {Array.from({ length: 11 }, (_, index) => index + 5).map(seconds => <option key={seconds} value={seconds}>{seconds} 秒</option>)}
      </select></label>
    </div>
    <label className="ri-field"><span>{scene ? "补充生成要求（可选）" : "简短剧情"}</span><textarea rows={3} maxLength={8000} value={input.plot}
      placeholder={scene ? "可补充动作、运镜、服装或环境要求" : "例如，两人在展厅会合，交换一封信，然后看向窗外。"}
      onChange={event => patch({ plot: event.target.value })} /></label>
    <fieldset className="ri-video-frame"><legend>首帧图片</legend>
      <div className="ri-actions">
        <button type="button" aria-pressed={!usingFrame} onClick={() => patch({ firstFrameAssetId: null })}>生成新首帧</button>
        <button type="button" aria-expanded={library} onClick={() => setLibrary(value => !value)}>首帧资产库</button>
        <button type="button" disabled={Boolean(busy)} onClick={() => void run("upload", async () => {
          const frame = await client.command<ImageAsset | null>("upload_video_frame", { path: videoApi(project, "/first-frames") });
          if (!frame) return;
          chooseFrame(frame);
          return "首帧已上传。";
        }, "frame")}>{busy === "upload" ? "正在上传…" : "上传首帧"}</button>
      </div>
      {feedbackAt("frame")}
      {selectedFrame && <AssetImage asset={selectedFrame} client={client} thumbnail label="已选首帧" />}
      {usingFrame && !selectedFrame && <p className="ri-hint">正在确认首帧。可重新选择或上传。</p>}
      {library && <FirstFrameLibrary project={project} client={client} selectedId={input.firstFrameAssetId} onSelect={chooseFrame}
        onDeleted={id => { if (input.firstFrameAssetId === id) patch({ firstFrameAssetId: null }); }} />}
    </fieldset>
    {!usingFrame && <>
      <SelectChoice label="首帧生图模型" value={input.imageModelId} defaultId={catalog.defaults.imageModelId} choices={imageChoices}
        onChange={id => patch({ imageModelId: id, imageSize: null, imageResolution: null })} />
      {capability?.sizes.length ? <label className="ri-field"><span>首帧图片尺寸</span><select value={input.imageSize ?? ""} onChange={event => patch({ imageSize: event.target.value || null, imageResolution: null })}>
        <option value="">按视频画幅自动选择</option>{capability.sizes.map(size => <option key={size.size} value={size.size}>{size.size} · {size.ratio}</option>)}
      </select></label> : null}
      {capability?.resolution?.options.length ? <label className="ri-field"><span>首帧清晰度</span><select value={input.imageResolution ?? ""} onChange={event => patch({ imageResolution: event.target.value || null })}>
        <option value="">模型默认</option>
        {capability.resolution.options.filter(option => !option.sizes || !input.imageSize || option.sizes.includes(input.imageSize))
          .map(option => <option key={option.value} value={option.value}>{option.value}</option>)}
      </select></label> : null}
      <fieldset className="ri-video-characters"><legend>角色立绘</legend>
        <p className="ri-hint">{limit === null ? "按所选模型的参考图能力校验。" : "已选 " + count + " 张，模型上限 " + limit + " 张。"}</p>
        {!roster.length && <p className="ri-hint">{scene ? "当前场景没有可选的角色立绘。" : "请先在角色立绘页准备参考图，或直接上传首帧。"}</p>}
        {input.portraits.map(selection => {
          const entry = roster.find(item => item.character.id === selection.characterId);
          const portrait = entry?.assets.find(asset => asset.id === selection.assetId);
          return <article className="ri-video-portrait" key={selection.characterId}>
            <label className="ri-field"><span>{entry?.character.name ?? "角色已变更"}</span><select aria-label={(entry?.character.name ?? "角色") + "的立绘"} value={selection.assetId}
              onChange={event => patch({ portraits: input.portraits.map(item => item.characterId === selection.characterId ? { ...item, assetId: event.target.value } : item) })}>
              {entry?.assets.map(asset => <option key={asset.id} value={asset.id}>{asset.originStyleGroup ?? "立绘"} · {asset.id.slice(0, 8)}</option>)}
            </select></label>
            {portrait && <AssetImage asset={portrait} client={client} thumbnail label={entry?.character.name + "的已选立绘"} />}
            <button type="button" onClick={() => patch({ portraits: input.portraits.filter(item => item.characterId !== selection.characterId) })}>移除角色</button>
          </article>;
        })}
        <div className="ri-actions"><select aria-label="选择角色" disabled={!availableCharacters.length}
          value={characterToAdd?.character.id ?? ""} onChange={event => setCharacterId(event.target.value)}>
          <option value="">请选择角色</option>{availableCharacters.map(item => <option value={item.character.id} key={item.character.id}>{item.character.name}</option>)}
        </select><button type="button" disabled={!characterToAdd || (limit !== null && count >= limit)} onClick={() => {
          const asset = characterToAdd?.assets.find(item => item.id === characterToAdd.character.primaryPortraitAssetId) ?? characterToAdd?.assets[0];
          if (characterToAdd && asset) patch({ portraits: [...input.portraits, { characterId: characterToAdd.character.id, assetId: asset.id }] });
          setCharacterId("");
        }}>添加角色</button></div>
        {input.portraits.some(item => !workspace.assets.find(asset => asset.id === item.assetId)?.originStyleGroup) &&
          <label className="ri-check"><input type="checkbox" checked={input.unknownStyleConfirmed} onChange={event => patch({ unknownStyleConfirmed: event.target.checked })} />确认画风未知的立绘可搭配</label>}
      </fieldset>
      {scene && !count && <ImageStyleSelector selected={[input.styleId]} onChange={styles => patch({ styleId: styles[0] })} />}
    </>}
    {usingFrame ? <>
      <fieldset className="ri-video-frame">
        <legend>第一步 · 识别首帧</legend>
        <SelectChoice label="识图模型" value={input.visionModelId ?? null} defaultId={defaultVisionModel} choices={textChoices}
          onChange={id => patch({ visionModelId: id })} />
        {!visionModel && <p className="ri-hint">请在模型配置中设置默认识图模型，或为本次选择一个模型。</p>}
        {busy === "vision" && <p role="status" className="ri-hint">正在识别首帧…</p>}
        {observation && <p role="status" className="ri-hint" style={{ whiteSpace: "pre-line", overflowWrap: "anywhere" }}>{observation.description}</p>}
      </fieldset>
      <h3>第二步 · 编写视频提示词</h3>
      <SelectChoice label="视频提示词模型" value={input.promptModelId} defaultId={catalog.defaults.illustrationPromptModelId} choices={textChoices}
        onChange={id => patch({ promptModelId: id })} />
    </> : <PromptModelSelector value={input.promptModelId ?? ""} options={textChoices} onChange={id => patch({ promptModelId: id || null })} />}
    <div className="ri-video-specs">
      {!usingFrame && <SelectChoice label="首帧图片提示词模板" value={input.firstFrameTemplateId} choices={catalog.templates}
        defaultId={catalog.defaults.illustrationPromptTemplateId} onChange={id => patch({ firstFrameTemplateId: id })} />}
      <SelectChoice label="视频提示词模板" value={input.videoTemplateId} choices={catalog.templates}
        defaultId={catalog.defaults.videoPromptTemplateId} onChange={id => patch({ videoTemplateId: id })} />
    </div>
    {feedbackAt("draft")}
    <div className="ri-actions">
      <button type="button" disabled={Boolean(busy) || !hasPlot || !(usingFrame ? selectedFrame && visionModel : frameReady)}
        onClick={() => void run("draft", draftPair, "draft")}>{usingFrame
          ? busy === "draft" ? "正在生成视频提示词…" : "生成视频提示词"
          : busy === "draft" ? "正在生成两条提示词…" : "生成提示词"}</button>
      <button type="button" disabled={Boolean(busy)} onClick={() => void run("history", async () => {
        setDrafts(await client.request<Draft[]>("GET", videoApi(project, "/composer/drafts" + (scene ? "?sceneId=" + encodeURIComponent(scene.id) : ""))));
      })}>历史提示词</button>
      {form.draftId && !stale && <button type="button" disabled={Boolean(busy) || (!usingFrame && !form.firstFramePrompt.trim()) || !form.videoPrompt.trim()}
        onClick={() => void run("save-draft", saveDraft)}>保存提示词草稿</button>}
      <button type="button" onClick={onOpenRecords}>查看视频记录</button>
    </div>
    {drafts && <section className="ri-prompt-history"><div className="ri-section-heading"><h3>历史提示词</h3><button type="button" onClick={() => setDrafts(null)}>收起</button></div>
      {!drafts.length && <p>暂无历史提示词。</p>}
      {drafts.map(draft => <article key={draft.id}><p>{draft.videoPrompt.slice(0, 120)}</p><button type="button" onClick={() => {
        if (JSON.stringify(draft.input.source) !== JSON.stringify(input.source)) { setError("场景版本已更新，请重新起草。"); return; }
        setForm({ input: draft.input, firstFramePrompt: draft.firstFramePrompt, videoPrompt: draft.videoPrompt, draftId: draft.id, draftedFor: JSON.stringify(draft.input) });
        setDrafts(null);
      }}>载入此版</button></article>)}</section>}
    {!usingFrame && <label className="ri-field"><span>首帧图片提示词</span><textarea aria-label="首帧图片提示词" rows={5} maxLength={8000} value={form.firstFramePrompt}
      onChange={event => editPrompt("firstFramePrompt", event.target.value)} /></label>}
    <label className="ri-field"><span>视频提示词</span><textarea aria-label="视频提示词" rows={5} maxLength={8000} value={form.videoPrompt}
      onChange={event => editPrompt("videoPrompt", event.target.value)} /></label>
    {stale && <Notice>生成条件已变化，请重新起草，或核对并编辑提示词。</Notice>}
    <div className="ri-video-submit">
      {feedbackAt("submit")}
      <div className="ri-actions">
        {usingFrame ? <button type="button" className="ri-primary" disabled={Boolean(busy) || stale || !selectedFrame || !videoModel || !form.videoPrompt.trim()}
          onClick={() => void start("video_only")}>{busy === "video_only" ? "正在提交…" : "单独生成视频"}</button> : <>
          <button type="button" disabled={Boolean(busy) || stale || !frameReady || !hasPlot || !form.firstFramePrompt.trim()}
            onClick={() => void start("frame_only")}>{busy === "frame_only" ? "正在提交…" : "单独生成首帧"}</button>
          <button type="button" className="ri-primary" disabled={Boolean(busy) || stale || !frameReady || !hasPlot || !videoModel || !form.firstFramePrompt.trim() || !form.videoPrompt.trim()}
            onClick={() => void start("chain")}>{busy === "chain" ? "正在提交…" : "一键生成"}</button>
        </>}
      </div>
    </div>
  </section>;
}
