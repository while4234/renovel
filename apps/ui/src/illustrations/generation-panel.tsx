import { GenerationModeSelector, ImageDimensionFields, ImageStyleSelector, PromptModelSelector, PromptTemplateSelector } from "./generation-settings";
import { useEffect, useMemo, useRef, useState } from "react";
import { historyChangeAffectsProject, type IllustrationClient, type ImageJobsChange } from "./client";
import { IMAGE_JOBS_CHANGED_EVENT } from "./background-job-state";
import type { Capabilities, CharacterIndexEntry, GeneratorDraft, ImageAsset, ImageInput, ImageJob, IllustrationPurpose, PromptDraft, Scene, Workspace } from "./types";
import { changeMode, changeSceneParticipants, imageInput, IMAGE_STYLES, initialDraft, inputCharactersChanged, isLegacyPromptTemplate, PromptEditGuard, PURPOSE_LABELS, referenceCapacity, referenceIssues, resolveDraftCharacters, resolveInputCharacters, RUNNING_STATUSES, sameIllustrationTarget, sceneCandidateCharacters, sceneParticipantSelection, selectCharacterReference, supportedSize, withPrimaryPortraits } from "./state";
import { AssetImage, Notice, Pager } from "./components";
import { GenerationProgress } from "./generation-progress";
import { cacheSceneInstructions, loadSceneInstructions, savedSceneInstructions } from "./scene-instructions";
import { preferredImageSize, resolutionOptions, sizesForResolution, sizeForNewResolution } from "./state";
import { createRequestId } from "../request-id";

function loadPreferences(projectId: string): Partial<GeneratorDraft> {
  try {
    const value = JSON.parse(localStorage.getItem(`renovel.illustrations.preferences.v2.${projectId}`) ?? "{}");
    return {
      ...(typeof value.requestedSize === "string" ? { requestedSize: value.requestedSize } : {}),
      ...(typeof value.modelId === "string" ? { modelId: value.modelId } : {}),
      ...(typeof value.promptModelId === "string" ? { promptModelId: value.promptModelId } : {}),
    };
  } catch { return {}; }
}
function savePreferences(projectId: string, draft: GeneratorDraft, sizeWasSelected: boolean): void {
  try { localStorage.setItem(`renovel.illustrations.preferences.v2.${projectId}`, JSON.stringify({
    ...(sizeWasSelected ? { requestedSize: draft.requestedSize } : {}),
    modelId: draft.modelId,
    ...(draft.promptModelId ? { promptModelId: draft.promptModelId } : {}),
  })); } catch { /* In restricted storage the current session retains the explicit choice. */ }
}
export interface DraftHistorySource { sourceJobId?: string; sourcePromptDraftId?: string | null }
type PromptTemplateOption = { id: string; name: string };

