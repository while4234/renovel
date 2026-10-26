import { useEffect, useRef, useState } from "react";
import type { IllustrationClient } from "./client";
import type { Capabilities } from "./types";
import { chooseBatchDimensions, type BatchDimensions, type ExplicitImageSize } from "./batch-dimensions";
import { sizesForResolution } from "./state";

export function useBatchDimensions(client: IllustrationClient, modelId: string, enabled: boolean) {
  const explicit = useRef<ExplicitImageSize | undefined>(undefined);
  const [attempt, setAttempt] = useState(0);
  const [result, setResult] = useState<{ modelId: string; capabilities: Capabilities; choice: BatchDimensions }>();
  const [pending, setPending] = useState(false);
  const [error, setError] = useState("");
  useEffect(() => {
    if (!enabled || !modelId) return;
    let active = true;
    setPending(true); setError("");
    void client.capabilities(modelId).then(capabilities => {
      if (!active) return;
      const choice = chooseBatchDimensions(capabilities, explicit.current);
      if (!choice) throw new Error("当前模型没有可用的画面尺寸。");
      setResult({ modelId, capabilities, choice });
    }).catch(reason => { if (active) setError(reason instanceof Error ? reason.message : String(reason)); })
      .finally(() => { if (active) setPending(false); });
    return () => { active = false; };
  }, [client, modelId, enabled, attempt]);
  const ready = enabled && Boolean(modelId) && result?.modelId === modelId && !pending && !error;
  const sizes = result ? sizesForResolution(result.capabilities, result.choice.resolution) : [];
  const select = (size: string) => {
    const option = sizes.find(option => option.size === size);
    if (!option || !ready) return;
    explicit.current = option;
    setResult(previous => previous && ({ ...previous, choice: { ...previous.choice, ...option, notice: "" } }));
  };
  return { ready, loading: enabled && Boolean(modelId) && (pending || !result && !error), error,
    choice: result?.choice, sizes, select, retry: () => setAttempt(value => value + 1) };
}
