import { CharacterBatchGenerationDialog } from "./character-batch-generation";
import { useCallback, useEffect, useLayoutEffect, useRef, useState } from "react";
import { historyChangeAffectsProject, type IllustrationClient, type ImageJobsChange } from "./client";
import { IMAGE_JOBS_CHANGED_EVENT } from "./background-job-state";
import { AssetImage, AssetLibrary, Empty, Notice, Pager } from "./components";
import { VideoRecords } from "./video-panel";
import { FirstFrameLibrary, VideoComposer, type ComposerReuse } from "./video-composer";
import { GenerationPanel, type DraftHistorySource } from "./generation-panel";
import { InsertReader } from "./reader";
import { JobHistory } from "./job-history";
import { CharacterMergeDialog } from "./character-merge";
import { SmartCharacterMergeDialog } from "./smart-character-merge";
import { BatchGenerationDialog } from "./batch-generation";
import { locateSceneAsset, type SceneAssetTarget } from "./batch-navigation";
import { IMAGE_STYLES, resolveCharacterId, RUNNING_STATUSES } from "./state";
import type { Character, GeneratorDraft, ImageAsset, ImageJob, IllustrationBatch, IllustrationPurpose, Scene, StyleId, Workspace } from "./types";

export function announceIllustrationChange(projectId: string, kind: "cover" | "model" | "placement"): void {
  window.dispatchEvent(new CustomEvent("renovel:illustrations:changed", { detail: { projectId, kind } }));
}

export function sceneChapterLabel(scene: Pick<Scene, "chapterOrder" | "chapterTitle">): string {
  const title = scene.chapterTitle?.trim();
  return title || `第${scene.chapterOrder + 1}章`;
}

export function sceneDisplayLabel(scene: Pick<Scene, "chapterOrder" | "chapterTitle" | "categoryName">, sceneNumber: number): string {
  const category = scene.categoryName?.trim();
  return `${sceneChapterLabel(scene)} 场景${sceneNumber}${category ? ` ${category}` : ""}`;
}

function CharacterEditor({ character, projectId, client, onSaved, onClose }: { character: Character; projectId: string; client: IllustrationClient; onSaved: () => Promise<void>; onClose: () => void }) {
  const [name, setName] = useState(character.name);
  const [aliases, setAliases] = useState(character.aliases.join("、"));
  const [description, setDescription] = useState(character.description);
  const [error, setError] = useState("");
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true); setError("");
    try { await client.request("PATCH", client.path(projectId, `/characters/${encodeURIComponent(character.id)}`), { expectedRevision: character.revision, name: name.trim(), aliases: aliases.split(/[、,，\n]/).map(value => value.trim()).filter(Boolean), description, mergeCharacterIds: [] }); await onSaved(); onClose(); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); } finally { setBusy(false); }
  };
  return <div className="ri-modal-mask"><section className="ri-modal" role="dialog" aria-modal="true" aria-label="编辑角色资料"><header><h2>编辑角色资料</h2><button type="button" onClick={onClose}>关闭</button></header><div className="ri-modal-content"><label className="ri-field"><span>角色名</span><input value={name} onChange={event => setName(event.target.value)} /></label><label className="ri-field"><span>别名（用顿号分隔）</span><input value={aliases} onChange={event => setAliases(event.target.value)} /></label><label className="ri-field"><span>外观与角色描述</span><textarea rows={7} value={description} onChange={event => setDescription(event.target.value)} /></label><Notice error>{error}</Notice></div><footer><button type="button" className="ri-primary" disabled={busy || !name.trim()} onClick={() => void save()}>{busy ? "正在保存…" : "保存资料"}</button></footer></section></div>;
}

type ThumbnailCrop = { x: number; y: number; scale: number };
function CoverCrop({ asset, initial, client, onSave, onClose }: { asset: ImageAsset; initial?: ThumbnailCrop; client: IllustrationClient; onSave: (crop: ThumbnailCrop) => Promise<void>; onClose: () => void }) {
  const [crop, setCrop] = useState(initial ?? { x: 0.5, y: 0.5, scale: 1 });
  const [url, setUrl] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => { let active = true; const lease = client.acquirePreview(asset.projectId, asset.id, true); void lease.url.then(value => { if (active) setUrl(value); }).catch(reason => { if (active) setError(reason.message); }); return () => { active = false; lease.release(); }; }, [asset.id, asset.projectId, client]);
  return <div className="ri-modal-mask"><section className="ri-modal" role="dialog" aria-modal="true" aria-label="调整封面缩略图"><header><h2>调整缩略图</h2><button type="button" onClick={onClose}>关闭</button></header><div className="ri-modal-content"><p className="ri-hint">调整项目大封面和列表缩略图的显示范围，原图保持完整。</p><div className="ri-crop-preview">{url ? <img src={url} alt="封面缩略图裁剪预览" style={{ objectPosition: `${crop.x * 100}% ${crop.y * 100}%`, transformOrigin: `${crop.x * 100}% ${crop.y * 100}%`, transform: `scale(${crop.scale})` }} /> : null}</div>{([{ key: "x", label: "水平焦点", min: 0, max: 1 }, { key: "y", label: "垂直焦点", min: 0, max: 1 }, { key: "scale", label: "缩放", min: 1, max: 3 }] as const).map(field => <label className="ri-field" key={field.key}><span>{field.label}</span><input type="range" min={field.min} max={field.max} step={0.01} value={crop[field.key]} onChange={event => setCrop(value => ({ ...value, [field.key]: Number(event.target.value) }))} /></label>)}<Notice error>{error}</Notice></div><footer><button type="button" onClick={() => setCrop({ x: 0.5, y: 0.5, scale: 1 })}>居中重置</button><button type="button" className="ri-primary" disabled={busy} onClick={() => { setBusy(true); void onSave(crop).then(onClose).catch(reason => setError(reason.message)).finally(() => setBusy(false)); }}>保存缩略图</button></footer></section></div>;
}

