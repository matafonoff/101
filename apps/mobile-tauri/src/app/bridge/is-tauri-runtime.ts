/**
 * True when Angular is booting inside the Tauri webview. Tauri injects a
 * `__TAURI_INTERNALS__` global on `window`, which we use as a cheap and
 * synchronous detection mechanism so DI providers can choose the right
 * implementation at config time.
 */
export const isTauriRuntime = (): boolean => {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
};
