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
