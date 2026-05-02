import {
  afterNextRender,
  ChangeDetectionStrategy,
  Component,
  DestroyRef,
  effect,
  inject,
  signal,
} from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

import { OnlineRoomStore } from '../../store/online-room.store';
import { OnlineConnectionStore } from '../../store/online-connection.store';
import { OnlineUserStore } from '../../store/online-user.store';
import type { OnlineRoomListItem } from '../../models';

@Component({
  selector: 'app-lobby-panel',
  standalone: true,
  imports: [TranslocoPipe],
  templateUrl: './lobby-panel.component.html',
  styleUrl: './lobby-panel.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class LobbyPanelComponent {
  protected readonly _rooms = inject(OnlineRoomStore);
  protected readonly _conn = inject(OnlineConnectionStore);
  readonly #user = inject(OnlineUserStore);
  readonly #destroyRef = inject(DestroyRef);
  #lobbyPoll?: ReturnType<typeof setInterval>;

  constructor() {
    let initialLoaded = false;

    // Defer the first listRooms call until authentication is complete.
    // This prevents a "not authenticated" error that would appear when
    // listRooms fires before auth_guest completes on startup.
    effect(() => {
      if (this.#user.isAuthenticated() && !initialLoaded) {
        initialLoaded = true;
        void this._rooms.listRooms();
      }
    });

    afterNextRender(() => {
      this.#lobbyPoll = setInterval(() => void this._rooms.listRooms({ silent: true }), 4000);
    });
    this.#destroyRef.onDestroy(() => {
      if (this.#lobbyPoll !== undefined) {
        clearInterval(this.#lobbyPoll);
        this.#lobbyPoll = undefined;
      }
    });
  }

  protected readonly _maxPlayers = signal<number>(4);
  protected readonly _isPublic = signal<boolean>(true);
  protected readonly _password = signal<string>('');
  protected readonly _showCreate = signal<boolean>(false);

  /** Room awaiting seat selection; non-null while seat picker is visible. */
  protected readonly _seatPickerRoom = signal<OnlineRoomListItem | null>(null);
  /** Currently highlighted seat index (1-based) in the seat picker. */
  protected readonly _selectedSeatIndex = signal<number | null>(null);

  protected _onMaxPlayersChange(ev: Event): void {
    this._maxPlayers.set(Number((ev.target as HTMLInputElement).value));
  }
  protected _onPasswordInput(ev: Event): void {
    this._password.set((ev.target as HTMLInputElement).value);
  }

  protected async _onRefresh(): Promise<void> {
    await this._rooms.listRooms();
  }

  protected async _onCreate(): Promise<void> {
    await this._rooms.createRoom({
      maxPlayers: this._maxPlayers(),
      public: this._isPublic(),
      password: this._password() || undefined,
    });
    this._showCreate.set(false);
  }

  protected async _onJoin(room: OnlineRoomListItem): Promise<void> {
    const openSeats = this._openSeatIndices(room);
    if (openSeats.length === 0) {
      await this._rooms.joinRoom({ roomId: room.roomId, asSpectator: false });
      return;
    }
    if (openSeats.length === 1) {
      await this._rooms.joinRoom({ roomId: room.roomId, asSpectator: false, seatIndex: openSeats[0] });
      return;
    }
    // Multiple seats available: show the inline seat picker.
    this._selectedSeatIndex.set(openSeats[0]);
    this._seatPickerRoom.set(room);
  }

  protected _onSeatSelect(seatIndex: number): void {
    this._selectedSeatIndex.set(seatIndex);
  }

  protected async _onSeatPickerConfirm(): Promise<void> {
    const room = this._seatPickerRoom();
    const seatIndex = this._selectedSeatIndex();
    if (!room || seatIndex === null) return;
    this._seatPickerRoom.set(null);
    this._selectedSeatIndex.set(null);
    await this._rooms.joinRoom({ roomId: room.roomId, asSpectator: false, seatIndex });
  }

  protected _onSeatPickerCancel(): void {
    this._seatPickerRoom.set(null);
    this._selectedSeatIndex.set(null);
  }

  protected _openSeatIndices(room: OnlineRoomListItem): number[] {
    if (!room.seats || room.seats.length === 0) {
      return [];
    }
    return room.seats
      .filter((seat) => !seat.isSpectator && seat.userId === null)
      .map((seat) => seat.seatIndex);
  }

  protected _showOfflineHint(): boolean {
    return this._conn.status() === 'simulated-connected';
  }
}
