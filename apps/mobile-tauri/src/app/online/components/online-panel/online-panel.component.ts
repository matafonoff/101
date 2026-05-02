import { ChangeDetectionStrategy, Component, DestroyRef, effect, inject, signal } from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

import { OnlineConnectionStore } from '../../store/online-connection.store';
import { OnlineGameStore } from '../../store/online-game.store';
import { OnlineRoomStore } from '../../store/online-room.store';
import { OnlineUserStore } from '../../store/online-user.store';
import { LobbyPanelComponent } from '../lobby-panel/lobby-panel.component';
import { RoomPanelComponent } from '../room-panel/room-panel.component';
import { FriendsPanelComponent } from '../friends-panel/friends-panel.component';

type OnlineTab = 'lobby' | 'friends';

@Component({
  selector: 'app-online-panel',
  standalone: true,
  imports: [
    TranslocoPipe,
    LobbyPanelComponent,
    RoomPanelComponent,
    FriendsPanelComponent,
  ],
  templateUrl: './online-panel.component.html',
  styleUrl: './online-panel.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class OnlinePanelComponent {
  protected readonly _conn = inject(OnlineConnectionStore);
  protected readonly _room = inject(OnlineRoomStore);
  readonly #user = inject(OnlineUserStore);
  readonly #game = inject(OnlineGameStore);
  #wasInRoom = false;

  protected readonly _activeTab = signal<OnlineTab>('lobby');
  protected readonly _previousTab = signal<OnlineTab>('lobby');

  constructor() {
    // Subscribe to live game view updates for the duration of this component.
    const unlistenGame = this.#game.subscribeGameView();
    inject(DestroyRef).onDestroy(unlistenGame);

    void this.#bootstrapOnlineFacade();

    effect(() => {
      const s = this._conn.status();
      if (s === 'disconnected' || s === 'failed') {
        this._room.clearActiveRoom();
        this.#game.reset();
        this._activeTab.set('lobby');
      }
    });

    // Track room enter/leave to preserve the user's previous tab.
    effect(() => {
      const room = this._room.activeRoom();
      const isInRoom = room !== null;
      if (isInRoom && !this.#wasInRoom) {
        this._previousTab.set(this._activeTab());
      } else if (!isInRoom && this.#wasInRoom) {
        this._activeTab.set(this._previousTab());
      }
      this.#wasInRoom = isInRoom;
    });
  }

  protected _setTab(tab: OnlineTab): void {
    this._activeTab.set(tab);
  }

  async #bootstrapOnlineFacade(): Promise<void> {
    await this._conn.connect();
    // Stable machine id (often shared across Tauri instances of the same app).
    const storageKey = 'game101.offline.deviceId';
    const existing = globalThis.localStorage?.getItem(storageKey);
    const stableDeviceId = existing && existing.length > 0 ? existing : crypto.randomUUID();
    globalThis.localStorage?.setItem(storageKey, stableDeviceId);
    // Per-runtime instance: separate WebViews / processes get different sessionStorage,
    // so two local app instances authenticate as different guests instead of one userId.
    const instanceKey = 'game101.online.runtimeInstanceId';
    let runtimeInstanceId = globalThis.sessionStorage?.getItem(instanceKey);
    if (!runtimeInstanceId || runtimeInstanceId.length === 0) {
      runtimeInstanceId = crypto.randomUUID();
      globalThis.sessionStorage?.setItem(instanceKey, runtimeInstanceId);
    }
    const guestAuthSubject = `${stableDeviceId}#${runtimeInstanceId}`;
    if (!this.#user.isAuthenticated()) {
      await this.#user.authGuest(guestAuthSubject);
    }
  }
}

