import { useEffect, useState } from "react";
import type { IllustrationClient } from "./client";
import { preferredImageSize, resolutionOptions, sizeForNewResolution, sizesForResolution } from "./state";
import type { Capabilities } from "./types";

export function useCharacterDimensions(client: IllustrationClient, modelId: string) {
  const [result, setResult] = useState<{ modelId: string; caps: Capabilities; size: string; resolution: string }>();
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(false);
  const [attempt, setAttempt] = useState(0);
  useEffect(() => {
    let active = true;
    setError(""); setLoading(Boolean(modelId));
    if (modelId) void client.capabilities(modelId).then(caps => {
      if (!active) return;
      const resolution = resolutionOptions(caps)[0]?.value ?? "";
      const sizes = sizesForResolution(caps, resolution);
      if (!sizes.length) throw new Error("当前模型没有可用画面尺寸。");
      const size = preferredImageSize(sizes);
      if (!size) throw new Error("当前模型没有可用画面尺寸。");
      setResult({ modelId, caps, resolution, size });
    }).catch(reason => { if (active) setError(reason instanceof Error ? reason.message : String(reason)); })
      .finally(() => { if (active) setLoading(false); });
    return () => { active = false; };
  }, [client, modelId, attempt]);
  const ready = Boolean(modelId && result?.modelId === modelId && !loading && !error);
  return { ready, error, loading, size: ready ? result!.size : "", resolution: ready ? result!.resolution : "",
    sizes: ready ? sizesForResolution(result!.caps, result!.resolution) : [], resolutions: ready ? resolutionOptions(result!.caps) : [],
    modes: ready ? result!.caps.modes : [], retry: () => setAttempt(value => value + 1),
    selectSize: (size: string) => { if (ready && sizesForResolution(result!.caps, result!.resolution).some(option => option.size === size)) setResult(previous => previous && ({ ...previous, size })); },
    selectResolution: (resolution: string) => { if (ready && resolutionOptions(result!.caps).some(option => option.value === resolution)) setResult(previous => previous && ({ ...previous, resolution, size: sizeForNewResolution(previous.caps, previous.size, resolution) })); },
  };
}
