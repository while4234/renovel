import { useEffect, useState } from "react";
import type { RuntimeResponse } from "@renovel/contracts";

type ConnectionState = "connecting" | "connected" | "unavailable";

export default function App() {
  const [runtime, setRuntime] = useState<RuntimeResponse | null>(null);
  const [state, setState] = useState<ConnectionState>("connecting");

  useEffect(() => {
    let active = true;
    fetch("/api/runtime")
      .then(async (response) => {
        if (!response.ok) throw new Error(`runtime request failed: ${response.status}`);
        return (await response.json()) as RuntimeResponse;
      })
      .then((payload) => {
        if (!active) return;
        setRuntime(payload);
        setState("connected");
      })
      .catch(() => {
        if (active) setState("unavailable");
      });

    return () => {
      active = false;
    };
  }, []);

  return (
    <main className="shell">
      <header className="topbar">
        <div>
          <p className="eyebrow">RENovel</p>
          <h1>小说工作台</h1>
        </div>
        <span className={`status status-${state}`} aria-live="polite">
          {state === "connected" ? "运行时已连接" : state === "connecting" ? "连接中" : "等待运行时"}
        </span>
      </header>
      <section className="empty-state" aria-labelledby="empty-title">
        <div className="empty-icon" aria-hidden="true">✦</div>
        <h2 id="empty-title">准备开始一个工程</h2>
        <p>共享界面和 Rust 运行时骨架已就绪。后续 PR 将逐步加入工程能力。</p>
        {runtime ? (
          <dl className="runtime-card">
            <div><dt>宿主</dt><dd>{runtime.host}</dd></div>
            <div><dt>契约</dt><dd>{runtime.contractVersion}</dd></div>
            <div><dt>能力</dt><dd>{runtime.capabilities.join("、")}</dd></div>
          </dl>
        ) : (
          <p className="hint">启动本地 Web 运行时后，这里会显示连接状态。</p>
        )}
      </section>
    </main>
  );
}
