// @generated from contracts/listening.schema.json; do not edit.

export type SpeechSentence = {
  index: number;
  startUtf16: number;
  endUtf16: number;
  text: string;
};

export type ListeningChapter = {
  id: string;
  title: string;
};

export type ListeningSnapshot = {
  generation: number;
  sentenceIndex: number;
  positionMs: number;
  chapterIndex: number;
  speakerId: number;
  state: string;
  projectId: string;
  projectName: string;
  chapterId: string;
  chapterTitle: string;
  sourceType: string;
  contentHash: string;
  modelId: string;
  sentences: Array<SpeechSentence>;
  chapters: Array<ListeningChapter>;
  speed: number;
  error: string | null;
  notice: string | null;
  preview: boolean;
  prefetchSegments: number;
  buffer: ListeningBuffer;
};

export type TtsVoice = {
  id: number;
  name: string;
  tags: Array<string>;
  sourceName: string;
  description: string;
};

export type TtsModelManifest = {
  id: string;
  name: string;
  family: string;
  revision: string;
  url: string;
  sha256: string;
  modelFile: string;
  resourceTier: string;
  license: string;
  sourceUrl: string;
  downloadBytes: number;
  installedBytes: number;
  defaultSpeakerId: number;
  files: Array<string>;
  voices: Array<TtsVoice>;
};

export type TtsModelStatus = {
  manifest: TtsModelManifest;
  state: string;
  receivedBytes: number;
  error: string | null;
};

export type ListeningBookmark = {
  projectId: string;
  chapterId: string;
  contentHash: string;
  modelId: string;
  offsetUtf16: number;
  positionMs: number;
  speakerId: number;
  speed: number;
  prefetchSegments?: number;
};

export type ListeningCommand = {
  action: "start";
  projectId: string;
  chapterId: string;
  offsetUtf16?: number;
  restore?: boolean;
} | {
  action: "seek";
  chapterId: string;
  offsetUtf16: number;
} | {
  action: "speed";
  speed: number;
} | {
  action: "voice";
  modelId: string;
  speakerId: number;
} | {
  action: "preview";
  modelId: string;
  speakerId: number;
} | {
  action: "pause";
} | {
  action: "resume";
} | {
  action: "stop";
} | {
  action: "previous";
} | {
  action: "next";
} | {
  action: "prefetch";
  segments: number;
};

export type ListeningBuffer = {
  readySegments: number;
  readyMs: number;
  preparingCharacters: number;
  waitMs: number;
  lastSynthesisMs: number;
  lastAudioMs: number;
  lastModelLoadMs: number;
  preparingChapterId: string;
  preparingSentence: number | null;
};