export function GenerationPanel({ projectId, purpose, targetId, title, scene: suppliedScene, workspace, client, onRefresh, onJob, onOpenCharacter, initialJob, savedDraft, sourceHistory, onDraftChange }: {
  projectId: string; purpose: IllustrationPurpose; targetId: string | null; title: string; scene?: Scene;
  workspace: Workspace; client: IllustrationClient; onRefresh: () => Promise<void>; onJob: (job: ImageJob) => void;
  onOpenCharacter: (id: string) => void; initialJob?: ImageJob | null;
  savedDraft?: GeneratorDraft; onDraftChange?: (draft: GeneratorDraft, source: DraftHistorySource) => void;
  sourceHistory?: DraftHistorySource;
}) {
  const scene = purpose === "scene" ? suppliedScene : undefined;
  const initialInput = initialJob ? resolveInputCharacters(initialJob.request, workspace.characterRedirects) : null;
  const initialCharactersChanged = Boolean(initialJob && initialInput && inputCharactersChanged(initialJob.request, initialInput));
  const characters = useMemo<CharacterIndexEntry[]>(() => [...new Map([...workspace.characterIndex, ...workspace.characters.items].map(character => [character.id, character])).values()], [workspace.characterIndex, workspace.characters.items]);
  const canonicalSavedDraft = savedDraft ? resolveDraftCharacters(savedDraft, workspace.characterRedirects, characters, workspace.assets) : undefined;
  const savedCharactersChanged = Boolean(savedDraft && canonicalSavedDraft !== savedDraft);
  const selection = scene ? sceneParticipantSelection(scene, initialInput?.participantCharacterIds ?? canonicalSavedDraft?.participantCharacterIds) : null;
  if (selection && initialInput && initialJob && initialInput.participantCharacterIds.length < initialJob.request.participantCharacterIds.length) selection.requiresConfirmation = true;
  const [participantConfirmationRequired, setParticipantConfirmationRequired] = useState(Boolean(selection?.requiresConfirmation || canonicalSavedDraft?.participantSelectionRequired));
  const [excludedParticipants, setExcludedParticipants] = useState(canonicalSavedDraft?.excludedParticipantIds ?? selection?.excludedIds ?? []);
  const [draft, setDraft] = useState<GeneratorDraft>(() => {
    const value = initialDraft({
      ...loadPreferences(projectId), participantCharacterIds: scene?.draft?.characterIds ?? [], userInstructions: loadSceneInstructions(projectId, scene),
      ...canonicalSavedDraft, ...(initialInput ? { ...initialInput, promptDraft: null, ...(initialCharactersChanged ? { effectivePrompt: "" } : {}) } : {}),
    });
    if (!selection) return value;
    return selection.requiresConfirmation || canonicalSavedDraft?.participantSelectionRequired
      ? changeSceneParticipants(value, selection.selectedIds, characters, workspace.assets)
      : withPrimaryPortraits({ ...value, participantCharacterIds: selection.selectedIds }, characters, workspace.assets);
  });
  const [caps, setCaps] = useState<Capabilities>({ sizes: [], modes: [] });
  const [promptModels, setPromptModels] = useState<PromptTemplateOption[]>([]);
  const [promptTemplates, setPromptTemplates] = useState<PromptTemplateOption[]>([]);
  const [capError, setCapError] = useState("");
  const [promptBusy, setPromptBusy] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const [notice, setNotice] = useState(initialCharactersChanged ? "任务中的角色已合并；已载入对应角色和参数，请重新起草提示词。原任务记录保持不变。" : savedCharactersChanged ? "草稿中的角色已合并，已载入对应角色的立绘，请重新起草提示词。" : "");
  const [history, setHistory] = useState<{draft: PromptDraft; input: ImageInput | null}[] | null>(null);
  const [historyPage, setHistoryPage] = useState(1);
  const [actorSearch, setActorSearch] = useState("");
  const [actorPage, setActorPage] = useState(1);
  const guard = useRef(new PromptEditGuard());
  const mounted = useRef(true);
  const sceneRevision = useRef(scene?.draft?.revision ?? 0);
  const savedSceneKey = useRef(scene?.draft?.charactersConfirmed ? JSON.stringify([savedSceneInstructions(scene), scene.draft.characterIds]) : "");
  const promptRequestId = useRef("");
  const modelEdited = useRef(false);
  const promptModelEdited = useRef(false);
  const preferPortraitForModel = useRef(false);
  const sizeEdited = useRef(Boolean(loadPreferences(projectId).requestedSize || savedDraft?.requestedSize || initialJob?.request.requestedSize));
  const submitting = useRef(false);
  const removedDrafts = useRef(new Set<string>());
  const currentDraft = useRef(draft); currentDraft.current = draft;
  const sourcePromptId = useRef(initialJob?.request.promptDraftId ?? sourceHistory?.sourcePromptDraftId);
  const sourceJobId = useRef(initialJob?.id ?? sourceHistory?.sourceJobId);
  useEffect(() => {
    const removeHistory = (event: Event) => {
      const change = (event as CustomEvent<ImageJobsChange | undefined>).detail;
      if (!historyChangeAffectsProject(change, projectId)) return;
      for (const id of change?.deletedPromptDraftIds ?? []) removedDrafts.current.add(id);
      setHistory(rows => rows?.filter(row => !removedDrafts.current.has(row.draft.id)) ?? null);
      const promptId = currentDraft.current.promptDraft?.id ?? sourcePromptId.current;
      const removed = promptId ? removedDrafts.current.has(promptId) : Boolean(sourceJobId.current && change?.deletedJobIds?.includes(sourceJobId.current));
      if (removed) {
        sourcePromptId.current = undefined; sourceJobId.current = undefined;
        setDraft(value => ({ ...value, promptDraft: null, effectivePrompt: "" }));
      } else if (sourceJobId.current && change?.deletedJobIds?.includes(sourceJobId.current)) sourceJobId.current = undefined;
    };
    window.addEventListener(IMAGE_JOBS_CHANGED_EVENT, removeHistory);
    return () => window.removeEventListener(IMAGE_JOBS_CHANGED_EVENT, removeHistory);
  }, [projectId]);
  useEffect(() => { if (history) setHistoryPage(value => Math.min(value, Math.max(1, Math.ceil(history.length / 5)))); }, [history]);
  useEffect(() => { onDraftChange?.({ ...draft, participantSelectionRequired: participantConfirmationRequired, excludedParticipantIds: excludedParticipants }, { sourceJobId: sourceJobId.current, sourcePromptDraftId: draft.promptDraft?.id ?? sourcePromptId.current }); }, [draft, participantConfirmationRequired, excludedParticipants, onDraftChange]);
  useEffect(() => { if (scene) cacheSceneInstructions(projectId, scene, draft.userInstructions); }, [projectId, scene?.id, scene?.draft?.description, draft.userInstructions]);
  useEffect(() => () => { mounted.current = false; guard.current.cancel(); if (promptRequestId.current) void client.cancelPrompt(projectId, promptRequestId.current).catch(() => undefined); }, [client, projectId]);
  const names = useMemo(() => new Map(characters.map(character => [character.id, character.name])), [characters]);
  const model = workspace.models.find(item => item.id === draft.modelId);
  const assets = workspace.assets;
  const references = draft.referenceAssetIds.map(id => assets.find(asset => asset.id === id)).filter((asset): asset is ImageAsset => Boolean(asset));
  const issues = referenceIssues(purpose, draft, assets, names);
  const capacity = referenceCapacity(purpose, draft, caps.maxReferenceImages);
  const candidates = scene ? sceneCandidateCharacters(scene, characters, actorSearch) : [];
  const candidatePages = Math.max(1, Math.ceil(candidates.length / 5));
  const currentActorPage = Math.min(actorPage, candidatePages);
  const targetJobs = workspace.jobs.filter(job => job.request.purpose === purpose && sameIllustrationTarget(purpose, job.request.targetId, targetId, workspace.characterRedirects));
  const activeJobs = targetJobs.filter(job => RUNNING_STATUSES.has(job.status));
  const candidateSignature = JSON.stringify(scene?.candidateCharacterIds ?? []);
  const redirectSignature = JSON.stringify(workspace.characterRedirects ?? {});
  useEffect(() => {
    sceneRevision.current = scene?.draft?.revision ?? 0;
    savedSceneKey.current = scene?.draft?.charactersConfirmed ? JSON.stringify([savedSceneInstructions(scene), scene.draft.characterIds]) : "";
  }, [scene?.id, scene?.draft?.revision]);
  useEffect(() => {
    if (!scene) return;
    const resolvedDraft = resolveDraftCharacters(draft, workspace.characterRedirects, characters, assets);
    const currentSelection = sceneParticipantSelection(scene, resolvedDraft.participantCharacterIds);
    const redirected = resolvedDraft !== draft;
    if (!currentSelection.requiresConfirmation && !redirected) return;
    guard.current.edit();
    setParticipantConfirmationRequired(Boolean(currentSelection.requiresConfirmation || resolvedDraft.participantSelectionRequired));
    setExcludedParticipants(previous => [...new Set([...previous, ...currentSelection.excludedIds])]);
    setDraft(changeSceneParticipants(resolvedDraft, currentSelection.selectedIds, characters, assets));
    if (redirected) setNotice("草稿中的角色已合并，已载入对应角色的立绘，请重新起草提示词。");
  }, [candidateSignature, scene?.participantSelectionRequired, redirectSignature]);
  useEffect(() => {
    if (!draft.modelId && workspace.models.length) setDraft(value => ({ ...value, modelId: workspace.models[0].id }));
  }, [draft.modelId, workspace.models]);
  useEffect(() => {
    if (loadPreferences(projectId).modelId || initialJob || savedDraft?.modelId) return;
    let active = true;
    void client.command<{ defaults: { imageModelId?: string } }>("get_global_defaults").then(result => {
      if (active && !modelEdited.current && result.defaults.imageModelId && workspace.models.some(item => item.id === result.defaults.imageModelId)) setDraft(value => ({ ...value, modelId: result.defaults.imageModelId! }));
    }).catch(() => undefined);
    return () => { active = false; };
  }, [client, projectId]);
  useEffect(() => {
    let active = true;
    void Promise.all([
      client.command<{ models?: unknown[] }>("list_ai_models"),
      client.command<{ defaults?: { illustrationPromptModelId?: string } }>("get_global_defaults"),
    ]).then(([catalog, defaults]) => {
      if (!active) return;
      const options = (Array.isArray(catalog.models) ? catalog.models : [])
        .filter(item => {
          const record = item && typeof item === "object" ? item as Record<string, unknown> : {};
          const provider = String(record.provider ?? "").toLowerCase();
          const protocol = String(record.protocol ?? "").toLowerCase();
          return record.modelKind !== "image" && provider !== "custom_image" && protocol !== "openai_images";
        })
        .map(item => {
          const record = item && typeof item === "object" ? item as Record<string, unknown> : {};
          const id = typeof record.id === "string" ? record.id : "";
          const name = typeof record.displayName === "string" && record.displayName.trim()
            ? record.displayName
            : typeof record.name === "string" && record.name.trim()
              ? record.name
              : typeof record.model === "string" && record.model.trim()
                ? record.model
                : id;
          return { id, name };
        })
        .filter(item => item.id);
      setPromptModels(options);
      if (promptModelEdited.current || currentDraft.current.promptModelId) return;
      const defaultId = defaults.defaults?.illustrationPromptModelId;
      if (defaultId && options.some(option => option.id === defaultId)) {
        setDraft(value => ({ ...value, promptModelId: defaultId }));
      }
    }).catch(() => { if (active) setPromptModels([]); });
    return () => { active = false; };
  }, [client, projectId]);
  useEffect(() => {
    let active = true;
    void client.command<{ templates?: unknown[] }>("list_prompt_templates").then(payload => {
      if (!active) return;
      const rows = Array.isArray(payload.templates) ? payload.templates : [];
      setPromptTemplates(rows.filter(item => item && typeof item === "object").map(item => {
        const record = item as Record<string, unknown>;
        return { id: typeof record.id === "string" ? record.id : "", name: typeof record.name === "string" && record.name.trim() ? record.name : "未命名模板" };
      }).filter(item => item.id));
    }).catch(() => { if (active) setPromptTemplates([]); });
    return () => { active = false; };
  }, [client, projectId]);
  useEffect(() => {
    let active = true; setCapError(""); setCaps({ sizes: [], modes: [] });
    void client.capabilities(draft.modelId).then(value => {
      if (!active || currentDraft.current.modelId !== draft.modelId) return;
      setCaps(value);
      const current = currentDraft.current;
      const options = resolutionOptions(value);
      const resolution = !preferPortraitForModel.current && options.some(option => option.value === current.resolution) ? current.resolution : options[0]?.value;
      const sizes = sizesForResolution(value, resolution);
      const chooseDefault = preferPortraitForModel.current || !supportedSize(current.requestedSize, sizes);
      preferPortraitForModel.current = false;
      const preferred = chooseDefault ? preferredImageSize(sizes) : current.requestedSize;
      if (preferred && (preferred !== current.requestedSize || resolution !== current.resolution)) {
        stopPrompt();
        sourcePromptId.current = undefined; sourceJobId.current = undefined;
        sizeEdited.current = true;
        setDraft(draft => ({ ...draft, requestedSize: preferred, resolution, effectivePrompt: "", promptDraft: null }));
      }
    }).catch(reason => { if (active) setCapError(reason.message ?? String(reason)); });
    return () => { active = false; };
  }, [client, draft.modelId]);
  useEffect(() => { savePreferences(projectId, draft, sizeEdited.current); }, [projectId, draft.requestedSize, draft.modelId]);
  const update = (patch: Partial<GeneratorDraft>, resetPrompt = false) => {
    if (resetPrompt || (patch.effectivePrompt !== undefined && !draft.promptDraft)) { sourcePromptId.current = undefined; sourceJobId.current = undefined; }
    if (patch.modelId !== undefined) {
      modelEdited.current = true;
      preferPortraitForModel.current = patch.modelId !== draft.modelId;
    }
    if (patch.promptModelId !== undefined) promptModelEdited.current = true;
    if (patch.requestedSize !== undefined) sizeEdited.current = true;
    guard.current.edit(); setError("");
    setDraft(value => ({ ...value, ...patch, ...(resetPrompt ? { effectivePrompt: "", promptDraft: null } : {}) }));
  };
  const chooseReference = (asset: ImageAsset, characterId?: string) => {
    update({ referenceAssetIds: characterId ? selectCharacterReference(draft, asset, characterId, assets) : [asset.id], unknownStyleConfirmed: false }, true);
  };
  const saveScene = async (force = false) => {
    if (purpose !== "scene" || !scene) return;
    const key = JSON.stringify([draft.userInstructions, draft.participantCharacterIds]);
    if (force || key !== savedSceneKey.current) { sceneRevision.current = await client.sceneDraft(projectId, scene, draft.userInstructions, draft.participantCharacterIds, sceneRevision.current); savedSceneKey.current = key; await onRefresh(); }
  };
  const confirmParticipants = async () => {
    setBusy(true); setError("");
    try { await saveScene(true); setParticipantConfirmationRequired(false); setExcludedParticipants([]); setNotice("已确认使用当前场景中的角色。"); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setBusy(false); }
  };
  const changeParticipants = (ids: string[]) => {
    guard.current.edit(); setError("");
    setDraft(value => changeSceneParticipants(value, ids, characters, assets));
  };
  const stopPrompt = () => {
    guard.current.cancel(); setPromptBusy(false);
    const requestId = promptRequestId.current; promptRequestId.current = "";
    if (requestId) void client.cancelPrompt(projectId, requestId).catch(reason => { if (mounted.current) setError(reason.message ?? String(reason)); });
  };
  const createPrompt = async () => {
    if (!canPrompt) return;
    const ticket = guard.current.begin(); const requestId = createRequestId(); promptRequestId.current = requestId; setPromptBusy(true); setError(""); setNotice("");
    try {
      await saveScene();
      if (!guard.current.accepts(ticket)) return;
      const result = await client.prompt(
        { ...imageInput(projectId, purpose, targetId, draft), contextRevision: null },
        requestId,
        draft.modelId,
        draft.promptTemplateId ?? undefined,
        draft.promptModelId ?? undefined,
      );
      if (!mounted.current) return;
      if (guard.current.accepts(ticket) && !removedDrafts.current.has(result.id)) {
        sourcePromptId.current = result.id; sourceJobId.current = undefined;
        setDraft(value => ({ ...value, effectivePrompt: result.effectivePrompt || result.generatedPrompt, promptDraft: result }));
      }
      else setNotice("提示词已返回；你已修改输入，因此保留当前内容。");
    } catch (reason) { if (mounted.current && guard.current.accepts(ticket)) setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { if (promptRequestId.current === requestId) promptRequestId.current = ""; if (mounted.current && guard.current.current(ticket)) setPromptBusy(false); }
  };
  const generate = async () => {
    if (submitting.current || !canGenerate) return;
    submitting.current = true;
    setBusy(true); setError(""); setNotice("");
    try {
      await saveScene();
      const job = await client.generate(imageInput(projectId, purpose, targetId, draft), draft.modelId, draft.effectivePrompt, draft.promptDraft?.id ?? null);
      if (mounted.current) { onJob(job); await onRefresh(); }
    } catch (reason) { if (mounted.current) setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { submitting.current = false; if (mounted.current) setBusy(false); }
  };
  const upload = async () => {
    setBusy(true); setError("");
    try { const asset = await client.importImage(projectId, purpose, targetId); if (asset) { await onRefresh(); update({ referenceAssetIds: [asset.id], unknownStyleConfirmed: false }, true); } }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); } finally { setBusy(false); }
  };
  const loadHistory = async () => {
    setError("");
    try {
      const result = await client.request<{drafts: {draft: PromptDraft; input: ImageInput | null}[]}>("GET", `/api/projects/${projectId}/illustration-prompt-drafts`);
      if (!mounted.current) return;
      setHistory(result.drafts.filter(row => !removedDrafts.current.has(row.draft.id) && row.draft.purpose === purpose && sameIllustrationTarget(purpose, row.draft.targetId, targetId, workspace.characterRedirects)));
      setHistoryPage(1);
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
  };
  const useHistory = (row: { draft: PromptDraft; input: ImageInput | null }) => {
    if (!row.input || removedDrafts.current.has(row.draft.id)) return;
    sourcePromptId.current = row.draft.id; sourceJobId.current = undefined;
    guard.current.edit();
    const input = resolveInputCharacters(row.input, workspace.characterRedirects);
    const charactersChanged = inputCharactersChanged(row.input, input);
    const options = resolutionOptions(caps);
    const resolution = options.find(option => option.value === input.resolution)?.value
      ?? options.find(option => !option.sizes || option.sizes.includes(input.requestedSize))?.value;
    const resolutionChanged = resolution !== input.resolution;
    const next = { ...draft, ...input, resolution, effectivePrompt: charactersChanged || resolutionChanged ? "" : row.draft.effectivePrompt, promptDraft: charactersChanged || resolutionChanged ? null : row.draft };
    const nextSelection = scene ? sceneParticipantSelection(scene, next.participantCharacterIds) : null;
    if (nextSelection && input.participantCharacterIds.length < row.input.participantCharacterIds.length) nextSelection.requiresConfirmation = true;
    if (nextSelection?.requiresConfirmation || participantConfirmationRequired) {
      setDraft(changeSceneParticipants(next, nextSelection?.selectedIds ?? [], characters, assets));
      setExcludedParticipants(previous => [...new Set([...previous, ...(nextSelection?.excludedIds ?? [])])]); setParticipantConfirmationRequired(true);
      setNotice("这版提示词的角色选择已不适用于当前场景。请确认有效角色后重新起草。");
    } else {
      setDraft(next); setNotice(resolutionChanged ? "已按当前模型补充分辨率，请重新起草提示词。历史记录保持不变。" : charactersChanged ? "这版记录中的角色已合并；已载入对应角色、比例及参考图，请重新起草提示词。历史记录保持不变。" : "已载入保存的提示词、比例及参考图绑定；请确认后再生成。");
    }
    setHistory(null);
  };
  const savePrompt = async () => {
    if (participantConfirmationRequired || !draft.effectivePrompt.trim()) return;
    setBusy(true); setError("");
    try {
      const input = imageInput(projectId, purpose, targetId, draft);
      const result = draft.promptDraft
        ? await client.request<{draft: PromptDraft}>("PATCH", `/api/projects/${projectId}/illustration-prompt-drafts/${draft.promptDraft.id}`, {input, effectivePrompt:draft.effectivePrompt, expectedRevision:draft.promptDraft.revision})
        : { draft: await client.saveManualPrompt(input, draft.effectivePrompt) };
      if (!mounted.current || removedDrafts.current.has(result.draft.id)) return;
      sourcePromptId.current = result.draft.id; sourceJobId.current = undefined;
      setDraft(value => ({...value,promptDraft:result.draft}));
      setNotice(draft.promptDraft ? "提示词已保存为新修订，上一版仍可从历史中载入。" : "手动提示词已保存到历史记录，后续可直接载入。");
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setBusy(false); }
  };
  const deleteHistoryPrompt = async (row: { draft: PromptDraft }) => {
    if (busy || promptBusy || !window.confirm("确定删除这条历史提示词吗？删除后将无法载入此版本。")) return;
    setBusy(true); setError("");
    try { await client.deletePromptDraft(projectId, row.draft.id); }
    catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { setBusy(false); }
  };
  const invalidModel = !model || (draft.mode === "image_to_image" ? !model.editModelId : !model.generationModelId) || (caps.modes.length > 0 && !caps.modes.includes(draft.mode));
  const resolutions = resolutionOptions(caps);
  const sizes = sizesForResolution(caps, draft.resolution);
  const sizeValid = supportedSize(draft.requestedSize, sizes) && (!resolutions.length || resolutions.some(option => option.value === draft.resolution));
  const sceneReady = purpose !== "scene" || Boolean(scene && !scene.reviewRequired);
  const legacyPrompt = isLegacyPromptTemplate(draft.promptDraft?.context.templateVersion);
  const canPrompt = !busy && !promptBusy && !issues.length && !capacity.blocked && !participantConfirmationRequired && sceneReady;
  const canGenerate = !busy && !promptBusy && !activeJobs.length && !invalidModel && sizeValid && !issues.length && !capacity.blocked && !participantConfirmationRequired && !legacyPrompt && sceneReady && Boolean(draft.effectivePrompt.trim());
  const targets = assets.filter(asset => asset.purpose === purpose && asset.targetId === targetId);
  return <section className="ri-generator" aria-label={`${PURPOSE_LABELS[purpose]}生成`}>
    <header className="ri-section-heading"><div><p className="ri-eyebrow">{PURPOSE_LABELS[purpose]}</p><h2>{title}</h2></div></header>
    {!sceneReady ? <Notice>当前场景的原文位置需要确认。请先在“识别待处理”阶段完成定位，再回来生成插图。</Notice> : null}
    <GenerationModeSelector mode={draft.mode} onChange={mode => { if (mode === draft.mode) return; stopPrompt(); guard.current.edit(); setDraft(value => { const next = changeMode(value, mode); return purpose === "scene" ? withPrimaryPortraits(next, characters, assets) : next; }); }} />
    <ImageDimensionFields models={workspace.models} modelId={draft.modelId} size={draft.requestedSize} sizes={sizes} resolution={draft.resolution ?? ""} resolutions={resolutions} onModel={modelId => update({ modelId })} onSize={requestedSize => update({ requestedSize }, true)} onResolution={resolution => { stopPrompt(); update({ resolution, requestedSize: sizeForNewResolution(caps, draft.requestedSize, resolution) }, true); }} />
    <PromptModelSelector value={draft.promptModelId ?? ""} options={promptModels} onChange={id => update({ promptModelId: id || null }, true)} />
    <PromptTemplateSelector value={draft.promptTemplateId ?? ""} options={promptTemplates} onChange={id => update({ promptTemplateId: id || null }, true)} />
    <p className="ri-hint">支持选择分辨率的模型默认使用最低档位；切换模型后会重新选择最低档位。</p>
    <p className="ri-hint">切换模型时优先选择竖屏 2:3，不支持时自动选择其他可用比例。所选比例和尺寸将一并带入提示词与生图请求；修改尺寸后请重新起草提示词。</p>
    <Notice error>{capError || (invalidModel && draft.modelId ? "此配置尚未绑定当前生成方式所需的图像模型，请到模型管理补充。" : "")}</Notice>
    {draft.mode === "text_to_image" ? <ImageStyleSelector selected={draft.styleId ? [draft.styleId] : []} onChange={styles => update({ styleId: styles[0] }, true)} /> : <p className="ri-hint">沿用参考图片的风格。图生图不设置额外风格。</p>}
    {purpose === "scene" ? <section className="ri-participants"><h3>场景中的角色</h3><p className="ri-hint">仅列出当前场景中已识别的角色，每页 5 位。图生图默认使用其主立绘，也可以独立更换版本。</p>
      {participantConfirmationRequired ? <Notice error><p>{excludedParticipants.length ? `原有角色选择需要重新确认：${excludedParticipants.map(id => names.get(id) ?? "已移除角色").join("、")}不在当前场景中。请选择本场景角色并确认，原选择尚未改写。` : "请确认本场景中需要入画的角色，再起草提示词。"}</p><button type="button" disabled={busy} onClick={() => void confirmParticipants()}>确认使用当前场景角色</button></Notice> : null}
      <div className="ri-chips">{draft.participantCharacterIds.map(id => <button type="button" key={id} onClick={() => changeParticipants(draft.participantCharacterIds.filter(value => value !== id))}>{names.get(id) ?? "已选角色"} ×</button>)}</div>
      <form className="ri-search" onSubmit={event => { event.preventDefault(); setActorPage(1); }}><input aria-label="搜索场景参与角色" placeholder="搜索本场景角色" value={actorSearch} onChange={event => { setActorSearch(event.target.value); setActorPage(1); }} /><button type="submit">搜索</button></form>
      {candidates.length ? <div className="ri-actor-options">{candidates.slice((currentActorPage - 1) * 5, currentActorPage * 5).map(character => <label key={character.id}><input type="checkbox" checked={draft.participantCharacterIds.includes(character.id)} onChange={event => changeParticipants(event.target.checked ? [...draft.participantCharacterIds, character.id] : draft.participantCharacterIds.filter(id => id !== character.id))} /><span>{character.name}</span><small>{character.primaryPortraitAssetId ? "已有主立绘" : "未设主立绘"}</small></label>)}</div> : <p className="ri-hint">{actorSearch ? "当前场景没有匹配的角色。" : "当前场景未识别出角色，可按场景内容生成；图生图可上传场景参考图。"}</p>}
      {candidatePages > 1 ? <Pager page={currentActorPage} totalPages={candidatePages} total={candidates.length} onChange={setActorPage} /> : null}
    </section> : null}
    {draft.mode === "image_to_image" ? <section className="ri-references"><h3>参考图片</h3>{purpose === "scene" && draft.participantCharacterIds.length > 0 ? draft.participantCharacterIds.map(id => {
      const portraits = assets.filter(asset => asset.purpose === "character" && asset.targetId === id);
      const primaryId = characters.find(character => character.id === id)?.primaryPortraitAssetId;
      return <div className="ri-reference-actor" key={id}><strong>{names.get(id) ?? "已选角色"}</strong>{portraits.length ? <div><select aria-label={`${names.get(id) ?? "角色"}的参考立绘`} value={draft.referenceAssetIds.find(ref => portraits.some(asset => asset.id === ref)) ?? ""} onChange={event => { const asset = portraits.find(item => item.id === event.target.value); if (asset) chooseReference(asset, id); }}><option value="">选择立绘版本</option>{portraits.map((asset, index) => <option value={asset.id} key={asset.id}>{asset.id === primaryId ? "主立绘 · " : ""}版本 {index + 1} · {IMAGE_STYLES.find(style => style.id === asset.originStyleGroup)?.label ?? "上传图片"} · {asset.width}×{asset.height}</option>)}</select>{!primaryId ? <p className="ri-hint">未设置主立绘，请选择一个版本，或前往角色资产库设置。</p> : null}</div> : <button type="button" onClick={() => onOpenCharacter(id)}>生成对应角色立绘</button>}</div>;
    }) : <><div className="ri-actions"><button type="button" disabled={busy} onClick={() => void upload()}>上传参考图</button><select aria-label="选择已有参考图片" value={draft.referenceAssetIds[0] ?? ""} onChange={event => { const asset = assets.find(item => item.id === event.target.value); if (asset) chooseReference(asset); }}><option value="">从资产库选择</option>{targets.map((asset, index) => <option value={asset.id} key={asset.id}>图片 {index + 1} · {asset.width}×{asset.height}</option>)}</select></div></>}
      <div className="ri-reference-strip">{references.map((asset, index) => <div key={asset.id}><span>参考图 {index + 1}{asset.targetId && names.has(asset.targetId) ? ` · ${names.get(asset.targetId)}` : ""}</span><AssetImage asset={asset} client={client} thumbnail label={`参考图 ${index + 1}`} /><button type="button" onClick={() => update({ referenceAssetIds: draft.referenceAssetIds.filter(id => id !== asset.id) }, true)}>移除参考</button></div>)}</div>
      <div className={`ri-reference-capacity${capacity.blocked ? " ri-reference-capacity-blocked" : ""}`} role="status">{capacity.supported === null ? <p>当前模型的参考图数量上限尚未确认，当前需要 {capacity.required} 张。请刷新模型能力或更换已确认支持参考图的模型。</p> : <p>{caps.referenceLimitSource === "conservative" ? `当前模型尚未确认上游参考图上限，应用暂按 ${capacity.supported} 张参考图限制` : `当前模型最多支持 ${capacity.supported} 张参考图`}，当前需要 {capacity.required} 张。{capacity.blocked ? "参考图数量超过当前限制，请更换支持更多参考图的模型。" : ""}</p>}</div>
      {references.some(asset => !asset.originStyleGroup) ? <label className="ri-check"><input type="checkbox" checked={draft.unknownStyleConfirmed} onChange={event => update({ unknownStyleConfirmed: event.target.checked })} />我确认这些上传图片的风格一致，生成时沿用原图风格</label> : null}
      {issues.length ? <Notice>{issues.map(issue => <p key={issue}>{issue}</p>)}</Notice> : null}
    </section> : null}
    <label className="ri-field"><span>{purpose === "scene" ? "场景生成要求（可选）" : "生成要求（可选）"}</span><textarea rows={3} value={draft.userInstructions} onChange={event => update({ userInstructions: event.target.value }, true)} placeholder="补充构图、服饰、动作或希望修改的内容" /></label>
    <p className="ri-hint">生成要求会保存在当前设备的草稿中，不修改已识别场景。文生图和图生图都会先使用当前提示词模板的改写规则，再叠加本次补充；这些要求优先于剧情设定。图生图不重复描述参考图角色的静态外貌，角色立绘默认沿用参考图表情；场景插画会按剧情和高优先级改写要求描述表情，模板可以修改或禁止表情，模型会按规则处理。未绑定参考图的路人等角色仍可按剧情描述外貌。</p>
    <div className="ri-prompt-heading"><div><h3>生成提示词</h3><p className="ri-hint">使用当前提示词模型起草，默认来自模型设置中的“提示词默认模型”；生成后可以继续编辑。</p></div><button type="button" disabled={!canPrompt} onClick={() => void createPrompt()}>{promptBusy ? "正在起草…" : "一键生成提示词"}</button>{promptBusy ? <button type="button" onClick={() => { stopPrompt(); setNotice("已停止等待提示词，当前内容保持不变。"); }}>停止等待</button> : null}</div>
    <label className="ri-field"><span className="ri-sr-only">可编辑的生成提示词</span><textarea rows={7} value={draft.effectivePrompt} onChange={event => update({ effectivePrompt: event.target.value })} placeholder="点击一键生成提示词，或在此输入你希望使用的提示词" /></label>
    {draft.promptDraft ? <p className="ri-hint" role="status">已从 {draft.promptDraft.context.materialCoverage?.availableChapters ?? draft.promptDraft.context.availableChapters ?? draft.promptDraft.context.includedChapters ?? 0} 章资料中选取 {draft.promptDraft.context.materialCoverage?.includedChapters ?? draft.promptDraft.context.includedChapters ?? 0} 章起草 · 草稿修订 {draft.promptDraft.revision}{draft.promptDraft.context.materialCoverage?.compacted ? "。已按本次用途精简资料，原始资料仍保留。" : ""}</p> : null}
    {legacyPrompt ? <Notice>这份历史提示词使用旧版模板。原稿仍可查看和编辑，请重新起草以纳入当前比例和尺寸后再生成。</Notice> : null}
    <div className="ri-actions"><button type="button" disabled={busy || promptBusy} onClick={() => void loadHistory()}>历史提示词</button><button type="button" disabled={busy || promptBusy || participantConfirmationRequired || !draft.effectivePrompt.trim()} onClick={() => void savePrompt()}>保存提示词修订</button></div>
    {history ? <section className="ri-prompt-history" aria-label="历史提示词"><div className="ri-section-heading"><h3>历史提示词</h3><button type="button" onClick={() => setHistory(null)}>收起</button></div>{history.length ? history.slice((historyPage-1)*5,historyPage*5).map(row => <article key={row.draft.id}><p>修订 {row.draft.revision} · {row.input?.requestedSize} · {row.input?.mode === "image_to_image" ? "沿用原图风格" : IMAGE_STYLES.find(style=>style.id===row.input?.styleId)?.label}</p><p className="ri-hint">{row.draft.effectivePrompt.slice(0,120)}…</p><div className="ri-actions"><button type="button" disabled={!row.input || promptBusy || busy} onClick={() => useHistory(row)}>载入此版</button><button type="button" disabled={promptBusy || busy} onClick={() => void deleteHistoryPrompt(row)}>删除</button></div></article>) : <p className="ri-hint">尚无已保存的提示词。</p>}<Pager page={historyPage} totalPages={Math.max(1,Math.ceil(history.length/5))} total={history.length} onChange={setHistoryPage} /></section> : null}
    <Notice error>{error}</Notice><Notice>{notice}</Notice>
    <GenerationProgress jobs={targetJobs} submitting={busy && submitting.current} title={title} />
    {targetJobs.length > 0 ? <p className="ri-hint" role="note">再次点击“生成{PURPOSE_LABELS[purpose]}”会创建新的生成任务，可能再次计费。取回已有结果请在生成记录中选择“恢复原任务”；结果未知时请先核查。</p> : null}
    <div className="ri-generate-footer"><p className="ri-hint">可继续阅读或切换项目。当前任务完成后，可以再次生成其他版本。</p><button type="button" className="ri-primary" disabled={!canGenerate} onClick={() => void generate()}>{busy && submitting.current ? "正在提交…" : activeJobs.length ? `正在生成（${activeJobs.length}）` : `生成${PURPOSE_LABELS[purpose]}`}</button></div>
  </section>;
}
