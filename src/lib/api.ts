import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type WordSource = "manual" | "history" | "correction";

export interface DictionaryWord {
  word: string;
  source: WordSource;
  /** Unix seconds */
  added_at: number;
}

export const dictionary = {
  list: () => invoke<DictionaryWord[]>("dictionary_list"),
  add: (word: string) => invoke<DictionaryWord[]>("dictionary_add", { word }),
  remove: (word: string) => invoke<DictionaryWord[]>("dictionary_remove", { word }),
};

/** A short phrase and the saved text it expands into. Every command returns the fresh list. */
export interface Snippet { id: number; trigger: string; /** TipTap JSON */ doc: unknown; preview: string; formatted: boolean }
export const snippets = {
  list: () => invoke<Snippet[]>("snippets_list"),
  add: (trigger: string, doc: unknown) => invoke<Snippet[]>("snippets_add", { trigger, doc }),
  update: (id: number, trigger: string, doc: unknown) => invoke<Snippet[]>("snippets_update", { id, trigger, doc }),
  remove: (id: number) => invoke<Snippet[]>("snippets_remove", { id }),
};

export interface AppError {
  /** dictation: can't dictate at all. storage: dictation works, the dictionary isn't saved. */
  kind: "dictation" | "storage";
  message: string;
}

/** Errors reported before the window was listening (startup). */
export const appErrors = () => invoke<AppError[]>("app_errors");

/** Errors reported while the window is open. */
export function onAppError(handler: (error: AppError) => void): Promise<UnlistenFn> {
  return listen<AppError>("utter://error", (e) => handler(e.payload));
}

export interface HistoryEntry {
  id: number;
  /** Unix seconds */
  created_at: number;
  /** Exactly what was pasted */
  text: string;
  /** The user's fixed version, if edited */
  corrected: string | null;
  /** Foreground process at key-down, e.g. "slack.exe" */
  app: string | null;
  audio_ms: number;
  asr_ms: number;
  words: number;
  /** False when the text was left on the clipboard */
  pasted: boolean;
  has_audio: boolean;
  for_testing: boolean;
  /** True when a snippet expanded in this dictation; such rows can't be edited or retried */
  snippet: boolean;
}

export interface Stats {
  total_words: number;
  /** null until there's a minute of audio */
  wpm: number | null;
  streak_days: number;
}

export const history = {
  list: (search?: string) => invoke<HistoryEntry[]>("history_list", { search: search?.trim() || null }),
  stats: () => invoke<Stats>("history_stats", { tzOffsetMin: -new Date().getTimezoneOffset() }),
  remove: (id: number) => invoke<void>("history_delete", { id }),
  fixWord: (id: number, index: number, replacement: string) =>
    invoke<HistoryEntry>("history_fix_word", { id, index, replacement }),
  setCorrected: (id: number, text: string) => invoke<HistoryEntry>("history_set_corrected", { id, text }),
  setTesting: (id: number, on: boolean, reference?: string) =>
    invoke<HistoryEntry>("history_set_testing", { id, on, reference: reference ?? null }),
  /** Re-transcribes the saved audio with the current dictionary. Returns the new text. */
  retry: (id: number) => invoke<string>("history_retry", { id }),
};

export interface AppShare {
  label: string;
  words: number;
  /** Share of all words, rounded */
  pct: number;
}

export interface Usage {
  dictations: number;
  total_words: number;
  wpm: number | null;
  /** wpm ÷ 40 (typing) */
  times_faster: number | null;
  words_30d: number;
  words_prev_30d: number;
  /** vs the previous 30 days; null when there were no words then */
  change_pct: number | null;
  novels: number;
  words_corrected: number;
  dictionary_words: number;
  streak_days: number;
  longest_streak: number;
  /** Local day number (days since 1970-01-01) of the calendar's first cell, a Sunday */
  calendar_start: number;
  today: number;
  /** Words per day from calendar_start to today */
  calendar: number[];
  apps: AppShare[];
  apps_used: number;
}

export interface Voice {
  profile: { name: string; summary: string } | null;
  catchphrase: string | null;
  top_word: string | null;
  top_corrected: string | null;
  peak: { weekday: number; hour: number; app: string | null; title: string; summary: string } | null;
}

export interface Insights {
  usage: Usage;
  voice: Voice;
}

export const insights = {
  get: () => invoke<Insights>("insights_get", { tzOffsetMin: -new Date().getTimezoneOffset() }),
};

/** A dictation was just recorded. */
export function onDictation(handler: (entry: HistoryEntry) => void): Promise<UnlistenFn> {
  return listen<HistoryEntry>("utter://dictation", (e) => handler(e.payload));
}

