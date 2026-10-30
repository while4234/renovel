import { useEffect, useRef, useState } from "react";
import type { ListeningSnapshot, TtsModelManifest, TtsVoice } from "@renovel/contracts/listening";
import { listening, request } from "./client";
import type { ModelAction } from "./models";
import { filterVoices, loadVoicePreferences, saveVoicePreferences, type VoicePreference } from "./voice-preferences";

type Props = { model: TtsModelManifest; snapshot: ListeningSnapshot | null; error: string; run: ModelAction; onBack(): void };
export function Voices({ model, snapshot, error, run, onBack }: Props) {
  const [preferences, setPreferences] = useState(() => loadVoicePreferences(() => localStorage));
  const [preferenceError, setPreferenceError] = useState("");
  const [query, setQuery] = useState(""), [favoritesOnly, setFavoritesOnly] = useState(false);
  const [selected, setSelected] = useState(snapshot?.modelId === model.id ? snapshot.speakerId : model.defaultSpeakerId);
  const back = useRef<HTMLButtonElement>(null);
  useEffect(() => { back.current?.focus(); }, []);
  const voices = filterVoices(model.voices, preferences, query, favoritesOnly);
  const previewing = snapshot?.preview && snapshot.modelId === model.id;
  const preview = (voice: TtsVoice) => { setSelected(voice.id); void run(() => listening.command({ action: "preview", modelId: model.id, speakerId: voice.id })); };
  const update = (voice: TtsVoice, change: Partial<VoicePreference>) => {
    const next = { ...preferences, [voice.sourceName]: { ...(preferences[voice.sourceName] ?? { favorite: false, note: "" }), ...change } };
    setPreferences(next);
    setPreferenceError(saveVoicePreferences(() => localStorage, next) ? "" : "音色收藏和备注暂时无法保存，本次仍可使用。请释放应用存储空间后重试。");
  };
  const selectedIndex = voices.findIndex(voice => voice.id === selected);
  const compare = (direction: number) => { const voice = voices[selectedIndex + direction]; if (voice) preview(voice); };
  return <section className="rl-modal rl-voices" role="dialog" aria-modal="true" aria-label="挑选音色">
    <header><div><h2>挑选音色</h2><p>{model.name}</p></div><button ref={back} onClick={onBack}>返回模型</button></header>
    <div className="rl-voice-toolbar">
      <input aria-label="搜索音色或我的备注" placeholder="搜索音色或我的备注" value={query} onChange={event => setQuery(event.target.value)} />
      <button aria-pressed={favoritesOnly} onClick={() => setFavoritesOnly(!favoritesOnly)}>{favoritesOnly ? "全部音色" : "只看收藏"}</button>
    </div>
    <div className="rl-modal-content">
      <p className="rl-hint">{model.family === "kokoro" ? "官方提供音色编号和样音，未逐个标注风格。用同一段文字试听，收藏喜欢的声音，也可以记下自己的听感。" : model.voices[0].description}</p>
      <button className="rl-source-link" onClick={() => void run(() => request("listening_open_source", { modelId: model.id }))}>查看官方介绍 ↗</button>
      {error && <p className="rl-error" role="alert">{error}</p>}
      {preferenceError && <p className="rl-error" role="alert">{preferenceError}</p>}
      {!voices.length && <p className="rl-hint rl-voice-empty">{favoritesOnly ? "还没有匹配的收藏音色。" : "没有找到匹配的音色。"}</p>}
      {voices.map(voice => {
        const preference = preferences[voice.sourceName];
        const audition = previewing && snapshot.speakerId === voice.id;
        const using = snapshot?.modelId === model.id && snapshot.speakerId === voice.id && !snapshot.preview;
        return <article key={voice.id} className={`rl-voice-row${selected === voice.id ? " is-selected" : ""}`}>
          <div className="rl-voice-heading"><div><h3>{preference?.note || voice.name}</h3><p>{voice.sourceName} · {voice.tags.join(" · ")}{using ? " · 正在使用" : ""}</p></div><button aria-label={`${preference?.favorite ? "取消收藏" : "收藏"}${voice.name}`} aria-pressed={!!preference?.favorite} onClick={() => update(voice, { favorite: !preference?.favorite })}>{preference?.favorite ? "★" : "☆"}</button></div>
          <div className="rl-actions">
            <button onClick={() => audition ? void run(() => listening.command({ action: "stop" })) : preview(voice)}>{audition ? "停止试听" : "试听"}</button>
            <button className="rl-primary" disabled={using} onClick={() => { setSelected(voice.id); void run(() => listening.command({ action: "voice", modelId: model.id, speakerId: voice.id })); }}>{using ? "正在使用" : "使用此音色"}</button>
          </div>
          {selected === voice.id && <label className="rl-voice-note">我的备注<input key={voice.sourceName} aria-label={`${voice.name}我的备注`} maxLength={40} placeholder="试听后记下自己的听感" defaultValue={preference?.note ?? ""} onBlur={event => update(voice, { note: event.target.value.trim() })} /></label>}
        </article>;
      })}
    </div>
    <footer className="rl-voice-compare"><button disabled={selectedIndex <= 0} onClick={() => compare(-1)}>试听上一个</button><span aria-live="polite">{previewing ? snapshot.state === "playing" ? "正在试听" : "正在准备试听" : "同文对比"}</span><button disabled={selectedIndex < 0 || selectedIndex >= voices.length - 1} onClick={() => compare(1)}>试听下一个</button></footer>
  </section>;
}
