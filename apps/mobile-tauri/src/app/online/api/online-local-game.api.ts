import { effect, inject, untracked } from '@angular/core';

import type { CreateLocalGameRequest, LocalGameViewModel, Suit } from '../../game/models';
import { LocalGameApi } from '../../game/api/local-game.api';
import { OnlineGameStore } from '../store/online-game.store';
import { OnlineApi } from './online.api';

/**
 * Bridges `LocalGameApi` to the online game backend.
 *
 * Provided at the room-panel level so that `LocalGameStore` (and all child
 * game components) work against the online backend transparently:
 * - Game commands are forwarded to `OnlineApi`.
 * - `subscribePlayerAction` wires `OnlineGameStore.game` updates into
 *   `LocalGameStore.game`, so the game board reacts to server pushes.
 */
export class OnlineLocalGameApi extends LocalGameApi {
  readonly #api = inject(OnlineApi);
  readonly #onlineGame = inject(OnlineGameStore);

  // ── Read helpers ─────────────────────────────────────────────────────────

  #snapshot(): LocalGameViewModel {
    const v = this.#onlineGame.game();
    if (!v) throw new Error('online.noGameState');
    return v;
  }

  // ── LocalGameApi contract ────────────────────────────────────────────────

  override async createLocalGame(_request: CreateLocalGameRequest): Promise<LocalGameViewModel> {
    // Game starts from the server; this is never called in the online flow.
    throw new Error('online.createLocalGame.notSupported');
  }

  override async playCard(cardId: string, declaredSuit: Suit | null): Promise<LocalGameViewModel> {
    await this.#api.playCard(cardId, declaredSuit ?? undefined);
    return this.#snapshot();
  }

  override async drawCard(): Promise<LocalGameViewModel> {
    await this.#api.drawCard();
    return this.#snapshot();
  }

  override async endTurn(): Promise<LocalGameViewModel> {
    await this.#api.endTurn();
    return this.#snapshot();
  }

  override async startNextRound(): Promise<LocalGameViewModel> {
    // Tell the server this player is ready for the next round.
    // Returns an optimistically-updated snapshot that marks the current player as ready,
    // hiding the button immediately while waiting for all other players to confirm.
    // #region agent log
    fetch('http://127.0.0.1:7421/ingest/4189b190-9d3b-4cfe-9547-3d6f1fa680dc',{method:'POST',headers:{'Content-Type':'application/json','X-Debug-Session-Id':'c318cc'},body:JSON.stringify({sessionId:'c318cc',location:'online-local-game.api.ts:startNextRound',message:'confirmNextRound called',data:{phase:(this.#onlineGame.game() as any)?.phase,yourId:(this.#onlineGame.game() as any)?.yourPlayerId},timestamp:Date.now(),hypothesisId:'RND',runId:'fix'})}).catch(()=>{});
    // #endregion
    await this.#api.confirmNextRound();
    const view = this.#snapshot();
    // Optimistically mark yourself as readyForNextRound so the button disappears.
    const updatedPlayers = view.players.map((p) =>
      p.id === view.yourPlayerId ? { ...p, readyForNextRound: true } : p,
    );
    return { ...view, players: updatedPlayers };
  }

  override async keepActive(): Promise<LocalGameViewModel> {
    return this.#snapshot();
  }

  override async waitForOthers(): Promise<LocalGameViewModel> {
    // Server handles bots; return current snapshot immediately.
    return this.#snapshot();
  }

  /**
   * Wire `OnlineGameStore.game` updates into `LocalGameStore.game`.
   *
   * Uses an Angular effect() to reactively watch OnlineGameStore.game. This
   * avoids any IPC timing races: the effect runs whenever the signal changes,
   * regardless of when LocalGameStore was instantiated relative to when the
   * first game event arrived.
   */
  override subscribePlayerAction(onUpdate: (view: LocalGameViewModel) => void): () => void {
    // #region agent log
    fetch('http://127.0.0.1:7421/ingest/4189b190-9d3b-4cfe-9547-3d6f1fa680dc',{method:'POST',headers:{'Content-Type':'application/json','X-Debug-Session-Id':'c318cc'},body:JSON.stringify({sessionId:'c318cc',location:'online-local-game.api.ts:subscribePlayerAction',message:'subscribePlayerAction called (effect approach)',data:{hasCurrentGame:!!this.#onlineGame.game(),phase:(this.#onlineGame.game() as any)?.phase},timestamp:Date.now(),hypothesisId:'E',runId:'post-fix'})}).catch(()=>{});
    // #endregion

    const ref = effect(() => {
      const game = this.#onlineGame.game();
      if (game) {
        // #region agent log
        fetch('http://127.0.0.1:7421/ingest/4189b190-9d3b-4cfe-9547-3d6f1fa680dc',{method:'POST',headers:{'Content-Type':'application/json','X-Debug-Session-Id':'c318cc'},body:JSON.stringify({sessionId:'c318cc',location:'online-local-game.api.ts:effect',message:'effect fired with game',data:{phase:(game as any)?.phase,yourHandLen:(game as any)?.yourHand?.length},timestamp:Date.now(),hypothesisId:'E',runId:'post-fix'})}).catch(()=>{});
        // #endregion
        untracked(() => onUpdate(game));
      }
    });

    return () => ref.destroy();
  }
}
