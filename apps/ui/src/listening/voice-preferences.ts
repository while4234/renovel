import type { TtsVoice } from "@renovel/contracts/listening";
export type VoicePreference = { favorite: boolean; note: string };
export type VoicePreferences = Record<string, VoicePreference>;
export const preferenceKey = "renovel.listening.voice-preferences.v1";
type PreferenceStorage = Pick<Storage, "getItem" | "setItem">;
export function loadVoicePreferences(storage: () => PreferenceStorage): VoicePreferences {
  try { return readVoicePreferences(storage().getItem(preferenceKey)); } catch { return {}; }
}
export function saveVoicePreferences(storage: () => PreferenceStorage, preferences: VoicePreferences): boolean {
  try { storage().setItem(preferenceKey, JSON.stringify(preferences)); return true; } catch { return false; }
}
export function readVoicePreferences(value: string | null): VoicePreferences {
  try {
    const parsed: unknown = JSON.parse(value || "{}");
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) return {};
    return Object.fromEntries(Object.entries(parsed).filter(([, item]) => item && typeof item === "object" && typeof item.favorite === "boolean" && typeof item.note === "string").map(([key, item]) => [key, { favorite: item.favorite, note: item.note.slice(0, 40) }]));
  } catch { return {}; }
}
export function filterVoices(voices: TtsVoice[], preferences: VoicePreferences, query: string, favoritesOnly: boolean): TtsVoice[] {
  const search = query.trim().toLowerCase();
  return voices.filter(voice => (!favoritesOnly || preferences[voice.sourceName]?.favorite) && `${voice.name} ${voice.sourceName} ${preferences[voice.sourceName]?.note ?? ""}`.toLowerCase().includes(search));
}
