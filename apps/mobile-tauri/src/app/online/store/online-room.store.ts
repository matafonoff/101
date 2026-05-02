import { DestroyRef, inject, signal } from '@angular/core';

import { OnlineApi } from '../api/online.api';
import type { CreateRoomRequest, JoinRoomRequest, OnlineRoomListItem, OnlineRoomSnapshot } from '../models';
import { OnlineGameStore } from './online-game.store';

/**
 * Manages the lobby list and the active room snapshot.
 * Room snapshot pushes: Tauri maps zenoh `ServerEnvelope` → JSON, then `online-room-snapshot` events.
 */
export class OnlineRoomStore {
  readonly #api = inject(OnlineApi);
  readonly #destroyRef = inject(DestroyRef);
  readonly #game = inject(OnlineGameStore);

  public readonly publicRooms = signal<readonly OnlineRoomListItem[]>([]);
  public readonly activeRoom = signal<OnlineRoomSnapshot | null>(null);
  public readonly isLoading = signal<boolean>(false);
  public readonly error = signal<string | null>(null);

  public readonly isInRoom = () => this.activeRoom() !== null;

  constructor() {
    const unlisten = this.#api.subscribeRoomSnapshots((snap) => {
      // #region agent log
      const cur = this.activeRoom();
      const curRev = cur?.revision ?? 0;
      const snapRev = snap.revision ?? 0;
      fetch('http://127.0.0.1:7421/ingest/4189b190-9d3b-4cfe-9547-3d6f1fa680dc',{method:'POST',headers:{'Content-Type':'application/json','X-Debug-Session-Id':'c318cc'},body:JSON.stringify({sessionId:'c318cc',location:'online-room.store.ts:push-callback',message:'H2: subscribeRoomSnapshots push fired',data:{snapStatus:snap.status,snapRev,curRev,curRoomId:cur?.roomId,snapRoomId:snap.roomId,curIsNull:cur===null,willSkipRevision:snapRev<curRev,seats:snap.seats.map(s=>({userId:s.userId,isReady:s.isReady}))},timestamp:Date.now(),hypothesisId:'H1,H2'})}).catch(()=>{});
      // #endregion
      if (cur === null) return;
      if (cur.roomId !== snap.roomId) return;
      if (snapRev < curRev) return;
      this.applySnapshot(snap);
    });
    this.#destroyRef.onDestroy(unlisten);
  }

  public async listRooms(options?: { silent?: boolean }): Promise<void> {
    const silent = options?.silent === true;
    if (!silent) {
      this.isLoading.set(true);
    }
    this.error.set(null);
    try {
      const rooms = await this.#api.listPublicRooms();
      this.publicRooms.set(rooms);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      if (!silent) {
        this.isLoading.set(false);
      }
    }
  }

  public async createRoom(request: CreateRoomRequest): Promise<void> {
    if (this.isLoading()) return;
    this.isLoading.set(true);
    this.error.set(null);
    try {
      const snapshot = await this.#api.createRoom(request);
      this.applySnapshot(snapshot);
      await this.listRooms({ silent: true });
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }

  public async joinRoom(request: JoinRoomRequest): Promise<void> {
    if (this.isLoading()) {
      return;
    }
    this.isLoading.set(true);
    this.error.set(null);
    try {
      const snapshot = await this.#api.joinRoom(request);
      this.applySnapshot(snapshot);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }

  public async leaveRoom(): Promise<void> {
    this.error.set(null);
    try {
      await this.#api.leaveRoom();
      this.activeRoom.set(null);
      this.#game.reset();
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
      throw err;
    }
  }

  public applySnapshot(snapshot: OnlineRoomSnapshot): void {
    // #region agent log
    fetch('http://127.0.0.1:7421/ingest/4189b190-9d3b-4cfe-9547-3d6f1fa680dc',{method:'POST',headers:{'Content-Type':'application/json','X-Debug-Session-Id':'c318cc'},body:JSON.stringify({sessionId:'c318cc',location:'online-room.store.ts:applySnapshot',message:'H3: applySnapshot called',data:{status:snapshot.status,revision:snapshot.revision,seats:snapshot.seats.map(s=>({userId:s.userId,isReady:s.isReady}))},timestamp:Date.now(),hypothesisId:'H3'})}).catch(()=>{});
    // #endregion
    this.activeRoom.set(snapshot);
    this.#game.applySnapshot(snapshot);
  }

  public clearActiveRoom(): void {
    this.activeRoom.set(null);
    this.#game.reset();
  }

  public async startRoomGame(): Promise<void> {
    if (this.isLoading()) {
      return;
    }
    this.isLoading.set(true);
    this.error.set(null);
    try {
      const snapshot = await this.#api.startRoomGame();
      this.applySnapshot(snapshot);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }

  public async setReady(): Promise<void> {
    if (this.isLoading()) {
      return;
    }
    this.isLoading.set(true);
    this.error.set(null);
    try {
      const snapshot = await this.#api.setReady();
      this.applySnapshot(snapshot);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }

  public dismissError(): void {
    this.error.set(null);
  }
}
