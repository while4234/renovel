export type IllustrationPurpose = "cover" | "character" | "scene";
export type GenerationMode = "text_to_image" | "image_to_image";
export type StyleId = "photorealistic" | "japanese_game_cg" | "japanese_anime" | "korean_manhwa";
export type OpenView = { projectId: string; view: "cover" | "workspace" | "model"; modelId?: string; provider?: string; purpose?: IllustrationPurpose; targetId?: string | null; batchId?: string | null; initialRecordKind?: "image" | "video" };

export interface Character {
  id: string; name: string; aliases: string[]; description: string;
  appearanceChapters: number; summarizedChapters: number; appearanceProbability: number;
  firstChapterOrder: number; revision: number; primaryPortraitAssetId?: string | null;
}
export type CharacterIndexEntry = Character;
export interface CharacterPage {
  items: Character[]; page: number; pageSize: number; total: number; totalPages: number; summarizedChapters: number;
}
export interface SceneSource {
  chapterId: string; chapterHash: string; summaryRevisionId: string; candidateId: string;
  sourceId: string; sourceRevision: number; splitRevision: number; startByte?: number; endByte?: number;
}
export interface SceneDraft {
  // Legacy API name: supplemental drawing instructions, not identified scene evidence.
  description: string; characterIds: string[]; charactersConfirmed: boolean; revision: number;
}
export interface Scene {
  id: string; projectId: string; chapterOrder: number; chapterTitle?: string | null; source: SceneSource;
  categoryName?: string | null;
  categoryId?: string | null;
  evidence: string; reviewRequired: boolean; rewriteDecision: string; draft?: SceneDraft | null;
  candidateCharacterIds: string[]; participantSelectionRequired: boolean;
}
export interface ImageAsset {
  id: string; projectId: string; purpose: IllustrationPurpose; targetId: string | null;
  blobHash: string; mimeType: string; width: number; height: number; byteLen: number;
  requestedSize?: string | null; originStyleGroup?: string | null; promptDraftId?: string | null;
  createdAt: number; provenance?: Record<string, unknown>;
}
export interface ImageModel {
  id: string; name: string; generationModelId: string; editModelId: string; revision?: number;
}
export interface ImageInput {
  projectId: string; purpose: IllustrationPurpose; targetId: string | null; mode: GenerationMode;
  styleId: StyleId | null; userInstructions: string; requestedSize: string;
  resolution?: string;
  referenceAssetIds: string[]; participantCharacterIds: string[]; unknownStyleConfirmed: boolean;
  contextRevision: string | null;
}
export interface PromptDraft {
  id: string; revision: number; generatedPrompt: string; effectivePrompt: string;
  purpose?: IllustrationPurpose; targetId?: string | null; createdAt?: number;
  context: { modelId?: string; modelScope?: string; contextHash?: string; availableChapters?: number; includedChapters?: number; templateVersion?: string; materialBudget?: number | null; materialCoverage?: import("@renovel/contracts/illustration").PromptMaterialCoverage | null };
}
export interface ImageJob {
  id: string; status: string; error?: string | null; assetId?: string | null; createdAt: number;
  request: ImageInput & { effectivePrompt: string; modelId: string; promptDraftId?: string | null; parameters?: Record<string, unknown> };
}
export interface Placement {
  id: string; sceneId: string; assetId: string; status: string; caption: string; afterByte?: number;
}
export interface Workspace {
  projectName: string; characters: CharacterPage; characterIndex: CharacterIndexEntry[];
  characterRedirects?: Record<string, string>;
  identityRecovery?: { version: number; uncertainAssetIds: string[]; restoredCharacterIds: string[]; requiresSceneConfirmation: boolean } | null;
  scenes: Scene[]; assets: ImageAsset[]; jobs: ImageJob[]; placements: Placement[];
  cover: { assetId?: string | null; thumbnailCrop?: { x: number; y: number; scale: number } } | null; models: ImageModel[];
}
export type BatchSceneStatus = "queued" | "prompting" | "generating" | "placing" | "succeeded" | "failed" | "cancelled" | "unknown" | "placement_pending";
export interface IllustrationBatchConfig {
  styleIds?: StyleId[]; skipExistingPortraits?: boolean;
  mode: GenerationMode; styleId: StyleId | null; promptModelId?: string | null; promptTemplateId?: string | null;
  promptModelRevision?: number | null; promptTemplateSnapshot?: Record<string, unknown> | null; promptTemplateFrozen?: boolean;
  imageModelId: string; imageModelRevision?: number; imageModelConfigHash?: string; requestedSize: string; resolution?: string | null; concurrency: number;
  promptMaxAttempts: number; imageMaxAttempts: number;
}
export interface IllustrationBatchScene {
  id: string; batchId: string; projectId: string; sceneId: string; chapterId: string; chapterOrder: number;
  participantCharacterIds: string[]; referenceAssetIds: string[]; status: BatchSceneStatus;
  promptAttempts: number; imageAttempts: number; promptTaskId?: string | null; imageJobId?: string | null;
  promptDraftId?: string | null; assetId?: string | null; placementId?: string | null; error?: string | null;
  createdAt: number; updatedAt: number;
}
export interface IllustrationBatch {
  purpose?: "scene" | "character"; skipped?: number; characterItems?: IllustrationBatchCharacter[];
  id: string; projectId: string; config: IllustrationBatchConfig; status: string; total: number;
  succeeded: number; failed: number; cancelled: number; createdAt: number; updatedAt: number;
  cancelRequested: boolean; scenes: IllustrationBatchScene[];
}
export interface IllustrationBatchCharacter {
  id: string; batchId: string; projectId: string; characterId: string; characterName: string;
  characterRevision: number; ordinal: number; styleId: StyleId | null; referenceStyleId?: StyleId | null; referenceAssetIds: string[];
  status: "queued" | "prompting" | "generating" | "succeeded" | "failed" | "cancelled" | "unknown" | "skipped";
  promptAttempts: number; imageAttempts: number; promptTaskId?: string | null; imageJobId?: string | null;
  promptDraftId?: string | null; assetId?: string | null; matchedAssetId?: string | null; error?: string | null;
  createdAt: number; updatedAt: number;
}
export interface BatchCharacterOption {
  character: Character; portraits: ImageAsset[]; activeStyleIds: (StyleId | null)[];
}
export interface CharacterBatchOptions extends IllustrationBatchOptions {
  purpose: "character"; characterOptions: BatchCharacterOption[];
}
export interface BatchSceneOption {
  scene: Scene; hasAsset: boolean; placementCount: number; locked: boolean; lockReason?: string | null;
  eligibleCharacterIds: string[]; textToImageSelectable: boolean; imageToImageSelectable: boolean;
}
export interface IllustrationBatchOptions {
  sceneCategoryCatalog?: SceneCategoryCatalog;
  scenes: BatchSceneOption[]; characters: CharacterIndexEntry[]; models: ImageModel[];
  defaults: { imageModelId?: string | null; promptModelId?: string | null; promptTemplateId?: string | null; mode: GenerationMode; styleId: StyleId; concurrency: number; promptMaxAttempts: number; imageMaxAttempts: number };
  batches: IllustrationBatch[];
}
export interface SceneCategoryCatalog { templateId: string | null; categories: { id: string; name: string }[] }
export interface SizeOption { size: string; ratio: string }
export interface ResolutionOption { value: string; sizes?: string[] }
export interface Capabilities {
  sizes: SizeOption[]; modes: GenerationMode[]; maxReferenceImages?: number | null;
  resolution?: { parameter: "resolution" | "image_size" | "size"; options: ResolutionOption[] };
  referenceLimitSource?: "reviewed" | "conservative";
}
export interface GeneratorDraft {
  mode: GenerationMode; styleId: StyleId | null; requestedSize: string; modelId: string;
  promptModelId?: string | null;
  promptTemplateId?: string | null;
  resolution?: string;
  userInstructions: string; effectivePrompt: string; promptDraft: PromptDraft | null;
  referenceAssetIds: string[]; participantCharacterIds: string[]; unknownStyleConfirmed: boolean;
  participantSelectionRequired?: boolean; excludedParticipantIds?: string[];
}
export type Invoke = (command: string, args?: Record<string, unknown>) => Promise<unknown>;
