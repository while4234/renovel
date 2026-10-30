import { useEffect, useMemo, useRef, useState } from "react";
import { createPortal } from "react-dom";
import type { CharacterMergeAnalysisResponse, CharacterMergeAnalysisView, CharacterMergeGroup } from "@renovel/contracts/illustration";
import { asRecord, type IllustrationClient } from "./client";
import type { Character } from "./types";
import { Notice, Pager } from "./components";
import { useIllustrationModal } from "./use-illustration-modal";
import { createRequestId } from "../request-id";

const PAGE_SIZE = 12;
const stageLabels: Record<string, string> = { prepare: "整理角色资料", discover: "分批分析角色", cross: "核对跨批次候选", verify: "复核主角色与别名", review: "等待审查" };
export function filterMergeGroups(groups: CharacterMergeGroup[], query: string, onlySuggestions: boolean): CharacterMergeGroup[] {
  const search = query.trim().toLocaleLowerCase();
  return groups.filter(group => (!onlySuggestions || group.aliases.length > 0)
    && [group.target.name, ...group.target.aliases, ...group.aliases.flatMap(alias => [alias.source.name, ...alias.source.aliases])].some(name => name.toLocaleLowerCase().includes(search)));
}

export function SmartCharacterMergeDialog({ projectId, characters, client, onClose, onMerged }: {
  projectId: string; characters: Character[]; client: IllustrationClient; onClose: () => void; onMerged: () => Promise<void>;
}) {
  const [run, setRun] = useState<CharacterMergeAnalysisView | null>(null);
  const [selected, setSelected] = useState<Set<string>>(new Set());
  const [query, setQuery] = useState(""), [onlySuggestions, setOnlySuggestions] = useState(false), [page, setPage] = useState(1);
  const [loading, setLoading] = useState(true), [busy, setBusy] = useState(false), [error, setError] = useState("");
  const [configuring, setConfiguring] = useState(true), [minimumText, setMinimumText] = useState("5");
  const [inputLimitText, setInputLimitText] = useState("50000");
  const [modelId, setModelId] = useState("");
  const [models, setModels] = useState<{ id: string; name: string }[] | null>(null);
  const [modelError, setModelError] = useState("");
  const inputTokenLimit = inputLimitText.trim() === "" ? NaN : Number(inputLimitText);
  const validInputLimit = /^\d+$/.test(inputLimitText.trim()) && Number.isSafeInteger(inputTokenLimit) && inputTokenLimit > 0;
  const minimumPercent = minimumText.trim() === "" ? NaN : Number(minimumText);
  const validMinimum = Number.isFinite(minimumPercent) && minimumPercent >= 0 && minimumPercent <= 100;
  const eligibleCount = validMinimum ? characters.filter(character => minimumPercent === 0
    || (character.summarizedChapters > 0 && character.appearanceChapters * 100 >= minimumPercent * character.summarizedChapters)).length : 0;
  const dialog = useRef<HTMLElement>(null), requestId = useRef(createRequestId());
  const requestIntent = useRef("");
  const selectionQueue = useRef<Promise<unknown>>(Promise.resolve()), submitting = useRef(false);
  const host = typeof document === "undefined" ? null : document.querySelector<HTMLElement>(".renovel-illustrations");
  const path = (suffix = "") => client.path(projectId, `/character-merge-analyses${suffix}`);
  const accept = (next: CharacterMergeAnalysisView | null) => {
    setRun(next); setSelected(new Set(next?.groups.flatMap(group => group.aliases.filter(alias => alias.selected).map(alias => alias.source.id)) ?? []));
  };
  useEffect(() => {
    let active = true;
    void client.command<{ models?: unknown[] }>("list_ai_models").then(result => {
      if (!active) return;
      setModels((result.models ?? []).map(asRecord).filter(model => String(model.modelKind ?? model.model_kind ?? "").toLowerCase() !== "image"
        && String(model.protocol ?? "").toLowerCase() !== "openai_images" && String(model.provider ?? "").toLowerCase() !== "custom_image")
        .filter(model => model.id).map(model => ({ id: String(model.id), name: String(model.name ?? model.displayName ?? model.modelId ?? "未命名模型") })));
    }).catch(reason => { if (active) { setModels([]); setModelError(`模型列表读取失败，可关闭重开重试，或使用默认总结模型：${String(reason.message ?? reason)}`); } });
    return () => { active = false; };
  }, [client]);
  useEffect(() => {
    let active = true;
    void client.request<CharacterMergeAnalysisResponse>("GET", client.path(projectId, "/character-merge-analyses"))
      .then(result => { if (active) accept(result.analysis); })
      .catch(reason => { if (active) setError(String(reason.message ?? reason)); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [client, projectId]);
  useEffect(() => {
    if (run?.status !== "running") return;
    let active = true, pending = false;
    const timer = window.setInterval(() => {
      if (pending) return; pending = true;
      void client.request<CharacterMergeAnalysisResponse>("GET", client.path(projectId, `/character-merge-analyses/${run.id}`))
        .then(result => { if (active) { accept(result.analysis); setError(""); } })
        .catch(reason => { if (active) setError(`进度读取失败：${String(reason.message ?? reason)}`); })
        .finally(() => { pending = false; });
    }, 2000);
    return () => { active = false; window.clearInterval(timer); };
  }, [client, projectId, run?.id, run?.status]);

  const saveSelection = (ids: Set<string>) => {
    if (!run || run.status !== "ready") return Promise.resolve();
    const operation = selectionQueue.current.catch(() => undefined).then(() => client.request("PUT", path(`/${run.id}/selection`), { sourceCharacterIds: [...ids] }));
    selectionQueue.current = operation;
    return operation;
  };
  const changeSelection = (ids: Set<string>) => {
    setSelected(ids); setError("");
    void saveSelection(ids).catch(reason => setError(`勾选保存失败，关闭或确认时会重试：${String(reason.message ?? reason)}`));
  };
  const close = () => {
    if (submitting.current) return;
    submitting.current = true; setBusy(true);
    void saveSelection(selected).then(onClose).catch(reason => setError(String(reason.message ?? reason))).finally(() => { submitting.current = false; setBusy(false); });
  };
  useIllustrationModal(dialog, host, ".ri-overlay-content", close);
  const action = async (kind: "start" | "resume" | "cancel" | "apply") => {
    if (submitting.current) return;
    if (kind === "start" && (!validMinimum || !validInputLimit || models === null || eligibleCount < 2)) return;
    submitting.current = true; setBusy(true); setError("");
    try {
      await selectionQueue.current.catch(() => undefined);
      if (kind === "start") {
        const intent = JSON.stringify([minimumPercent, inputTokenLimit, modelId]);
        if (requestIntent.current !== intent) { requestId.current = createRequestId(); requestIntent.current = intent; }
      }
      const response = await client.request<CharacterMergeAnalysisResponse>("POST", kind === "start" ? path() : path(`/${run!.id}/${kind}`),
        kind === "start" ? { requestId: requestId.current, minimumAppearancePercent: minimumPercent, inputTokenLimit, ...(modelId ? { modelId } : {}) } : kind === "apply" ? { sourceCharacterIds: [...selected] } : undefined);
      if (!response.analysis) throw new Error("服务尚未确认结果，请重新载入后核查。");
      accept(response.analysis); setPage(1); setConfiguring(false);
      if (kind === "start") requestId.current = createRequestId();
      if (kind === "apply") await onMerged();
    } catch (reason) { setError(reason instanceof Error ? reason.message : String(reason)); }
    finally { submitting.current = false; setBusy(false); }
  };
  const groups = useMemo(() => filterMergeGroups(run?.groups ?? [], query, onlySuggestions), [run?.groups, query, onlySuggestions]);
  const totalPages = Math.max(1, Math.ceil(groups.length / PAGE_SIZE)), currentPage = Math.min(page, totalPages);
  const visible = groups.slice((currentPage - 1) * PAGE_SIZE, currentPage * PAGE_SIZE);
  const review = run?.status === "ready" || run?.status === "applied";
  if (!host) return null;
  return createPortal(<div className="ri-modal-mask ri-smart-merge-mask"><section className="ri-modal ri-smart-merge-modal" ref={dialog} role="dialog" aria-modal="true" aria-label="智能合并角色">
    <header><h2>智能合并角色</h2><button type="button" disabled={busy} onClick={close}>关闭</button></header>
    <div className="ri-modal-content">
      <Notice error>{error || (!configuring ? run?.errorMessage : "")}</Notice>
      {loading ? <p role="status">正在读取分析记录…</p> : configuring ? <>
        <label className="ri-field"><span>分析模型</span><select value={modelId} disabled={busy || models === null} onChange={event => setModelId(event.target.value)}><option value="">使用默认总结模型</option>{models?.map(model => <option key={model.id} value={model.id}>{model.name}</option>)}</select></label>
        <Notice error>{modelError}</Notice>
        <label className="ri-field"><span>出现率下限（%）</span><input type="number" min="0" max="100" step="any" inputMode="decimal" value={minimumText} disabled={busy} onChange={event => setMinimumText(event.target.value)} /></label>
        <p>默认 5%，仅分析出现率大于等于所填数值的角色；主名和待合并别名都需达到此值。输入 0 分析全部角色。</p>
        <p role="status">{validMinimum ? `本次参与 ${eligibleCount} / ${characters.length} 条角色。` : "请输入 0 到 100 之间的出现率。"}</p>
        {validMinimum && eligibleCount < 2 ? <p>至少需要两条角色，请降低出现率。</p> : null}
        <label className="ri-field"><span>每次输入 token 上限</span><input type="number" min="1" max={Number.MAX_SAFE_INTEGER} step="1" inputMode="numeric" value={inputLimitText} aria-invalid={!validInputLimit} aria-describedby="ri-smart-input-limit-hint" disabled={busy} onChange={event => setInputLimitText(event.target.value)} /></label>
        <p id="ri-smart-input-limit-hint">默认 50,000 token，按此上限分批分析。请根据所选模型支持的容量调整。</p>
        {!validInputLimit ? <p role="alert">请输入正整数，且不超过 9,007,199,254,740,991。</p> : null}
        <p>模型仅用于本次分析。完成后逐行审查别名，再一次确认合并。</p>
        {run ? <p>{run.status === "running" ? "已有分析正在进行，可先查看进度。" : "已有分析记录，可返回查看或用新配置重新分析。"}</p> : null}
      </> : run ? <>
        <p className="ri-hint">{run.characterCount} / {run.projectCharacterCount} 条角色 · {run.minimumAppearancePercent === 0 ? "全角色" : `出现率 ≥ ${run.minimumAppearancePercent}%`} · 每次输入上限：{run.inputTokenLimit.toLocaleString("en-US")} token · 模型：{run.modelName}</p>
        {run.status === "running" ? <div role="status" className="ri-smart-progress"><strong>{stageLabels[run.stage] ?? "正在分析"}</strong><p>已完成 {run.completedBatches} / {run.totalBatches || "待计算"} 批。后续阶段会继续加入核对批次。</p><progress value={run.completedBatches} max={Math.max(1, run.totalBatches)} /><p>可关闭窗口，稍后回来审查。</p></div> : null}
        {run.status === "paused" || run.status === "failed" ? <p>已保存 {run.completedBatches} 个完成批次，可继续分析。</p> : null}
        {run.status === "cancelled" ? <p>分析已取消，可以重新开始。</p> : null}
        {run.status === "applied" ? <p role="status">已合并 {run.appliedCount} 个别名。下方保留本次审查记录。</p> : null}
        {review ? <>
          <p>共 {run.groups.length} 个主角色，{run.suggestionCount} 个建议别名。{run.status === "ready" ? `已勾选 ${selected.size} 个。取消勾选的角色保持独立。` : ""}</p>
          <label className="ri-field"><span>搜索主角色或别名</span><input value={query} onChange={event => { setQuery(event.target.value); setPage(1); }} placeholder="输入名字" /></label>
          <label className="ri-smart-toggle"><input type="checkbox" checked={onlySuggestions} onChange={event => { setOnlySuggestions(event.target.checked); setPage(1); }} />仅看有合并建议的角色</label>
          {run.status === "ready" ? <div className="ri-actions"><button type="button" disabled={busy} onClick={() => changeSelection(new Set(run.groups.flatMap(group => group.aliases.map(alias => alias.source.id))))}>勾选全部建议</button><button type="button" disabled={busy} onClick={() => changeSelection(new Set())}>取消全部勾选</button></div> : null}
          <div className="ri-smart-columns" role="table" aria-label="主角色与别名">
            <div className="ri-smart-column-head" role="row"><strong role="columnheader">主角色</strong><strong role="columnheader">别名 · 逐行审查</strong></div>
            {visible.map(group => <div className="ri-smart-group" key={group.id} role="row">
              <div className="ri-smart-main" role="cell"><strong>{group.target.name}</strong><small>{group.target.appearanceChapters} / {group.target.summarizedChapters} 章出现</small></div>
              <div role="cell">{group.aliases.length ? group.aliases.map(alias => <div className="ri-smart-alias" key={alias.source.id}>
                <label><input type="checkbox" aria-label={`合并 ${alias.source.name} 到 ${group.target.name}`} checked={selected.has(alias.source.id)} disabled={busy || run.status !== "ready"} onChange={event => { const next = new Set(selected); if (event.target.checked) next.add(alias.source.id); else next.delete(alias.source.id); changeSelection(next); }} /><span><strong>{alias.source.name}</strong><small>{alias.source.appearanceChapters} 章出现</small></span></label>
                <details><summary>判断依据</summary><p>{alias.reason}</p><p>{group.target.name}：{group.target.description || "无描述"}</p><p>{alias.source.name}：{alias.source.description || "无描述"}</p>{alias.evidence.map((item, index) => <p key={`${item.chapterId}-${index}`}>第 {item.chapterOrder + 1} 章 · {item.characterName}：{item.description}</p>)}</details>
              </div>) : <p className="ri-hint">暂无合并建议</p>}</div>
            </div>)}
          </div>
          {!groups.length ? <p>没有符合筛选条件的角色。</p> : null}
          <Pager page={currentPage} totalPages={totalPages} total={groups.length} onChange={setPage} />
        </> : null}
      </> : null}
    </div>
    <footer>{!loading && configuring ? <>
      {run ? <button type="button" disabled={busy} onClick={() => setConfiguring(false)}>查看已有分析</button> : null}
      <button type="button" className="ri-primary" disabled={busy || models === null || !validMinimum || !validInputLimit || eligibleCount < 2 || run?.status === "running"} onClick={() => void action("start")}>开始分析</button>
    </> : null}
      {!loading && !configuring && run?.status !== "running" ? <button type="button" disabled={busy} onClick={() => setConfiguring(true)}>重新配置</button> : null}
      {!configuring && run?.status === "running" ? <button type="button" disabled={busy} onClick={() => void action("cancel")}>取消分析</button> : null}
      {!configuring && run && ["paused", "failed"].includes(run.status) ? <button type="button" className="ri-primary" disabled={busy} onClick={() => void action("resume")}>继续分析</button> : null}
      {!configuring && run?.status === "ready" ? <button type="button" className="ri-primary" disabled={busy || selected.size === 0} onClick={() => void action("apply")}>{busy ? "正在处理…" : `确认合并 ${selected.size} 个别名`}</button> : null}
    </footer>
  </section></div>, host);
}
