import { Provider } from '@angular/core';

import { BrowserNativeBridge } from './browser-native-bridge';
import { isTauriRuntime } from './is-tauri-runtime';
import { NativeBridge } from './native-bridge';
import { TauriNativeBridge } from './tauri-native-bridge';

export const provideNativeBridge = (): Provider => {
  return {
    provide: NativeBridge,
    useClass: isTauriRuntime() ? TauriNativeBridge : BrowserNativeBridge,
  };
};
