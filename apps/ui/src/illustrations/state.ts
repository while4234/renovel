import type { Capabilities, CharacterIndexEntry, GeneratorDraft, GenerationMode, ImageAsset, ImageInput, IllustrationPurpose, Scene, SizeOption, StyleId } from "./types";

export const IMAGE_STYLES: { id: StyleId; label: string; description: string }[] = [
  { id: "photorealistic", label: "真人", description: "自然摄影光影与真实材质" },
  { id: "japanese_game_cg", label: "3D", description: "中国国漫 3D、人物与场景统一渲染" },
  { id: "japanese_anime", label: "日漫", description: "二维动漫线条与赛璐璐上色" },
  { id: "korean_manhwa", label: "韩漫", description: "彩色条漫线条与细腻渐变" },
];
export const PURPOSE_LABELS = { cover: "封面", character: "角色立绘", scene: "场景插图" };
/** Keep one portrait default across single and batch illustration flows. */
export const DEFAULT_ILLUSTRATION_SIZE = "1024x1536";

/** Providers may resize or round their native output. Only a material change
 * in shape needs attention; actual pixels remain recorded on the asset. */
export function imageAspectRatioMismatch(requestedSize: string | null | undefined, width: number, height: number): boolean {
  const match = requestedSize?.match(/^(\d+)x(\d+)$/);
  if (!match || width <= 0 || height <= 0) return false;
  const requestedWidth = Number(match[1]), requestedHeight = Number(match[2]);
  if (!requestedWidth || !requestedHeight) return false;
  const actual = width * requestedHeight, requested = height * requestedWidth;
  return Math.abs(actual - requested) / Math.max(actual, requested) > 0.02;
}
export const RUNNING_STATUSES = new Set(["queued", "running", "sending", "sent", "generating", "processing", "pending"]);

/** Resolve only at the UI boundary; stored task and prompt provenance stays untouched. */
export function resolveCharacterId(id: string, redirects: Record<string, string> = {}): string {
  const visited = new Set<string>();
  let current = id;
  while (Object.hasOwn(redirects, current) && redirects[current]) {
    if (visited.has(current)) return id;
    visited.add(current);
    current = redirects[current];
  }
  return current;
}
export function sameIllustrationTarget(purpose: IllustrationPurpose, left: string | null | undefined, right: string | null | undefined, redirects: Record<string, string> = {}): boolean {
  return purpose === "character"
    ? resolveCharacterId(left ?? "", redirects) === resolveCharacterId(right ?? "", redirects)
    : (left ?? null) === (right ?? null);
}
export function resolveInputCharacters<T extends ImageInput>(input: T, redirects: Record<string, string> = {}): T {
  return { ...input,
    targetId: input.purpose === "character" && input.targetId ? resolveCharacterId(input.targetId, redirects) : input.targetId,
    participantCharacterIds: [...new Set(input.participantCharacterIds.map(id => resolveCharacterId(id, redirects)))],
  };
}
export function inputCharactersChanged(input: ImageInput, next: ImageInput): boolean {
  return input.targetId !== next.targetId || input.participantCharacterIds.join("\0") !== next.participantCharacterIds.join("\0");
}
/** Cached UI drafts follow canonical identities; frozen task/prompt receipts remain unchanged. */
export function resolveDraftCharacters(draft: GeneratorDraft, redirects: Record<string, string> = {}, characters: CharacterIndexEntry[] = [], assets: ImageAsset[] = []): GeneratorDraft {
  const originalIds = draft.participantCharacterIds ?? [];
  const participantCharacterIds = [...new Set(originalIds.map(id => resolveCharacterId(id, redirects)))];
  if (participantCharacterIds.join("\0") === originalIds.join("\0")) return draft;
  return withPrimaryPortraits(initialDraft({ ...draft, participantCharacterIds, effectivePrompt: "", promptDraft: null, unknownStyleConfirmed: false,
    participantSelectionRequired: draft.participantSelectionRequired || participantCharacterIds.length < originalIds.length,
    excludedParticipantIds: [...new Set((draft.excludedParticipantIds ?? []).map(id => resolveCharacterId(id, redirects)))],
  }), characters, assets);
}

