import {
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  computed,
  inject,
  signal,
  OnInit,
} from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

import { LocalGameApi } from '../../../game/api/local-game.api';
import { LocalGameStore } from '../../../game/store/local-game.store';
import { GameTableComponent } from '../../../game/components/game-table/game-table.component';
import { OnlineLocalGameApi } from '../../api/online-local-game.api';
import { RoomStatus } from '../../models';
import { OnlineRoomStore } from '../../store/online-room.store';
import { OnlineGameStore } from '../../store/online-game.store';
import { OnlineUserStore } from '../../store/online-user.store';

@Component({
  selector: 'app-room-panel',
  standalone: true,
  imports: [TranslocoPipe, GameTableComponent],
  templateUrl: './room-panel.component.html',
  changeDetection: ChangeDetectionStrategy.OnPush,
  providers: [
    { provide: LocalGameApi, useClass: OnlineLocalGameApi },
    LocalGameStore,
  ],
})
export class RoomPanelComponent implements OnInit {
  protected readonly _room = inject(OnlineRoomStore);
  protected readonly _game = inject(OnlineGameStore);
  readonly #user = inject(OnlineUserStore);
  readonly #destroyRef = inject(DestroyRef);

  protected readonly RoomStatus = RoomStatus;

  protected readonly _isHost = computed(
    () => this._room.activeRoom()?.hostUserId === this.#user.profile()?.id,
  );

  protected readonly _countdown = signal<number>(0);

  protected readonly _currentUserIsReady = computed(() => {
    const myId = this.#user.profile()?.id;
    if (!myId) return false;
    return this._room.activeRoom()?.seats.some((s) => s.userId === myId && s.isReady) ?? false;
  });

  /** True when every occupied seat has confirmed readiness. */
  protected readonly _allPlayersReady = computed(() => {
    const room = this._room.activeRoom();
    if (!room) return false;
    const occupied = room.seats.filter((s) => s.userId !== null && !s.isSpectator);
    return occupied.length >= 2 && occupied.every((s) => s.isReady);
  });

  #countdownInterval: ReturnType<typeof setInterval> | null = null;

  ngOnInit(): void {
    const intervalId = setInterval(() => {
      const deadline = this._room.activeRoom()?.readyCheckDeadlineMs;
      if (deadline != null) {
        const remaining = Math.max(0, Math.ceil((deadline - Date.now()) / 1000));
        this._countdown.set(remaining);
      } else {
        this._countdown.set(0);
      }
    }, 500);
    this.#countdownInterval = intervalId;
    this.#destroyRef.onDestroy(() => clearInterval(intervalId));
  }

  protected async _onLeave(): Promise<void> {
    await this._room.leaveRoom();
  }

  protected async _onStartGame(): Promise<void> {
    await this._room.startRoomGame();
  }

  protected async _onSetReady(): Promise<void> {
    await this._room.setReady();
  }

}
