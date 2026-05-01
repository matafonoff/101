import { ApplicationConfig, provideBrowserGlobalErrorListeners } from '@angular/core';

import { provideNativeBridge } from './bridge/native-bridge.providers';
import { provideLocalGameApi } from './game/api/local-game.api.providers';
import { LocalGameStore } from './game/store/local-game.store';

export const appConfig: ApplicationConfig = {
  providers: [
    provideBrowserGlobalErrorListeners(),
    provideNativeBridge(),
    provideLocalGameApi(),
    LocalGameStore,
  ],
};
