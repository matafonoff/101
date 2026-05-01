import { Provider } from '@angular/core';

import { isTauriRuntime } from '../../bridge/is-tauri-runtime';

import { BrowserLocalGameApi } from './browser-local-game.api';
import { LocalGameApi } from './local-game.api';
import { TauriLocalGameApi } from './tauri-local-game.api';

/**
 * Wires the abstract `LocalGameApi` token to the implementation that fits
 * the current host: the Tauri-backed bridge inside the desktop/mobile
 * shell, or a throwing stub when the page is served in a plain browser.
 */
export const provideLocalGameApi = (): Provider => {
  return {
    provide: LocalGameApi,
    useClass: isTauriRuntime() ? TauriLocalGameApi : BrowserLocalGameApi,
  };
};
