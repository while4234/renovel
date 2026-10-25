import { useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent } from "react";
import type { CharacterMergeRequest } from "@renovel/contracts/illustration";
import type { IllustrationClient } from "./client";
import type { Character } from "./types";
import { Empty, Notice } from "./components";

/** All project characters share one chapter denominator; never compare rounded percentages. */
export function atLeastAsFrequentCharacters(source: Character, characters: Character[], query = ""): Character[] {
  if (!Number.isInteger(source.appearanceChapters) || source.appearanceChapters < 0) return [];
  const search = query.trim().toLocaleLowerCase();
  return characters.filter(character => character.id !== source.id
    && Number.isInteger(character.appearanceChapters) && character.appearanceChapters >= source.appearanceChapters
    && Number.isInteger(character.revision)
    && `${character.name} ${(character.aliases ?? []).join(" ")}`.toLocaleLowerCase().includes(search))
    .sort((left, right) => right.appearanceChapters - left.appearanceChapters || left.firstChapterOrder - right.firstChapterOrder || left.name.localeCompare(right.name));
}

interface MergeConfirmation { target: Character; request: CharacterMergeRequest }

export function CharacterMergeDialog({ source, characters, projectId, client, onMerged, onClose }: {
  source: Character; characters: Character[]; projectId: string; client: IllustrationClient;
  onMerged: (target: Character) => Promise<void>; onClose: () => void;
}) {
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState("");
  const [confirmation, setConfirmation] = useState<MergeConfirmation | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const submitting = useRef(false);
  const dialog = useRef<HTMLElement>(null);
  const origin = useRef(document.activeElement as HTMLElement | null);
  const eligible = useMemo(() => atLeastAsFrequentCharacters(source, characters), [source, characters]);
  const candidates = useMemo(() => atLeastAsFrequentCharacters(source, characters, query), [source, characters, query]);
  const target = eligible.find(character => character.id === selectedId);
  useLayoutEffect(() => {
    dialog.current?.querySelector<HTMLElement>(confirmation ? "[data-merge-back]" : 'input[type="search"]')?.focus({ preventScroll: true });
  }, [confirmation]);
  useLayoutEffect(() => () => { if (origin.current?.isConnected) origin.current.focus({ preventScroll: true }); }, []);
  const keyboard = (event: KeyboardEvent<HTMLElement>) => {
    if (event.key === "Escape") {
      event.preventDefault(); event.stopPropagation();
      if (!submitting.current) { if (confirmation) setConfirmation(null); else onClose(); }
      return;
    }
    if (event.key !== "Tab") return;
    const controls = [...event.currentTarget.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), [tabindex="0"]')]
      .filter(control => control.getClientRects().length && getComputedStyle(control).visibility !== "hidden");
    const first = controls[0], last = controls.at(-1);
    if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last?.focus(); }
    else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first?.focus(); }
  };
  const submit = async () => {
    if (!confirmation || submitting.current) return;
    submitting.current = true; setBusy(true); setError("");
    try {
      const result = await client.request<{ character: Character }>("POST", client.path(projectId, `/characters/${encodeURIComponent(source.id)}/merge`), confirmation.request);
      await onMerged(result.character);
      onClose();
    } catch (reason) {
      setError(reason instanceof Error ? reason.message : String(reason));
      setConfirmation(null);
    } finally { submitting.current = false; setBusy(false); }
  };
  return <div className="ri-modal-mask ri-character-merge-mask"><section ref={dialog} className="ri-modal ri-character-merge" role="dialog" aria-modal="true" aria-label={`合并角色：${source.name}`} onKeyDown={keyboard} aria-busy={busy}>
    <header><h2>合并角色</h2><button type="button" disabled={busy} onClick={onClose}>关闭</button></header>
    <div className="ri-modal-content"><p>将「{source.name}」并入出现概率大于或等于当前角色的目标。</p><p className="ri-hint">当前角色在 {source.appearanceChapters} / {source.summarizedChapters} 章出现；同频角色也可作为候选。</p>
      <Notice error>{error}</Notice>
      {confirmation ? <div className="ri-merge-confirm"><h3>将「{source.name}」合并到「{confirmation.target.name}」？</h3><p>两者的立绘将由「{confirmation.target.name}」资产库共同管理，原角色名作为别名保留。已有生成记录保留原始信息。</p><p className="ri-hint">涉及角色变化的场景可能需要重新确认参与角色并起草提示词。</p></div> : <>
        <label className="ri-field ri-merge-search"><span>搜索合并目标</span><input type="search" value={query} onChange={event => setQuery(event.target.value)} placeholder="搜索角色名或别名" /></label>
        <p className="ri-hint">{candidates.length} 位候选{target ? ` · 已选：${target.name}` : " · 请选择一个目标"}</p>
        {candidates.length ? <div className="ri-merge-candidates" role="radiogroup" aria-label="可合并的角色">{candidates.map(character => <label key={character.id} className={character.id === selectedId ? "ri-merge-candidate ri-selected" : "ri-merge-candidate"}>
          <input type="radio" name="merge-character" value={character.id} checked={character.id === selectedId} onChange={() => setSelectedId(character.id)} />
          <span><strong>{character.name}</strong><small>{character.appearanceChapters} / {character.summarizedChapters} 章出现{character.primaryPortraitAssetId ? " · 已有主立绘" : ""}</small>{character.aliases.length ? <small>别名：{character.aliases.join("、")}</small> : null}<span>{character.description || "暂无角色描述"}</span></span>
        </label>)}</div> : <Empty title={eligible.length ? "没有匹配角色" : "没有可合并的角色"}>{eligible.length ? "请修改搜索词，或清空搜索查看候选。" : "出现概率更低的角色不能作为合并目标。"}</Empty>}
        </>}
    </div>
    <footer>{confirmation ? <><button type="button" data-merge-back disabled={busy} onClick={() => setConfirmation(null)}>返回选择</button><button type="button" className="ri-primary" disabled={busy} onClick={() => void submit()}>{busy ? "正在合并…" : "确认合并"}</button></> : <><button type="button" onClick={onClose}>取消</button><button type="button" className="ri-primary" disabled={!target || !Number.isInteger(source.revision)} onClick={() => { if (target) { setError(""); setConfirmation({ target, request: { targetCharacterId: target.id, expectedSourceRevision: source.revision, expectedTargetRevision: target.revision } }); } }}>继续</button></>}</footer>
  </section></div>;
}
