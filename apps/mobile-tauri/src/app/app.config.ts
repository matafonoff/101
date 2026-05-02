import {
  ApplicationConfig,
  provideBrowserGlobalErrorListeners,
  provideZonelessChangeDetection,
} from '@angular/core';

import { provideAppI18n } from './core/i18n/app-i18n.providers';
import { provideNativeBridge } from './bridge/native-bridge.providers';
import { provideLocalGameApi } from './game/api/local-game.api.providers';
import { LocalGameStore } from './game/store/local-game.store';
import { provideOnlineApi } from './online/api/online.api.providers';
import { OnlineConnectionStore } from './online/store/online-connection.store';
import { OnlineUserStore } from './online/store/online-user.store';
import { OnlineRoomStore } from './online/store/online-room.store';
import { OnlineGameStore } from './online/store/online-game.store';
import { FriendStore } from './online/store/friend.store';

export const appConfig: ApplicationConfig = {
  providers: [
    provideBrowserGlobalErrorListeners(),
    provideZonelessChangeDetection(),
    ...provideAppI18n(),
    provideNativeBridge(),
    provideLocalGameApi(),
    LocalGameStore,
    ...provideOnlineApi(),
    OnlineConnectionStore,
    OnlineUserStore,
    OnlineRoomStore,
    OnlineGameStore,
    FriendStore,
  ],
};
