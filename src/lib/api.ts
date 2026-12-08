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

/** Startup and runtime problems the user needs to see (missing model, database, etc.). */
export function onAppError(handler: (message: string) => void): Promise<UnlistenFn> {
  return listen<string>("utter://error", (e) => handler(e.payload));
}
