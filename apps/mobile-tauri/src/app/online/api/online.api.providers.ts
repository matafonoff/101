import { isTauriRuntime } from '../../bridge/is-tauri-runtime';
import { OnlineApi } from './online.api';
import { TauriOnlineApi } from './tauri-online.api';
import { BrowserOnlineApi } from './browser-online.api';

export function provideOnlineApi() {
  return [
    {
      provide: OnlineApi,
      useFactory: () => (isTauriRuntime() ? new TauriOnlineApi() : new BrowserOnlineApi()),
    },
  ];
}