export interface Settings {
  save_audio: boolean;
  /** Watch pasted text for a retyped word and offer to add it. On by default. */
  learn_corrections: boolean;
  /** null: the Windows default microphone. An endpoint ID. */
  mic_device: string | null;
  /** The picked mic's name, shown while it's unplugged */
  mic_device_name: string | null;
  /** Show the small "listening" pill while dictating. On by default. */
  show_indicator: boolean;
  /** Remove "um", "uh" and similar sounds from dictations. On by default. */
  remove_fillers: boolean;
  /** Closing the window keeps Utter running in the tray (off: it quits). On by default. */
  close_to_tray: boolean;
}

export const settings = {
  get: () => invoke<Settings>("settings_get"),
  /** Turning it off deletes saved clips that aren't marked for testing. */
  setSaveAudio: (on: boolean) => invoke<Settings>("settings_set_save_audio", { on }),
  setLearnCorrections: (on: boolean) => invoke<Settings>("settings_set_learn_corrections", { on }),
  setMic: (mic: MicInfo | null) => invoke<Settings>("settings_set_mic", { id: mic?.id ?? null, name: mic?.name ?? null }),
  setShowIndicator: (on: boolean) => invoke<Settings>("settings_set_show_indicator", { on }),
  setRemoveFillers: (on: boolean) => invoke<Settings>("settings_set_remove_fillers", { on }),
  setCloseToTray: (on: boolean) => invoke<Settings>("settings_set_close_to_tray", { on }),
};

/** The one-time "Utter is still running" notice by the tray. */
export const trayNotice = {
  /** The page is coloured and ready to be shown. */
  ready: () => invoke<void>("tray_notice_ready"),
  close: () => invoke<void>("tray_notice_close"),
};

/** Start with Windows. On by default. Each call returns whether it's on now. */
export const autostart = {
  get: () => invoke<boolean>("autostart_get"),
  set: (on: boolean) => invoke<boolean>("autostart_set", { on }),
  /** Should a hidden window stay hidden? Yes if Utter started at sign-in, or was closed to the tray. */
  staysInTray: () => invoke<boolean>("stays_in_tray"),
};

/** A word the user fixed after a paste, checked against the audio. */
export interface Suggestion {
  id: number;
  dictation_id: number;
  from: string;
  to: string;
}

export const suggestions = {
  current: () => invoke<Suggestion | null>("suggestion_current"),
  accept: (id: number) => invoke<void>("suggestion_accept", { id }),
  dismiss: (id: number) => invoke<void>("suggestion_dismiss", { id }),
};

export function onSuggestion(handler: (s: Suggestion) => void): Promise<UnlistenFn> {
  return listen<Suggestion>("utter://suggestion", (e) => handler(e.payload));
}

/** A word was added to the dictionary from outside the Dictionary page (the prompt). */
export function onDictionaryChanged(handler: () => void): Promise<UnlistenFn> {
  return listen("utter://dictionary-changed", () => handler());
}

/** What the "listening" pill shows; "hidden" fades it out before its window hides. */
export type IndicatorMode = "listening" | "working" | "hidden";

export function onIndicatorMode(handler: (mode: IndicatorMode) => void): Promise<UnlistenFn> {
  return listen<IndicatorMode>("utter://indicator", (e) => handler(e.payload));
}

/** Mic loudness 0..1 (the loudest since the last one), about 33 times a second while recording. */
export function onMicLevel(handler: (level: number) => void): Promise<UnlistenFn> {
  return listen<number>("utter://level", (e) => handler(e.payload));
}

export interface MicInfo {
  /** Windows endpoint ID: stable when the mic moves to another USB port */
  id: string;
  name: string;
}

export interface Mics {
  devices: MicInfo[];
  default: MicInfo | null;
}

export const mics = {
  list: () => invoke<Mics>("mic_list"),
};

/** primary = accent, secondary = page background, tertiary = sidebar (null/empty: worked out). */
export type Theme =
  | { kind: "preset"; id: string }
  | { kind: "custom"; primary: string; secondary: string; tertiary: string | null };

export interface PresetInfo {
  id: string;
  name: string;
  /** primary, secondary, tertiary */
  swatches: [string, string, string];
}

/** CSS custom properties, e.g. ["--ink", "#f4e7d0"]. */
export type ThemeTokens = [string, string][];

export interface ThemeState {
  theme: Theme;
  tokens: ThemeTokens;
  presets: PresetInfo[];
}

export const themes = {
  get: () => invoke<ThemeState>("theme_get"),
  set: (theme: Theme) => invoke<ThemeState>("theme_set", { theme }),
};

/** The theme changed (in any window). */
export function onThemeChanged(handler: (tokens: ThemeTokens) => void): Promise<UnlistenFn> {
  return listen<ThemeTokens>("utter://theme", (e) => handler(e.payload));
}

