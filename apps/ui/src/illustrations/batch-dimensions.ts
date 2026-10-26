import { preferredImageSize, resolutionOptions, sizesForResolution } from "./state";
import type { Capabilities } from "./types";

export interface ExplicitImageSize { size: string; ratio: string }
export interface BatchDimensions extends ExplicitImageSize { resolution: string; notice: string }

export function chooseBatchDimensions(caps: Capabilities, explicit?: ExplicitImageSize): BatchDimensions | undefined {
  const tiers = resolutionOptions(caps);
  const choices = (tiers.length ? tiers.map(tier => tier.value) : [""])
    .flatMap(resolution => sizesForResolution(caps, resolution).map(size => ({ ...size, resolution })));
  const desiredRatio = explicit?.ratio ?? "2:3";
  const chosen = (explicit && choices.find(choice => choice.size === explicit.size))
    || choices.find(choice => choice.ratio === desiredRatio)
    || choices.find(choice => choice.size === preferredImageSize(choices));
  if (!chosen) return undefined;
  const notice = chosen.ratio === desiredRatio ? "" : explicit
    ? `当前模型不支持原画面比例，已改为 ${chosen.ratio}。`
    : `当前模型不支持 2:3，已选择 ${chosen.ratio}。`;
  return { ...chosen, notice };
}