export function initialDraft(saved: Partial<GeneratorDraft> = {}): GeneratorDraft {
  const draft: GeneratorDraft = {
    mode: "text_to_image", styleId: "photorealistic", requestedSize: DEFAULT_ILLUSTRATION_SIZE,
    modelId: "", promptModelId: null, promptTemplateId: null, userInstructions: "", effectivePrompt: "", promptDraft: null,
    referenceAssetIds: [], participantCharacterIds: [], unknownStyleConfirmed: false, ...saved,
  };
  return draft.mode === "image_to_image" ? { ...draft, styleId: null } : draft;
}
export function changeMode(draft: GeneratorDraft, mode: GenerationMode): GeneratorDraft {
  if (mode === draft.mode && !(mode === "image_to_image" && draft.styleId)) return draft;
  return { ...draft, mode, styleId: mode === "image_to_image" ? null : "photorealistic", effectivePrompt: "", promptDraft: null, unknownStyleConfirmed: false };
}
export function selectCharacterReference(draft: GeneratorDraft, asset: ImageAsset, characterId: string, assets: ImageAsset[]): string[] {
  return draft.participantCharacterIds.map(id => id === characterId ? asset.id : draft.referenceAssetIds.find(reference => assets.find(candidate => candidate.id === reference)?.targetId === id)).filter((id): id is string => Boolean(id));
}
export function sceneParticipantSelection(scene: Scene, selectedIds?: string[]): { selectedIds: string[]; excludedIds: string[]; requiresConfirmation: boolean } {
  const candidates = new Set(scene.candidateCharacterIds ?? []);
  const previous = selectedIds ?? (scene.draft?.charactersConfirmed ? scene.draft.characterIds : scene.candidateCharacterIds ?? []);
  const excludedIds = previous.filter(id => !candidates.has(id));
  return {
    selectedIds: [...new Set(previous.filter(id => candidates.has(id)))],
    excludedIds,
    requiresConfirmation: Boolean(scene.participantSelectionRequired) || excludedIds.length > 0,
  };
}
export function sceneCandidateCharacters(scene: Scene, characters: CharacterIndexEntry[], search = ""): CharacterIndexEntry[] {
  const query = search.trim().toLocaleLowerCase();
  const index = new Map(characters.map(character => [character.id, character]));
  return [...new Set(scene.candidateCharacterIds ?? [])].map(id => index.get(id)).filter((character): character is CharacterIndexEntry => Boolean(character))
    .filter(character => `${character.name} ${(character.aliases ?? []).join(" ")}`.toLocaleLowerCase().includes(query));
}
/** Fill only missing references. An explicitly chosen version always wins over a later primary change. */
export function withPrimaryPortraits(draft: GeneratorDraft, characters: CharacterIndexEntry[], assets: ImageAsset[]): GeneratorDraft {
  if (draft.mode !== "image_to_image" || !draft.participantCharacterIds.length) return draft;
  const isPortraitFor = (assetId: string, characterId: string) => assets.some(asset => asset.id === assetId && asset.purpose === "character" && asset.targetId === characterId);
  const referenceAssetIds = draft.participantCharacterIds.map(characterId => {
    const selected = draft.referenceAssetIds.find(assetId => isPortraitFor(assetId, characterId));
    if (selected) return selected;
    const primary = characters.find(character => character.id === characterId)?.primaryPortraitAssetId;
    return primary && isPortraitFor(primary, characterId) ? primary : null;
  }).filter((id): id is string => Boolean(id));
  return { ...draft, referenceAssetIds };
}
export function changeSceneParticipants(draft: GeneratorDraft, participantCharacterIds: string[], characters: CharacterIndexEntry[], assets: ImageAsset[]): GeneratorDraft {
  const referenceAssetIds = draft.referenceAssetIds.filter(id => assets.some(asset => asset.id === id && asset.targetId && participantCharacterIds.includes(asset.targetId)));
  return withPrimaryPortraits({ ...draft, participantCharacterIds, referenceAssetIds, effectivePrompt: "", promptDraft: null, unknownStyleConfirmed: false }, characters, assets);
}
export function referenceCapacity(purpose: IllustrationPurpose, draft: GeneratorDraft, maximum: number | null | undefined): { required: number; supported: number | null; blocked: boolean } {
  const required = draft.mode === "image_to_image" ? Math.max(draft.referenceAssetIds.length, purpose === "scene" ? draft.participantCharacterIds.length : 1) : 0;
  const supported = typeof maximum === "number" && Number.isInteger(maximum) && maximum >= 0 ? maximum : null;
  return { required, supported, blocked: required > 0 && (supported === null || required > supported) };
}
export function styleLabel(id?: string | null): string {
  return IMAGE_STYLES.find(style => style.id === id)?.label ?? "原图风格";
}
export function ratioFromSize(size: string): string {
  const [width, height] = size.split("x").map(Number);
  if (!width || !height) return size;
  const known: [number, number][] = [[1, 1], [3, 2], [2, 3], [4, 3], [3, 4], [16, 9], [9, 16], [21, 9]];
  const ratio = known.find(([w, h]) => Math.abs(width / height - w / h) < 0.025);
  return ratio ? ratio.join(":") : `${width}:${height}`;
}
export function supportedSize(current: string, options: SizeOption[]): boolean {
  return options.some(option => option.size === current);
}
export function resolutionOptions(caps: Capabilities) {
  const rank: Record<string, number> = { "1K": 1024, "1080P": 1080, "2K": 2048, "3K": 3072, "4K": 4096 };
  return [...(caps.resolution?.options ?? [])].sort((a, b) => (rank[a.value] ?? Infinity) - (rank[b.value] ?? Infinity));
}
export function sizesForResolution(caps: Capabilities, resolution?: string): SizeOption[] {
  const option = caps.resolution?.options.find(option => option.value === resolution);
  return option?.sizes ? caps.sizes.filter(size => option.sizes!.includes(size.size)) : caps.sizes;
}
export function sizeForNewResolution(caps: Capabilities, size: string, resolution?: string): string {
  const sizes = sizesForResolution(caps, resolution);
  const ratio = caps.sizes.find(option => option.size === size)?.ratio;
  return sizes.find(option => option.size === size)?.size ?? sizes.find(option => option.ratio === ratio)?.size ?? preferredImageSize(sizes) ?? size;
}
export function preferredImageSize(options: SizeOption[]): string | undefined {
  const portrait = options.find(option => option.ratio === "2:3");
  if (portrait) return portrait.size;
  const ratio = (option: SizeOption) => {
    const [width, height] = option.size.split("x").map(Number);
    return width / height;
  };
  const alternatives = options.filter(option => ratio(option) > 0 && ratio(option) < 1);
  alternatives.sort((a, b) => Math.abs(ratio(a) - 2 / 3) - Math.abs(ratio(b) - 2 / 3));
  return alternatives[0]?.size ?? options.find(option => option.ratio === "1:1")?.size ?? options[0]?.size;
}
export function isLegacyPromptTemplate(version?: string): boolean {
  return Boolean(version && /^illustration-(?:draft|prompt)-v[123]$/.test(version));
}
export function imageInput(projectId: string, purpose: IllustrationPurpose, targetId: string | null, draft: GeneratorDraft): ImageInput {
  return { projectId, purpose, targetId, mode: draft.mode, styleId: draft.mode === "image_to_image" ? null : draft.styleId,
    requestedSize: draft.requestedSize, ...(draft.resolution ? { resolution: draft.resolution } : {}), userInstructions: draft.userInstructions,
    referenceAssetIds: draft.mode === "image_to_image" ? draft.referenceAssetIds : [],
    participantCharacterIds: purpose === "scene" ? draft.participantCharacterIds : [],
    unknownStyleConfirmed: draft.mode === "image_to_image" && draft.unknownStyleConfirmed,
    contextRevision: draft.promptDraft?.context.contextHash ?? null };
}
export function referenceIssues(purpose: IllustrationPurpose, draft: GeneratorDraft, assets: ImageAsset[], names: Map<string, string>): string[] {
  if (draft.mode !== "image_to_image") return [];
  const references = draft.referenceAssetIds.map(id => assets.find(asset => asset.id === id)).filter((asset): asset is ImageAsset => Boolean(asset));
  const issues: string[] = [];
  if (!references.length) issues.push("请先选择参考图片");
  if (references.length !== draft.referenceAssetIds.length) issues.push("部分参考图片已删除，请重新选择");
  if (purpose === "scene") {
    for (const id of draft.participantCharacterIds) {
      if (!references.some(asset => asset.purpose === "character" && asset.targetId === id)) issues.push(`请为「${names.get(id) ?? "所选角色"}」生成并选择立绘`);
    }
  }
  const styles = new Set(references.map(asset => asset.originStyleGroup).filter(Boolean));
  if (styles.size > 1) issues.push("参考图风格不一致，请为角色选择同一风格的立绘");
  if (references.some(asset => !asset.originStyleGroup) && !draft.unknownStyleConfirmed) issues.push("请确认上传参考图的风格兼容");
  return issues;
}

/** A result belongs to the exact inputs and edit revision that started it. */
export class PromptEditGuard {
  private revision = 0;
  private request = 0;
  edit(): void { this.revision += 1; }
  begin(): { revision: number; request: number } { return { revision: this.revision, request: ++this.request }; }
  accepts(ticket: { revision: number; request: number }): boolean { return ticket.revision === this.revision && ticket.request === this.request; }
  current(ticket: { request: number }): boolean { return ticket.request === this.request; }
  cancel(): void { this.request += 1; }
}