/** The speech model, downloaded on the first run. Dictation starts once it's ready. */
export type SpeechModelState =
  | { kind: "missing" }
  | { kind: "downloading"; done: number; total: number }
  | { kind: "ready" }
  | { kind: "error"; message: string };

export const speechModel = {
  status: () => invoke<SpeechModelState>("speech_model_status"),
  retry: () => invoke<SpeechModelState>("speech_model_download"),
};

export function onSpeechModel(handler: (s: SpeechModelState) => void): Promise<UnlistenFn> {
  return listen<SpeechModelState>("utter://speech-model", (e) => handler(e.payload));
}

/** Smart formatting's model: missing, downloading, ready, starting, running, or an error. */
export type FormattingModel =
  | { kind: "missing" }
  | { kind: "downloading"; done: number; total: number }
  | { kind: "ready" }
  | { kind: "starting" }
  | { kind: "running" }
  | { kind: "error"; message: string; model_present: boolean };

export interface FormattingStatus {
  enabled: boolean;
  /** The model can be downloaded (false until the release is published). */
  published: boolean;
  model: FormattingModel;
  size_bytes: number;
}

export const formatting = {
  status: () => invoke<FormattingStatus>("formatting_status"),
  setEnabled: (on: boolean) => invoke<FormattingStatus>("formatting_set_enabled", { on }),
  download: () => invoke<FormattingStatus>("formatting_download"),
  cancelDownload: () => invoke<void>("formatting_cancel_download"),
  remove: () => invoke<FormattingStatus>("formatting_remove"),
};

export function onFormattingStatus(handler: (s: FormattingStatus) => void): Promise<UnlistenFn> {
  return listen<FormattingStatus>("utter://formatting", (e) => handler(e.payload));
}

/** The kind of app the text goes into. */
export type StyleCategory = "personal" | "work" | "email" | "other";

/** very_casual is only allowed for personal. */
export type Tone = "formal" | "casual" | "very_casual" | "excited";

export type Styles = Record<StyleCategory, Tone>;

export const style = {
  get: () => invoke<Styles>("style_get"),
  set: (category: StyleCategory, tone: Tone) => invoke<Styles>("style_set", { category, tone }),
};

/** A dictation that couldn't be pasted, shown on the copy card. */
export interface CopyCardData {
  id: number;
  text: string;
  /** no_text_field: nothing was pasted. on_clipboard: it's already on the clipboard. */
  reason: "no_text_field" | "on_clipboard";
}

export const copyCards = {
  current: () => invoke<CopyCardData | null>("copy_card_current"),
  copy: (id: number) => invoke<void>("copy_card_copy", { id }),
  close: (id: number) => invoke<void>("copy_card_close", { id }),
};

export function onCopyCard(handler: (c: CopyCardData) => void): Promise<UnlistenFn> {
  return listen<CopyCardData>("utter://copy-card", (e) => handler(e.payload));
}

export type ShortcutId = "push_to_talk" | "hands_free" | "paste_last";

export interface ShortcutInfo {
  id: ShortcutId;
  name: string;
  /** Key names, e.g. ["Ctrl", "Win"] */
  keys: string[];
  is_default: boolean;
}

export interface CaptureResult {
  status: "saved" | "refused" | "cancelled";
  /** Why a shortcut was refused */
  message: string | null;
  /** The keys that were pressed */
  keys: string[];
  shortcuts: ShortcutInfo[];
}

export const shortcuts = {
  get: () => invoke<ShortcutInfo[]>("shortcuts_get"),
  /** Waits until the user presses and lets go of the new keys (or cancels). */
  capture: (id: ShortcutId) => invoke<CaptureResult>("shortcut_capture", { id }),
  cancelCapture: () => invoke<void>("shortcut_capture_cancel"),
  reset: (id: ShortcutId) => invoke<ShortcutInfo[]>("shortcut_reset", { id }),
};

/** The keys held so far while recording a new shortcut. */
export function onShortcutKeys(handler: (keys: string[]) => void): Promise<UnlistenFn> {
  return listen<string[]>("utter://shortcut-keys", (e) => handler(e.payload));
}

export interface UpdateInfo {
  current: string;
  /** The latest release's version, or null if none is published. */
  latest: string | null;
  newer: boolean;
  notes_url: string | null;
  /** One setup file with a published checksum: Utter can install it itself. */
  installable: boolean;
}

/** Check for updates: nothing is asked of GitHub unless the user clicks. */
export const updates = {
  check: () => invoke<UpdateInfo>("update_check"),
  /** Downloads and starts the installer of `version` (the one offered); Utter then quits. */
  install: (version: string) => invoke<void>("update_install", { version }),
  openNotes: (url: string) => invoke<void>("update_open_notes", { url }),
};
