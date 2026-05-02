import { computed, inject, signal } from '@angular/core';

import type { LocalGameViewModel } from '../../game/models';
import { OnlineApi } from '../api/online.api';
import { RoomStatus, type OnlineRoomSnapshot } from '../models';

/**
 * Manages online game state.
 * State comes from server snapshots pushed via room events (pub/sub)
 * or returned from game command responses.
 */
export class OnlineGameStore {
  readonly #api = inject(OnlineApi);

  public readonly roomSnapshot = signal<OnlineRoomSnapshot | null>(null);
  public readonly isLoading = signal<boolean>(false);
  public readonly error = signal<string | null>(null);

  /** Live game view built from server-pushed GameEventBatch (same shape as local game). */
  public readonly game = signal<LocalGameViewModel | null>(null);

  public readonly isInGame = computed(() => {
    return this.roomSnapshot()?.status === RoomStatus.InGame;
  });

  public applySnapshot(snapshot: OnlineRoomSnapshot): void {
    this.roomSnapshot.set(snapshot);
    // Clear game view when leaving InGame state.
    if (snapshot.status !== RoomStatus.InGame) {
      this.game.set(null);
    }
  }

  /**
   * Subscribe to online game view updates pushed from Tauri.
   * Returns the unlisten function; call it to unsubscribe.
   */
  public subscribeGameView(): () => void {
    return this.#api.subscribeOnlineGameView((raw) => {
      // #region agent log
      fetch('http://127.0.0.1:7421/ingest/4189b190-9d3b-4cfe-9547-3d6f1fa680dc',{method:'POST',headers:{'Content-Type':'application/json','X-Debug-Session-Id':'c318cc'},body:JSON.stringify({sessionId:'c318cc',location:'online-game.store.ts:subscribeGameView',message:'online-game-events received',data:{hasRaw:!!raw,phase:(raw as any)?.phase,yourHandLen:(raw as any)?.yourHand?.length,handSize:(raw as any)?.players?.[0]?.handSize,cardsCount:(raw as any)?.players?.[0]?.cardsCount},timestamp:Date.now(),hypothesisId:'D',runId:'post-fix'})}).catch(()=>{});
      // #endregion
      if (raw) {
        // The Rust DTO uses handSize; Angular LocalGameViewModel expects cardsCount.
        const wire = raw as any;
        const view: LocalGameViewModel = {
          ...wire,
          players: (wire.players ?? []).map((p: any) => ({ ...p, cardsCount: p.handSize })),
        };
        this.game.set(view);
      }
    });
  }

  public reset(): void {
    this.roomSnapshot.set(null);
    this.game.set(null);
    this.error.set(null);
  }

  public async playCard(cardId: string, declaredSuit?: string): Promise<void> {
    await this.#run(() => this.#api.playCard(cardId, declaredSuit));
  }

  public async drawCard(): Promise<void> {
    await this.#run(() => this.#api.drawCard());
  }

  public async endTurn(): Promise<void> {
    await this.#run(() => this.#api.endTurn());
  }

  public dismissError(): void {
    this.error.set(null);
  }

  async #run(operation: () => Promise<void>): Promise<void> {
    if (this.isLoading()) return;
    this.isLoading.set(true);
    this.error.set(null);
    try {
      await operation();
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }
}