export function IllustrationWorkspace({ projectId, coverOnly, client, initialTarget, initialBatchId, initialRecordKind }: {
  projectId: string;
  coverOnly: boolean;
  client: IllustrationClient;
  initialTarget?: { purpose: IllustrationPurpose; targetId: string };
  initialBatchId?: string;
  initialRecordKind?: "image" | "video";
}) {
  const [data, setData] = useState<Workspace | null>(null);
  const [page, setPage] = useState(1);
  const [search, setSearch] = useState("");
  const [searchInput, setSearchInput] = useState("");
  const [tab, setTab] = useState<"character" | "scene" | "video" | "custom-video" | "jobs">(coverOnly || initialRecordKind ? "jobs" : "character");
  const [selectedCharacter, setSelectedCharacter] = useState<Character | null>(null);
  const [selectedSceneId, setSelectedSceneId] = useState("");
  const [chapter, setChapter] = useState("");
  const [scenePage, setScenePage] = useState(1);
  const [editing, setEditing] = useState(false);
  const [mergingCharacter, setMergingCharacter] = useState<Character | null>(null);
  const [smartMergeOpen, setSmartMergeOpen] = useState(false);
  const [cropping, setCropping] = useState(false);
  const [insertAsset, setInsertAsset] = useState<ImageAsset | null>(null);
  const [videoHistory, setVideoHistory] = useState(initialRecordKind === "video");
  const [reusedVideo, setReusedVideo] = useState<ComposerReuse>();
  const [videoOpenVersion, setVideoOpenVersion] = useState(0);
  const [projectLibraryOpen, setProjectLibraryOpen] = useState(false);
  const [projectLibraryTab, setProjectLibraryTab] = useState<"character" | "scene" | "cover" | "video" | "first-frame">("scene");
  const [projectCharacterFilter, setProjectCharacterFilter] = useState("");
  const [projectCharacterSearch, setProjectCharacterSearch] = useState("");
  const [projectCharacterStyle, setProjectCharacterStyle] = useState<StyleId | "">("");
  const [projectCharactersWithoutPrimary, setProjectCharactersWithoutPrimary] = useState(false);
  const [projectSceneChapterFilter, setProjectSceneChapterFilter] = useState("");
  const [projectSceneChapterInput, setProjectSceneChapterInput] = useState("");
  const [projectScenesNotInserted, setProjectScenesNotInserted] = useState(false);
  const [globalInsertAsset, setGlobalInsertAsset] = useState<ImageAsset | null>(null);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState("");
  const [loading, setLoading] = useState(false);
  const [busy, setBusy] = useState(false);
  const [initialJob, setInitialJob] = useState<ImageJob | null>(null);
  const [batchDialogOpen, setBatchDialogOpen] = useState(false);
  const [batchDialogInitial, setBatchDialogInitial] = useState<IllustrationBatch | null>(null);
  const [batchReturn, setBatchReturn] = useState<SceneAssetTarget | null>(null);
  const [assetFocus, setAssetFocus] = useState<{ assetId: string; requestId: number } | null>(null);
  const [returningToBatch, setReturningToBatch] = useState(false);
  const navigationRequest = useRef(0);
  useEffect(() => () => { navigationRequest.current += 1; }, []);
  const [activeBatches, setActiveBatches] = useState<Partial<Record<"scene" | "character", IllustrationBatch>>>({});
  const activeBatch = activeBatches[tab === "character" ? "character" : "scene"];
  const setActiveBatch = (batch: IllustrationBatch) => setActiveBatches(previous => ({ ...previous, [batch.purpose ?? "scene"]: batch }));
  const drafts = useRef(new Map<string, { draft: GeneratorDraft; sourceJobId?: string; sourcePromptDraftId?: string | null }>());
  const removedJobs = useRef(new Set<string>());
  const removedPromptDrafts = useRef(new Set<string>());
  const loadRevision = useRef(0);
  const panel = useRef<HTMLDivElement>(null);
  const projectLibraryContent = useRef<HTMLDivElement>(null);
  const scrollProjectLibraryToTop = useCallback(() => {
    projectLibraryContent.current?.scrollTo({ top: 0, behavior: "instant" });
  }, []);
  useLayoutEffect(scrollProjectLibraryToTop, [scrollProjectLibraryToTop, projectLibraryTab, projectCharacterFilter, projectCharacterSearch, projectCharacterStyle, projectCharactersWithoutPrimary, projectSceneChapterFilter, projectScenesNotInserted]);
  const refreshing = useRef(false);
  const initialTargetApplied = useRef(false);
  const initialBatchApplied = useRef(false);
  const pendingInitialCharacter = useRef<string | null>(null);
  const refresh = useCallback(async () => {
    const revision = ++loadRevision.current; refreshing.current = true;
    try {
      const result = await client.workspace(projectId, page, search);
      if (revision === loadRevision.current) {
        setData({ ...result, jobs: result.jobs.filter(job => !removedJobs.current.has(job.id)) }); setError("");
        setSelectedCharacter(value => {
          if (!value) return result.characters.items[0] ?? null;
          // Keep an old identity for one render so the redirect effect can relocate its page.
          if (resolveCharacterId(value.id, result.characterRedirects) !== value.id) return value;
          return result.characterIndex.find(item => item.id === value.id) ?? result.characters.items.find(item => item.id === value.id) ?? result.characters.items[0] ?? null;
        });
      }
    } catch (reason) { if (revision === loadRevision.current) setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { if (revision === loadRevision.current) { refreshing.current = false; setLoading(false); } }
  }, [client, projectId, page, search]);
  const observedBatchSuccesses = useRef<Record<string, number>>({});
  const openSceneAsset = async (target: SceneAssetTarget) => {
    const request = ++navigationRequest.current;
    if (target.projectId !== projectId) throw new Error("此插图属于其他项目，请重新打开生成进度。");
    const result = await client.workspace(projectId, page, search);
    if (request !== navigationRequest.current) return;
    const location = locateSceneAsset(result, target);
    loadRevision.current += 1;
    refreshing.current = false;
    setData({ ...result, jobs: result.jobs.filter(job => !removedJobs.current.has(job.id)) });
    setLoading(false); setError(""); setNotice(""); setInitialJob(null);
    setTab("scene"); setChapter(target.chapterId); setScenePage(location.scenePage); setSelectedSceneId(location.scene.id);
    setAssetFocus({ assetId: target.assetId, requestId: request });
    setBatchReturn(target); setBatchDialogInitial(null); setBatchDialogOpen(false);
  };
  const returnToBatch = async () => {
    if (!batchReturn || returningToBatch) return;
    const request = ++navigationRequest.current;
    setReturningToBatch(true); setError("");
    try {
      const batch = await client.getBatch(projectId, batchReturn.batchId);
      if (request !== navigationRequest.current) return;
      setTab("scene"); setBatchDialogInitial(batch); setBatchDialogOpen(true);
    } catch (reason) { if (request === navigationRequest.current) setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { if (request === navigationRequest.current) setReturningToBatch(false); }
  };
  const handleBatchStarted = useCallback((batch: IllustrationBatch) => {
    setActiveBatches(previous => ({ ...previous, [batch.purpose ?? "scene"]: batch }));
    const previousSuccesses = observedBatchSuccesses.current[batch.id] ?? 0;
    observedBatchSuccesses.current[batch.id] = batch.succeeded;
    if (["completed", "completed_with_failures", "cancelled"].includes(batch.status)) {
      setNotice(batch.purpose === "character" ? (batch.status === "completed" ? "角色立绘生成已完成，请在资产库查看新版本。" : "角色批次已结束，请查看各项状态。") : batch.status === "completed" ? "一键生成已完成，成功插图已自动插入正文。" : "一键生成已结束，请查看各场景状态。");
      void refresh();
    } else if (batch.succeeded > previousSuccesses) void refresh();
  }, [refresh]);
  useEffect(() => { setLoading(true); void refresh(); return () => { loadRevision.current += 1; }; }, [refresh]);
  useEffect(() => {
    if (!data) return;
    if (selectedCharacter) {
      const canonicalId = resolveCharacterId(selectedCharacter.id, data.characterRedirects);
      if (canonicalId !== selectedCharacter.id) {
        const index = data.characterIndex.findIndex(item => item.id === canonicalId);
        if (index >= 0) {
          pendingInitialCharacter.current = canonicalId;
          setSelectedCharacter(null); setPage(Math.floor(index / 5) + 1); setSearch(""); setSearchInput("");
        }
      }
    }
    if (pendingInitialCharacter.current) {
      const canonicalId = resolveCharacterId(pendingInitialCharacter.current, data.characterRedirects);
      const index = data.characterIndex.findIndex(item => item.id === canonicalId);
      if (index >= 0) {
        const targetPage = Math.floor(index / 5) + 1;
        if (page !== targetPage || search) { setPage(targetPage); setSearch(""); setSearchInput(""); }
        const character = data.characters.items.find(item => item.id === canonicalId);
        if (character && data.characters.page === targetPage && !search) { setSelectedCharacter(character); pendingInitialCharacter.current = null; }
      }
    }
    if (!initialTarget || initialTargetApplied.current) return;
    initialTargetApplied.current = true;
    if (initialTarget.purpose === "scene") {
      const scene = data.scenes.find(item => item.id === initialTarget.targetId);
      if (scene) { setTab("scene"); setChapter(scene.source.chapterId); setSelectedSceneId(scene.id); }
    } else if (initialTarget.purpose === "character") {
      const canonicalId = resolveCharacterId(initialTarget.targetId, data.characterRedirects);
      const character = data.characters.items.find(item => item.id === canonicalId);
      setTab("character");
      if (character) setSelectedCharacter(character);
      else {
        const index = data.characterIndex.findIndex(item => item.id === canonicalId);
        if (index >= 0) {
          pendingInitialCharacter.current = canonicalId;
          setSelectedCharacter(null); setPage(Math.floor(index / 5) + 1); setSearch(""); setSearchInput("");
        }
      }
    }
  }, [data, initialTarget, selectedCharacter, page, search]);
  useEffect(() => {
    if (!data || !initialBatchId || initialBatchApplied.current || coverOnly) return;
    initialBatchApplied.current = true;
    void client.getBatch(projectId, initialBatchId).then(batch => {
      setTab(batch.purpose === "character" ? "character" : "scene");
      setActiveBatch(batch);
      setBatchDialogInitial(batch);
      setBatchDialogOpen(true);
    }).catch(reason => setError(reason instanceof Error ? reason.message : String(reason)));
  }, [client, coverOnly, data, initialBatchId, projectId]);
  useEffect(() => {
    const reconcileJobs = (event: Event) => {
      const change = (event as CustomEvent<ImageJobsChange | undefined>).detail;
      if (!historyChangeAffectsProject(change, projectId)) return;
      for (const id of change?.deletedJobIds ?? []) removedJobs.current.add(id);
      for (const id of change?.deletedPromptDraftIds ?? []) removedPromptDrafts.current.add(id);
      for (const [key, cached] of drafts.current) {
        const promptId = cached.draft.promptDraft?.id ?? cached.sourcePromptDraftId;
        const promptRemoved = promptId ? removedPromptDrafts.current.has(promptId) : Boolean(cached.sourceJobId && removedJobs.current.has(cached.sourceJobId));
        if (promptRemoved) drafts.current.set(key, { draft: { ...cached.draft, promptDraft: null, effectivePrompt: "" } });
        else if (cached.sourceJobId && removedJobs.current.has(cached.sourceJobId)) drafts.current.set(key, { ...cached, sourceJobId: undefined });
      }
      setInitialJob(value => value && removedJobs.current.has(value.id) ? null : value);
      setData(value => value ? { ...value, jobs: value.jobs.filter(job => !removedJobs.current.has(job.id)) } : value);
      const job = change?.job;
      // Preserve the acknowledged task immediately while the full list is reloaded, including after switching targets.
      if (job?.request?.projectId === projectId && !removedJobs.current.has(job.id)) setData(value => value ? { ...value, jobs: [job, ...value.jobs.filter(item => item.id !== job.id)] } : value);
      void refresh();
    };
    window.addEventListener(IMAGE_JOBS_CHANGED_EVENT, reconcileJobs);
    return () => window.removeEventListener(IMAGE_JOBS_CHANGED_EVENT, reconcileJobs);
  }, [projectId, refresh]);
  const pendingJobs = data?.jobs.filter(job => RUNNING_STATUSES.has(job.status)) ?? [];
  const pending = pendingJobs.map(job => `${job.id}:${job.status}`).join("|");
  useEffect(() => {
    if (!pending) return;
    let active = true;
    let checking = false;
    const entries = pending.split("|").map(value => { const [id, status] = value.split(":"); return { id, status }; });
    const timer = window.setInterval(() => {
      if (checking || refreshing.current) return;
      checking = true;
      void Promise.all(entries.map(async previous => {
        const { job } = await client.request<{ job: ImageJob }>("GET", client.path(projectId, `/jobs/${encodeURIComponent(previous.id)}`));
        return job.status !== previous.status;
      })).then(changed => { if (active && changed.some(Boolean)) return refresh(); })
        .catch(reason => { if (active) setError(reason instanceof Error ? reason.message : String(reason)); })
        .finally(() => { checking = false; });
    }, 2500);
    return () => { active = false; window.clearInterval(timer); };
  }, [pending, refresh, client, projectId]);
  const queryCharacters = (nextPage: number, nextSearch?: string) => { setPage(nextPage); if (nextSearch !== undefined) { setSearch(nextSearch); setSearchInput(nextSearch); } };
  const perform = async (action: () => Promise<void>) => {
    setBusy(true); setError(""); setNotice("");
    try { await action(); await refresh(); } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); } finally { setBusy(false); }
  };
  if (!data) return <div className="ri-initial"><Notice error>{error}</Notice>{error ? <button type="button" onClick={() => void refresh()}>重新加载</button> : <p role="status">正在读取项目插图资料…</p>}</div>;
  const activeScene = data.scenes.find(scene => scene.id === selectedSceneId) ?? null;
  const purpose: IllustrationPurpose = coverOnly ? "cover" : tab === "character" ? "character" : "scene";
  const targetId = purpose === "cover" ? null : purpose === "character" ? selectedCharacter?.id ?? null : activeScene?.id ?? null;
  const draftKey = `${purpose}/${targetId ?? ""}`;
  const targetAssets = data.assets.filter(asset => asset.purpose === purpose && asset.targetId === targetId);
  const currentCover = data.assets.find(asset => asset.id === data.cover?.assetId);
  const uncertainAssetIds = new Set(data.identityRecovery?.uncertainAssetIds ?? []);
  const uncertainAssets = data.assets.filter(asset => uncertainAssetIds.has(asset.id));
  const uncertainCharacterNames = [...new Set(uncertainAssets.map(asset => data.characterIndex.find(character => character.id === resolveCharacterId(asset.targetId ?? "", data.characterRedirects))?.name ?? (asset.purpose === "cover" ? "项目封面" : asset.purpose === "scene" ? "场景插图" : "未关联角色的历史图片")))];
  const chapters = [...new Map(data.scenes.map(scene => [scene.source.chapterId, scene])).values()].sort((left, right) => left.chapterOrder - right.chapterOrder);
  const scenes = data.scenes.filter(scene => !chapter || scene.source.chapterId === chapter);
  const sceneNumbers = new Map<string, number>();
  const sceneCounts = new Map<string, number>();
  const allSceneNumbers = new Map<string, number>();
  const allSceneCounts = new Map<string, number>();
  for (const scene of data.scenes) {
    const chapterKey = scene.source.chapterId;
    const number = (allSceneCounts.get(chapterKey) ?? 0) + 1;
    allSceneCounts.set(chapterKey, number);
    allSceneNumbers.set(scene.id, number);
  }
  for (const scene of scenes) {
    const chapterKey = scene.source.chapterId;
    const number = (sceneCounts.get(chapterKey) ?? 0) + 1;
    sceneCounts.set(chapterKey, number);
    sceneNumbers.set(scene.id, number);
  }
  const scenePages = Math.max(1, Math.ceil(scenes.length / 5));
  const projectAssetContext = (asset: ImageAsset): string => {
    if (asset.purpose === "scene") {
      const scene = data.scenes.find(item => item.id === asset.targetId);
      return scene ? sceneDisplayLabel(scene, allSceneNumbers.get(scene.id) ?? 1) : "场景插图 · 未知场景";
    }
    if (asset.purpose === "character") {
      const character = data.characterIndex.find(item => item.id === resolveCharacterId(asset.targetId ?? "", data.characterRedirects));
      return character ? `角色立绘 · ${character.name}` : "角色立绘 · 未知角色";
    }
    return "项目封面";
  };
  const projectCharacterAssetIds = new Set(data.assets.filter(asset => asset.purpose === "character").map(asset => resolveCharacterId(asset.targetId ?? "", data.characterRedirects)));
  const projectCharacterOptions = data.characterIndex
    .filter(character => projectCharacterAssetIds.has(character.id))
    .sort((left, right) => right.appearanceProbability - left.appearanceProbability || left.firstChapterOrder - right.firstChapterOrder)
    .map(character => ({ id: character.id, name: character.name }));
  const projectCharacterRank = new Map(projectCharacterOptions.map((character, index) => [character.id, index]));
  const projectCharactersWithoutPrimaryIds = new Set(data.characterIndex.filter(character => !character.primaryPortraitAssetId).map(character => character.id));
  const projectCharacterSearchIds = projectCharacterSearch.trim()
    ? new Set(projectCharacterOptions.filter(character => character.name.toLocaleLowerCase().includes(projectCharacterSearch.trim().toLocaleLowerCase())).map(character => character.id))
    : null;
  const projectSceneChapters = [...new Map(data.scenes.map(scene => [scene.source.chapterId, scene])).values()]
    .sort((left, right) => left.chapterOrder - right.chapterOrder)
    .map(scene => ({ id: scene.source.chapterId, order: scene.chapterOrder, label: sceneChapterLabel(scene) }));
  const projectSceneById = new Map(data.scenes.map(scene => [scene.id, scene]));
  const projectInsertedAssetIds = new Set(data.placements.map(placement => placement.assetId));
  const projectSceneAssets = data.assets
    .filter(asset => asset.purpose === "scene")
    .filter(asset => !projectScenesNotInserted || !projectInsertedAssetIds.has(asset.id))
    .filter(asset => !projectSceneChapterFilter || projectSceneById.get(asset.targetId ?? "")?.source.chapterId === projectSceneChapterFilter)
    .sort((left, right) => {
      const leftScene = projectSceneById.get(left.targetId ?? "");
      const rightScene = projectSceneById.get(right.targetId ?? "");
      if (!leftScene && !rightScene) return right.createdAt - left.createdAt;
      if (!leftScene) return 1;
      if (!rightScene) return -1;
      return leftScene.chapterOrder - rightScene.chapterOrder
        || (allSceneNumbers.get(leftScene.id) ?? 0) - (allSceneNumbers.get(rightScene.id) ?? 0)
        || left.createdAt - right.createdAt;
    });
  const projectCharacterAssets = data.assets
    .filter(asset => asset.purpose === "character")
    .filter(asset => !projectCharactersWithoutPrimary || projectCharactersWithoutPrimaryIds.has(resolveCharacterId(asset.targetId ?? "", data.characterRedirects)))
    .filter(asset => !projectCharacterStyle || asset.originStyleGroup === projectCharacterStyle)
    .filter(asset => !projectCharacterFilter || resolveCharacterId(asset.targetId ?? "", data.characterRedirects) === projectCharacterFilter)
    .filter(asset => !projectCharacterSearchIds || projectCharacterSearchIds.has(resolveCharacterId(asset.targetId ?? "", data.characterRedirects)))
    .sort((left, right) => (projectCharacterRank.get(resolveCharacterId(left.targetId ?? "", data.characterRedirects)) ?? Number.MAX_SAFE_INTEGER)
      - (projectCharacterRank.get(resolveCharacterId(right.targetId ?? "", data.characterRedirects)) ?? Number.MAX_SAFE_INTEGER));
  const projectLibraryAssets = projectLibraryTab === "character" ? projectCharacterAssets : projectLibraryTab === "scene" ? projectSceneAssets : data.assets.filter(asset => asset.purpose === "cover");
  const openProjectLibrary = (nextTab: "character" | "scene" | "cover" | "video" | "first-frame") => {
    setProjectLibraryTab(nextTab);
    setProjectCharacterFilter("");
    setProjectCharacterSearch("");
    setProjectCharacterStyle("");
    setProjectCharactersWithoutPrimary(false);
    setProjectSceneChapterFilter("");
    setProjectSceneChapterInput("");
    setProjectScenesNotInserted(false);
    setProjectLibraryOpen(true);
  };
  const openCharacter = (id: string) => {
    const canonicalId = resolveCharacterId(id, data.characterRedirects);
    const character = data.characters.items.find(item => item.id === canonicalId);
    setInitialJob(null); setTab("character");
    if (character) setSelectedCharacter(character);
    else {
      const index = data.characterIndex.findIndex(item => item.id === canonicalId);
      if (index >= 0) { pendingInitialCharacter.current = canonicalId; setSelectedCharacter(null); queryCharacters(Math.floor(index / 5) + 1, ""); }
      else setError("此任务对应的角色已不存在，请刷新角色资料。");
    }
  };
  const setCover = async (assetId: string | null, crop?: ThumbnailCrop) => {
    await client.request("PUT", client.path(projectId, "/cover"), { assetId, ...(crop ? { thumbnailCrop: crop } : {}) });
    announceIllustrationChange(projectId, "cover");
  };
  const removeAsset = async (asset: ImageAsset) => {
    await client.remove(projectId, asset.id);
    setInsertAsset(value => value?.id === asset.id ? null : value);
    setGlobalInsertAsset(value => value?.id === asset.id ? null : value);
    announceIllustrationChange(projectId, "placement");
    announceIllustrationChange(projectId, "cover");
    await refresh();
    setNotice("图片已删除，正文中的相关插图及封面、主立绘绑定已同步解除。");
  };
  const reuseJob = (job: ImageJob) => {
    if (removedJobs.current.has(job.id)) return;
    if (job.request.purpose === "cover" && !coverOnly) { setError("请在项目封面编辑中载入此任务。"); return; }
    if (job.request.purpose === "character") openCharacter(job.request.targetId ?? "");
    if (job.request.purpose === "scene") { setTab("scene"); setSelectedSceneId(job.request.targetId ?? ""); }
    setInitialJob(job);
  };
  const mergedCharacter = async (target: Character) => {
    if (mergingCharacter) drafts.current.delete(`character/${mergingCharacter.id}`);
    pendingInitialCharacter.current = target.id;
    setSelectedCharacter(target); setInitialJob(null); setEditing(false); setTab("character");
    setSearch(""); setSearchInput("");
    await refresh();
    setNotice(`已合并到「${target.name}」，立绘已在该角色资产库共同管理。`);
  };
  const cacheDraft = (draft: GeneratorDraft, source: DraftHistorySource) => {
    const { sourceJobId } = source;
    const sourcePromptDraftId = draft.promptDraft?.id ?? source.sourcePromptDraftId;
    const removed = sourcePromptDraftId ? removedPromptDrafts.current.has(sourcePromptDraftId) : Boolean(sourceJobId && removedJobs.current.has(sourceJobId));
    drafts.current.set(draftKey, removed ? { draft: { ...draft, promptDraft: null, effectivePrompt: "" } }
      : { draft, sourceJobId: sourceJobId && !removedJobs.current.has(sourceJobId) ? sourceJobId : undefined, sourcePromptDraftId });
  };
  return <div className="ri-workspace"><div className="ri-workspace-heading"><div><p className="ri-eyebrow">{data.projectName}</p><h1>{coverOnly ? "封面编辑与生成" : "媒体工作台"}</h1></div><div className="ri-actions"><button type="button" disabled={loading || busy} onClick={() => void refresh()}>{loading ? "正在刷新…" : "刷新资料"}</button>{!coverOnly ? <button type="button" onClick={() => openProjectLibrary(tab === "character" ? "character" : (tab === "video" || tab === "custom-video") ? "first-frame" : tab === "scene" ? "scene" : "cover")}>项目资产库</button> : null}{!coverOnly && (tab === "scene" || tab === "character") ? <button type="button" className="ri-primary" disabled={loading || busy} onClick={() => setBatchDialogOpen(true)}>{activeBatch && ["queued", "running", "cancelling"].includes(activeBatch.status) ? "查看一键生成" : "一键生成"}</button> : null}{coverOnly ? <button type="button" disabled={busy} onClick={() => void perform(async () => { const asset = await client.importImage(projectId, "cover", null); if (asset) { await setCover(asset.id); setNotice("封面已上传并应用。"); } })}>上传封面</button> : null}</div></div>
    <Notice error>{error}</Notice><Notice>{notice}</Notice>
    {uncertainAssets.length ? <Notice><p>历史图片归属无法确认，已保留当前资产库。</p><details className="ri-recovery-notice"><summary>查看相关角色或图片（{uncertainAssets.length} 张）</summary><p>{uncertainCharacterNames.join("、")}</p></details></Notice> : null}
    {!coverOnly ? <nav className="ri-tabs" aria-label="媒体工作台分类">{([{ id: "character", label: "角色立绘" }, { id: "scene", label: "场景插图" }, { id: "video", label: "场景视频" }, { id: "custom-video", label: "视频定制" }, { id: "jobs", label: "生成记录" }] as const).map(item => <button type="button" key={item.id} className={tab === item.id ? "ri-active" : ""} aria-current={tab === item.id ? "page" : undefined} onClick={() => { setTab(item.id); setInitialJob(null); setReusedVideo(undefined); }}>{item.label}{item.id === "jobs" && pending ? <span className="ri-badge">进行中</span> : null}</button>)}</nav> : null}
    {coverOnly || tab !== "jobs" && tab !== "custom-video" ? <div className="ri-workspace-grid"><aside className="ri-sidebar">
      {coverOnly ? <section><h2>当前封面</h2>{currentCover ? <><AssetImage asset={currentCover} client={client} thumbnail label="当前完整项目封面" /><div className="ri-actions"><button type="button" onClick={() => setCropping(true)}>调整缩略图</button><button type="button" disabled={busy} onClick={() => void perform(() => setCover(null))}>恢复占位封面</button></div></> : <Empty title="RENovel">上传或生成一张封面，为作品添加专属画面。</Empty>}</section> : tab === "character" ? <section><div className="ri-actions"><h2>作品角色</h2><button type="button" disabled={busy || loading || data.characterIndex.length < 2} onClick={() => setSmartMergeOpen(true)}>智能合并</button></div><p className="ri-hint">按出现概率排序，每页 5 位 · 已总结 {data.characters.summarizedChapters} 章</p><form className="ri-search" onSubmit={event => { event.preventDefault(); queryCharacters(1, searchInput); }}><input aria-label="搜索作品角色" value={searchInput} onChange={event => setSearchInput(event.target.value)} placeholder="搜索姓名或别名" /><button type="submit">搜索</button></form>
        {!data.characters.items.length ? <Empty title="没有匹配角色">先完成章节总结，或修改搜索词。</Empty> : <div className="ri-character-list">{data.characters.items.map(character => <article className={selectedCharacter?.id === character.id ? "ri-character-row ri-selected" : "ri-character-row"} key={character.id}><button type="button" className={selectedCharacter?.id === character.id ? "ri-character ri-selected" : "ri-character"} onClick={() => { setSelectedCharacter(character); setInitialJob(null); }}><span className="ri-character-top"><strong>{character.name}</strong><span>{Math.round(character.appearanceProbability * 100)}%</span></span><small>{character.appearanceChapters} / {character.summarizedChapters} 章出现</small>{character.aliases.length ? <small>别名：{character.aliases.join("、")}</small> : null}<p>{character.description || "尚无外观描述，可编辑补充"}</p></button><div className="ri-character-row-actions"><button type="button" aria-label={`合并角色：${character.name}`} disabled={busy} onClick={() => setMergingCharacter(character)}>合并</button></div></article>)}</div>}
        <Pager page={data.characters.page} totalPages={data.characters.totalPages} total={data.characters.total} onChange={next => queryCharacters(next)} /><button type="button" disabled={busy} onClick={() => void perform(async () => { await client.request("POST", client.path(projectId, "/characters/refresh")); })}>从总结刷新角色</button>
      </section> : <section><h2>已识别场景</h2><p className="ri-hint">仅展示当前总结中已有的识别场景，生成要求不会修改这些内容。</p><label className="ri-field"><span>章节</span><select value={chapter} onChange={event => { setChapter(event.target.value); setScenePage(1); }}><option value="">全部章节</option>{chapters.map(scene => <option value={scene.source.chapterId} key={scene.source.chapterId}>{sceneChapterLabel(scene)}</option>)}</select></label>{!scenes.length ? <Empty title="暂无识别场景">先完成章节总结与场景识别。</Empty> : <div className="ri-scene-list">{scenes.slice((Math.min(scenePage, scenePages) - 1) * 5, Math.min(scenePage, scenePages) * 5).map(scene => <button type="button" key={scene.id} className={scene.id === selectedSceneId ? "ri-scene ri-selected" : "ri-scene"} onClick={() => { setSelectedSceneId(scene.id); setInitialJob(null); }}><strong>{sceneDisplayLabel(scene, sceneNumbers.get(scene.id) ?? 1)}</strong><p>{scene.evidence || "选择场景以确认画面内容"}</p>{scene.reviewRequired ? <small>需要确认原文位置</small> : null}</button>)}</div>}<Pager page={Math.min(scenePage, scenePages)} totalPages={scenePages} total={scenes.length} onChange={setScenePage} /></section>}
    </aside><main className="ri-main" ref={panel}>{tab === "video" && !coverOnly
      ? activeScene ? <VideoComposer key={activeScene.id + "/" + activeScene.source.summaryRevisionId + "/" + videoOpenVersion}
          project={projectId} scene={activeScene} title={sceneDisplayLabel(activeScene, sceneNumbers.get(activeScene.id) ?? 1)}
          workspace={data} client={client} reused={reusedVideo?.input?.source?.kind === "scene" && reusedVideo.input.source.sceneId === activeScene.id && reusedVideo.input.source.sceneRevision === activeScene.source.summaryRevisionId
            ? reusedVideo : reusedVideo ? { videoPrompt: reusedVideo.videoPrompt } : undefined}
          onOpenRecords={() => { setVideoHistory(true); setTab("jobs"); }} />
        : <Empty title="选择一个场景">选定场景后可起草提示词和生成视频。</Empty>
      : purpose === "cover" || targetId ? <>
      {purpose === "character" && selectedCharacter ? <div className="ri-target-summary"><div><p>{selectedCharacter.description}</p><p className="ri-hint">{selectedCharacter.primaryPortraitAssetId ? "已有主立绘，场景图生图会默认选用；可在下方资产库切换。" : targetAssets.length ? "尚未设置主立绘，可在下方资产库指定。" : "首张立绘会自动成为主图，之后可在资产库切换。"}</p></div><button type="button" onClick={() => setEditing(true)}>编辑角色资料</button></div> : null}
      <GenerationPanel key={`${purpose}/${targetId}/${initialJob?.id ?? "new"}`} projectId={projectId} purpose={purpose} targetId={targetId} title={purpose === "cover" ? "制作作品封面" : purpose === "character" ? selectedCharacter?.name ?? "角色" : activeScene ? sceneDisplayLabel(activeScene, sceneNumbers.get(activeScene.id) ?? 1) : "场景插图"} scene={activeScene ?? undefined} workspace={data} client={client} onRefresh={refresh} onJob={job => setData(value => value ? { ...value, jobs: [job, ...value.jobs.filter(item => item.id !== job.id)] } : value)} onOpenCharacter={openCharacter} initialJob={initialJob} savedDraft={drafts.current.get(draftKey)?.draft} sourceHistory={drafts.current.get(draftKey)} onDraftChange={cacheDraft} />
      {batchReturn && purpose === "scene" ? <div className="ri-batch-return"><span>正在查看一键生成的场景插图</span><button type="button" disabled={returningToBatch} onClick={() => void returnToBatch()}>{returningToBatch ? "正在读取进度…" : "返回生成进度"}</button></div> : null}
      <AssetLibrary focusTarget={purpose === "scene" ? assetFocus : null} key={`${purpose}/${targetId}/assets`} assets={targetAssets} jobs={data.jobs} models={data.models} client={client} coverId={data.cover?.assetId} primaryPortraitId={purpose === "character" ? selectedCharacter?.primaryPortraitAssetId : null} onSetPrimaryPortrait={purpose === "character" && targetId ? async assetId => { await client.setPrimaryPortrait(projectId, targetId, assetId); await refresh(); setNotice(assetId ? "主立绘已更新，之后选入场景时会默认使用。" : "已取消主立绘，现有图片和已选参考版本保持不变。"); } : undefined} onApplyCover={purpose === "cover" ? async asset => { await setCover(asset.id); await refresh(); } : undefined} onInsert={purpose === "scene" ? setInsertAsset : undefined} isInserted={purpose === "scene" ? asset => data.placements.some(placement => placement.sceneId === targetId && placement.assetId === asset.id) : undefined} onRemove={removeAsset} onSaved={() => setNotice("图片已保存。")} />
    </> : <Empty title={purpose === "scene" ? "选择一个场景" : "选择一个角色"}>选择后可生成、管理图片并查看历史资产。</Empty>}</main></div> : null}
    {tab === "custom-video" && !coverOnly ? <VideoComposer key={projectId + "/custom/" + videoOpenVersion} project={projectId} title="视频定制"
      workspace={data} client={client} reused={reusedVideo} onOpenRecords={() => { setVideoHistory(true); setTab("jobs"); }} /> : null}
    {tab === "jobs" && !coverOnly ? <div className="ri-tabs" aria-label="生成记录类型">
      <button type="button" aria-pressed={!videoHistory} className={!videoHistory ? "ri-active" : ""} onClick={() => setVideoHistory(false)}>图片记录</button>
      <button type="button" aria-pressed={videoHistory} className={videoHistory ? "ri-active" : ""} onClick={() => setVideoHistory(true)}>视频记录</button>
    </div> : null}
    {tab === "jobs" && videoHistory && !coverOnly ? <VideoRecords project={projectId} client={client} onOpenComposer={(sceneId, reused) => {
      if (!sceneId) { setReusedVideo(reused); setVideoOpenVersion(value => value + 1); setTab("custom-video"); setError(""); return; }
      const scene = data.scenes.find(item => item.id === sceneId);
      if (!scene) { setError("这个视频所属的场景已不在当前识别结果中。"); return; }
      const sameChapter = data.scenes.filter(item => item.source.chapterId === scene.source.chapterId);
      setChapter(scene.source.chapterId); setScenePage(Math.floor(sameChapter.indexOf(scene) / 5) + 1);
      setSelectedSceneId(sceneId); setReusedVideo(reused); setVideoOpenVersion(value => value + 1); setTab("video"); setError("");
    }} /> : null}
    {(tab === "jobs" && !videoHistory) || coverOnly ? <JobHistory jobs={coverOnly ? data.jobs.filter(job => job.request.purpose === "cover") : data.jobs} projectId={projectId} client={client} onRefresh={refresh} onReuse={reuseJob} /> : null}
    {editing && selectedCharacter ? <CharacterEditor character={selectedCharacter} projectId={projectId} client={client} onSaved={refresh} onClose={() => setEditing(false)} /> : null}
    {mergingCharacter ? <CharacterMergeDialog source={mergingCharacter} characters={data.characterIndex} projectId={projectId} client={client} onMerged={mergedCharacter} onClose={() => setMergingCharacter(null)} /> : null}
    {smartMergeOpen ? <SmartCharacterMergeDialog projectId={projectId} characters={data.characterIndex} client={client} onClose={() => setSmartMergeOpen(false)} onMerged={async () => { drafts.current.clear(); setPage(1); setSearch(""); setSearchInput(""); await refresh(); }} /> : null}
    {cropping && currentCover ? <CoverCrop asset={currentCover} initial={data.cover?.thumbnailCrop} client={client} onClose={() => setCropping(false)} onSave={async crop => { await setCover(currentCover.id, crop); await refresh(); }} /> : null}
    {insertAsset && activeScene ? <InsertReader projectId={projectId} scene={activeScene} asset={insertAsset} client={client} onClose={() => setInsertAsset(null)} onInserted={async () => { announceIllustrationChange(projectId, "placement"); setNotice("插图已插入，合并输出可查看正文与插画。"); await refresh(); }} onRemoved={async () => { announceIllustrationChange(projectId, "placement"); setNotice("插图已从正文移除，原图仍保存在资产库。"); await refresh(); }} /> : null}
    {projectLibraryOpen ? <div className="ri-modal-mask ri-project-library-mask" inert={Boolean(globalInsertAsset)} aria-hidden={globalInsertAsset ? true : undefined} style={{ visibility: globalInsertAsset ? "hidden" : undefined }} onClick={event => { if (event.target === event.currentTarget) setProjectLibraryOpen(false); }}><section className="ri-modal ri-project-library-modal" role="dialog" aria-modal="true" aria-label="项目资产库"><header><div><h2>项目资产库</h2><p className="ri-hint">集中查看本项目已生成的立绘、插画、视频和封面。</p></div><button type="button" onClick={() => setProjectLibraryOpen(false)}>关闭</button></header><div className="ri-project-library-tabs" role="tablist" aria-label="项目资产类型"><button type="button" role="tab" aria-selected={projectLibraryTab === "character"} className={projectLibraryTab === "character" ? "ri-active" : ""} onClick={() => { setProjectLibraryTab("character"); setProjectCharacterFilter(""); setProjectCharacterSearch(""); }}>角色立绘 <span>{data.assets.filter(asset => asset.purpose === "character").length}</span></button><button type="button" role="tab" aria-selected={projectLibraryTab === "scene"} className={projectLibraryTab === "scene" ? "ri-active" : ""} onClick={() => { setProjectLibraryTab("scene"); setProjectSceneChapterFilter(""); setProjectSceneChapterInput(""); }}>场景插画 <span>{data.assets.filter(asset => asset.purpose === "scene").length}</span></button><button type="button" role="tab" aria-selected={projectLibraryTab === "cover"} className={projectLibraryTab === "cover" ? "ri-active" : ""} onClick={() => setProjectLibraryTab("cover")}>封面 <span>{data.assets.filter(asset => asset.purpose === "cover").length}</span></button><button type="button" role="tab" aria-selected={projectLibraryTab === "video"} className={projectLibraryTab === "video" ? "ri-active" : ""} onClick={() => setProjectLibraryTab("video")}>视频</button><button type="button" role="tab" aria-selected={projectLibraryTab === "first-frame"} className={projectLibraryTab === "first-frame" ? "ri-active" : ""} onClick={() => setProjectLibraryTab("first-frame")}>场景首帧</button></div><div className="ri-modal-content" ref={projectLibraryContent}>{projectLibraryTab === "character" ? <div className="ri-project-library-filter ri-project-library-character-filter" aria-label="角色筛选"><label className="ri-field"><span>立绘风格</span><select className="ri-project-library-selector" aria-label="立绘风格" value={projectCharacterStyle} onChange={event => setProjectCharacterStyle(event.target.value as StyleId | "")}><option value="">全部风格</option>{IMAGE_STYLES.map(style => <option value={style.id} key={style.id}>{style.label}</option>)}</select></label><label className="ri-field"><span>角色（仅显示已有立绘，按出现概率排序）</span><select className="ri-project-library-selector" value={projectCharacterFilter} onChange={event => setProjectCharacterFilter(event.target.value)}><option value="">全部角色</option>{projectCharacterOptions.filter(character => !projectCharacterSearch.trim() || character.name.toLocaleLowerCase().includes(projectCharacterSearch.trim().toLocaleLowerCase())).map(character => <option value={character.id} key={character.id}>{character.name}</option>)}</select></label><label className="ri-field"><span>搜索角色名</span><input value={projectCharacterSearch} onChange={event => setProjectCharacterSearch(event.target.value)} placeholder="输入角色名关键词" /></label><label className="ri-check ri-project-library-status-filter"><input type="checkbox" checked={projectCharactersWithoutPrimary} onChange={event => setProjectCharactersWithoutPrimary(event.target.checked)} /><span>未设置主立绘</span></label></div> : projectLibraryTab === "scene" ? <div className="ri-project-library-filter" aria-label="章节筛选"><label className="ri-field"><span>章节（按章节顺序）</span><select className="ri-project-library-selector" value={projectSceneChapterFilter} onChange={event => { const value = event.target.value; setProjectSceneChapterFilter(value); const selected = projectSceneChapters.find(chapterItem => chapterItem.id === value); setProjectSceneChapterInput(selected ? String(selected.order + 1) : ""); }}><option value="">全部章节</option>{projectSceneChapters.map(chapterItem => <option value={chapterItem.id} key={chapterItem.id}>第{chapterItem.order + 1}章 · {chapterItem.label.replace(/^第\d+章\s*/, "")}</option>)}</select></label><label className="ri-field"><span>输入章节编号</span><input type="number" min={1} step={1} value={projectSceneChapterInput} onChange={event => { const value = event.target.value; setProjectSceneChapterInput(value); const order = Number(value); const selected = Number.isInteger(order) && order > 0 ? projectSceneChapters.find(chapterItem => chapterItem.order + 1 === order) : undefined; setProjectSceneChapterFilter(selected?.id ?? ""); }} placeholder="例如 2" /></label><label className="ri-check ri-project-library-status-filter"><input type="checkbox" checked={projectScenesNotInserted} onChange={event => setProjectScenesNotInserted(event.target.checked)} /><span>未插入正文</span></label></div> : null}{projectLibraryTab === "video" ? <VideoRecords project={projectId} client={client} assetsOnly /> : projectLibraryTab === "first-frame" ? <FirstFrameLibrary project={projectId} client={client} /> : <AssetLibrary key={JSON.stringify([projectLibraryTab, projectCharacterFilter, projectCharacterSearch, projectCharacterStyle, projectCharactersWithoutPrimary, projectSceneChapterFilter, projectScenesNotInserted])} onPageChange={scrollProjectLibraryToTop} emptyState={projectLibraryTab === "character" && (projectCharacterFilter || projectCharacterSearch.trim() || projectCharacterStyle || projectCharactersWithoutPrimary) ? { title: "没有匹配的立绘", description: "请调整角色、角色名、风格或主立绘状态筛选。" } : projectLibraryTab === "scene" && (projectSceneChapterFilter || projectScenesNotInserted) ? { title: "没有匹配的插画", description: "请调整章节或正文插入状态筛选。" } : undefined} assets={projectLibraryAssets} jobs={data.jobs} models={data.models} client={client} onApplyCover={projectLibraryTab === "cover" ? async asset => { await setCover(asset.id); await refresh(); setNotice("封面已应用。"); } : undefined} onInsert={projectLibraryTab === "scene" ? setGlobalInsertAsset : undefined} isInserted={projectLibraryTab === "scene" ? asset => projectInsertedAssetIds.has(asset.id) : undefined} onRemove={removeAsset} onSaved={() => setNotice("图片已保存。")} heading={projectLibraryTab === "character" ? "角色立绘资产库" : projectLibraryTab === "scene" ? "场景插画资产库" : "封面资产库"} description={projectLibraryTab === "scene" ? "按章节顺序展示，原图按实际比例完整显示" : projectLibraryTab === "character" ? "按角色出现率从高到低展示" : "原图按实际比例完整显示"} assetContext={projectAssetContext} isPrimaryPortrait={projectLibraryTab === "character" ? asset => { const character = data.characterIndex.find(item => item.id === resolveCharacterId(asset.targetId ?? "", data.characterRedirects)); return character?.primaryPortraitAssetId === asset.id; } : undefined} onSetPrimaryPortrait={projectLibraryTab === "character" ? async (assetId, asset) => { const characterId = asset?.targetId ? resolveCharacterId(asset.targetId, data.characterRedirects) : null; if (!characterId) throw new Error("这张立绘没有对应的角色，无法设置主立绘。"); await client.setPrimaryPortrait(projectId, characterId, assetId); await refresh(); setNotice(assetId ? "主立绘已更新。" : "已取消主立绘。"); } : undefined} />}</div></section></div> : null}
    {globalInsertAsset && data.scenes.find(scene => scene.id === globalInsertAsset.targetId) ? <InsertReader projectId={projectId} scene={data.scenes.find(scene => scene.id === globalInsertAsset.targetId)!} asset={globalInsertAsset} client={client} onClose={() => setGlobalInsertAsset(null)} onInserted={async () => { announceIllustrationChange(projectId, "placement"); setNotice("插图已插入，合并输出可查看正文与插画。"); await refresh(); }} onRemoved={async () => { announceIllustrationChange(projectId, "placement"); setNotice("插图已从正文移除，原图仍保存在资产库。"); await refresh(); }} /> : null}
    {batchDialogOpen && !coverOnly && tab === "character" ? <CharacterBatchGenerationDialog projectId={projectId} projectName={data.projectName} client={client} initialBatch={batchDialogInitial ?? (activeBatch && ["queued", "running", "cancelling"].includes(activeBatch.status) ? activeBatch : null)} onClose={() => { setBatchDialogOpen(false); setBatchDialogInitial(null); }} onStarted={handleBatchStarted} onOpenCharacter={id => { setBatchDialogOpen(false); setBatchDialogInitial(null); pendingInitialCharacter.current = id; const index = data.characterIndex.findIndex(character => character.id === id); if (index >= 0) { setPage(Math.floor(index / 5) + 1); setSearch(""); setSearchInput(""); setSelectedCharacter(data.characterIndex[index]); } }} /> : null}
    {batchDialogOpen && !coverOnly && tab === "scene" ? <BatchGenerationDialog projectId={projectId} client={client} workspace={data} initialBatch={batchDialogInitial ?? (activeBatch && ["queued", "running", "cancelling"].includes(activeBatch.status) ? activeBatch : null)} restorePosition={batchDialogInitial?.id === batchReturn?.batchId ? batchReturn ?? undefined : undefined} onOpenSceneAsset={openSceneAsset} onClose={() => { navigationRequest.current += 1; setBatchDialogOpen(false); setBatchDialogInitial(null); }} onStarted={handleBatchStarted} /> : null}
  </div>;
}
