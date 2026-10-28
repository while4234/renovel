import { createRoot } from "react-dom/client";
import { useEffect, useRef, useState } from "react";
import type { ListeningCommand, ListeningSnapshot, ListeningBookmark } from "@renovel/contracts/listening";
import { listening, request } from "./client";
import { Models } from "./models";
import { Player, isPlaying } from "./player";
import { clearHighlight, highlightReader, invalidateReader, loadReaderText, selectionOffset, type ReaderContext } from "./reader";
import "./styles.css";

function App() {
  const [snapshot, setSnapshot] = useState<ListeningSnapshot | null>(null), [context, setContext] = useState<ReaderContext | null>(null);
  const [visible, setVisible] = useState(false), [models, setModels] = useState(false), [error, setError] = useState("");
  const [history, setHistory] = useState<ListeningBookmark | null>(null), [selection, setSelection] = useState<number | null>(null), [cover, setCover] = useState("");
  const [follow, setFollow] = useState(false);
  const busyNavigation = useRef(false), viewport = useRef<HTMLDivElement>(null), latest = useRef(snapshot), lastHighlight = useRef("");
  latest.current = snapshot;
  async function refresh() { try { setSnapshot(await listening.snapshot()); } catch { /* Browser builds expose the entry but explain native support on use. */ } }
  async function run(command: ListeningCommand) { try { setError(""); const next = await listening.command(command); setSnapshot(next); } catch (e) { setError(e instanceof Error ? e.message : String(e)); await refresh(); } }
  useEffect(() => {
    let alive = true, timer: ReturnType<typeof setTimeout>;
    async function poll() { if (!document.hidden) await refresh(); if (alive) timer = setTimeout(poll, isPlaying(latest.current) ? 100 : 700); }
    void poll(); return () => { alive = false; clearTimeout(timer); };
  }, []);
  useEffect(() => {
    let alive = true, pending = false;
    const update = async () => { if (pending || document.hidden) return; pending = true; try { const next = await window.__RENOVEL_READER__?.context() ?? null; if (alive) setContext(previous => previous?.projectId === next?.projectId && previous?.chapterId === next?.chapterId ? previous : next); } catch { /* A navigating reader retries on the next poll. */ } finally { pending = false; } };
    void update(); const timer = setInterval(() => void update(), 400); return () => { alive = false; clearInterval(timer); };
  }, []);
  useEffect(() => {
    let alive = true; setHistory(null);
    if (context) { void listening.history(context.projectId).then(value => { if (alive) setHistory(value); }).catch(() => {}); void loadReaderText(context).catch(() => {}); }
    else { setFollow(false); clearHighlight(); }
    setSelection(null); return () => { alive = false; };
  }, [context]);
  useEffect(() => {
    const update = () => setSelection(context ? selectionOffset(context) : null);
    document.addEventListener("selectionchange", update); return () => document.removeEventListener("selectionchange", update);
  }, [context]);
  useEffect(() => {
    const stopFollow = (event: Event) => { if (!busyNavigation.current && event.target instanceof Element && event.target.closest(".stage-main-view,.chapter-navigation,.chapter-nav-panel,.chapter-list,.stage-sidebar")) setFollow(false); };
    const keyboard = (event: KeyboardEvent) => { if (["PageUp", "PageDown", "ArrowDown", "ArrowUp", "Home", "End"].includes(event.key)) stopFollow(event); };
    document.addEventListener("wheel", stopFollow, { passive: true }); document.addEventListener("touchstart", stopFollow, { passive: true }); document.addEventListener("keydown", keyboard);
    document.addEventListener("click", stopFollow);
    return () => { document.removeEventListener("wheel", stopFollow); document.removeEventListener("touchstart", stopFollow); document.removeEventListener("keydown", keyboard); document.removeEventListener("click", stopFollow); };
  }, []);
  useEffect(() => {
    if (visible || !context || !snapshot || snapshot.preview) return;
    if (follow && context.projectId === snapshot.projectId && context.chapterId !== snapshot.chapterId && !busyNavigation.current) { void readAlong(); return; }
    const key = `${snapshot.generation}/${snapshot.chapterId}/${snapshot.sentenceIndex}/${snapshot.contentHash}`;
    if (highlightReader(context, snapshot, follow && lastHighlight.current !== key)) lastHighlight.current = key;
  }, [snapshot, context, follow, visible]);
  useEffect(() => {
    let alive = true; setCover("");
    if (snapshot?.projectId) void request<{ projects: Array<{ id: string; bookMetadata?: { coverImage?: string } }> }>("list_projects").then(value => { if (alive) setCover(value.projects.find(project => project.id === snapshot.projectId)?.bookMetadata?.coverImage ?? ""); }).catch(() => {});
    return () => { alive = false; };
  }, [snapshot?.projectId]);
  useEffect(() => {
    if (!visible) return;
    const mount = viewport.current;
    const position = () => { if (mount) window.__RENOVEL_SHELL_OVERLAY__?.position(mount); };
    let frame = 0;
    const schedulePosition = () => { cancelAnimationFrame(frame); frame = requestAnimationFrame(position); };
    const observer = new ResizeObserver(schedulePosition);
    for (const selector of [".main-container", ".sidebar-container"]) {
      const target = document.querySelector(selector); if (target) observer.observe(target);
    }
    position(); window.addEventListener("resize", schedulePosition); window.visualViewport?.addEventListener("resize", schedulePosition);
    const close = () => setVisible(false); window.addEventListener("hashchange", close);
    return () => { cancelAnimationFrame(frame); observer.disconnect(); if (mount) window.__RENOVEL_SHELL_OVERLAY__?.hide(mount); window.removeEventListener("resize", schedulePosition); window.visualViewport?.removeEventListener("resize", schedulePosition); window.removeEventListener("hashchange", close); };
  }, [visible]);
  useEffect(() => {
    if (!context || visible) return;
    const position = () => {
      const prose = document.querySelector<HTMLElement>("[data-renovel-reading-view=merge] .stage-content-scroll");
      const rect = prose?.getBoundingClientRect();
      const mount = document.getElementById("renovel-listening");
      if (rect && mount) {
        mount.style.setProperty("--rl-reader-right", `${Math.max(12, innerWidth - Math.min(innerWidth, rect.right) + 12)}px`);
        mount.style.setProperty("--rl-reader-bottom", `${Math.max(snapshot?.projectId && snapshot.state !== "stopped" ? 92 : 20, innerHeight - Math.min(innerHeight, rect.bottom) + 18)}px`);
      }
    };
    position(); const observer = new ResizeObserver(position); const target = document.querySelector(".stage-main-view"); if (target) observer.observe(target);
    window.addEventListener("resize", position); return () => { observer.disconnect(); window.removeEventListener("resize", position); };
  }, [context, visible, snapshot?.state, snapshot?.projectId]);
  useEffect(() => {
    if (!visible) return;
    const before = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    const selector = models ? ".rl-modal" : ".rl-player";
    const focus = setTimeout(() => viewport.current?.querySelector<HTMLElement>(`${selector} button`)?.focus(), 0);
    const keydown = (event: KeyboardEvent) => {
      if (event.key === "Escape") { event.preventDefault(); if (models) { if (latest.current?.preview) void run({ action: "stop" }); setModels(false); } else setVisible(false); return; }
      if (event.key !== "Tab") return;
      const buttons = [...(viewport.current?.querySelectorAll<HTMLElement>(`${selector} button:not(:disabled),${selector} input:not(:disabled),${selector} select:not(:disabled),${selector} a[href]`) ?? [])].filter(node => node.getClientRects().length);
      if (!buttons.length) return;
      const first = buttons[0], last = buttons.at(-1)!;
      if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last.focus(); }
      else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
    };
    document.addEventListener("keydown", keydown);
    return () => { clearTimeout(focus); document.removeEventListener("keydown", keydown); if (before?.isConnected) before.focus({ preventScroll: true }); };
  }, [visible, models]);
  async function start(restore = false, offsetUtf16 = 0) {
    if (!context) return;
    setVisible(true); await run({ action: "start", ...context, offsetUtf16, restore });
    try { if (!(await listening.models()).some(model => model.state === "ready")) setModels(true); } catch { /* The explicit start error explains native availability. */ }
  }
  async function readAlong() {
    const current = latest.current; if (!current?.projectId || current.preview || busyNavigation.current) return;
    busyNavigation.current = true; setVisible(false); setError("");
    try { await window.__RENOVEL_READER__?.open(current.projectId, current.chapterId); const target = { projectId: current.projectId, chapterId: current.chapterId }; invalidateReader(); await loadReaderText(target); setContext(target); setFollow(true); lastHighlight.current = ""; highlightReader(target, latest.current ?? current, true); }
    catch (e) { setFollow(false); setError(e instanceof Error ? e.message : String(e)); }
    finally { busyNavigation.current = false; }
  }
  const sameProject = !!snapshot?.projectId && snapshot.projectId === context?.projectId && !snapshot.preview && !["idle", "stopped"].includes(snapshot.state);
  return <>
    {!visible && context && <div className="rl-reader-tools" aria-label="听书操作">{selection !== null && <button onPointerDown={event => event.preventDefault()} onClick={() => void start(false, selection)}>从这里听</button>}{!sameProject && history && <button onClick={() => void start(true)}>继续听书</button>}{sameProject && <><button onClick={() => void start()}>从本章开始</button>{!follow && <button onClick={() => void readAlong()}>回到正在朗读处</button>}</>}<button className="rl-listen" aria-label="听书" onClick={() => sameProject ? setVisible(true) : void start()}>听</button></div>}
    {!visible && snapshot?.projectId && !["idle", "stopped"].includes(snapshot.state) && <div className="rl-mini"><button onClick={() => setVisible(true)}><strong>{snapshot.projectName}</strong><span>{snapshot.chapterTitle}</span></button><button aria-label={isPlaying(snapshot) ? "暂停听书" : "继续听书"} onClick={() => void run({ action: isPlaying(snapshot) ? "pause" : "resume" })}>{isPlaying(snapshot) ? "Ⅱ" : "▶"}</button><button aria-label="停止并收起听书" onClick={() => void run({ action: "stop" })}>×</button></div>}
    {visible && <div ref={viewport} className="rl-viewport"><Player snapshot={snapshot} cover={cover} run={command => void run(command)} close={() => setVisible(false)} read={() => void readAlong()} models={() => setModels(true)} />{models && <Models snapshot={snapshot} onClose={() => setModels(false)} onChanged={() => void refresh()} />}</div>}
    {error && <div className="rl-toast" role="alert"><span>{error}</span><button onClick={() => setError("")} aria-label="关闭提示">×</button></div>}
  </>;
}
const mount = document.createElement("div"); mount.id = "renovel-listening"; document.body.append(mount); createRoot(mount).render(<App />);
