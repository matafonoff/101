import { computed, DestroyRef, inject, NgZone, signal } from '@angular/core';

import { LocalGameApi } from '../api/local-game.api';
import type {
  BotDifficulty,
  CardModel,
  LocalGameViewModel,
  PlayerViewModel,
  StakeTier,
  Suit,
} from '../models';

const DEFAULT_HUMAN_NAME = 'You';

/**
 * Optional overrides for `LocalGameStore.createGame`. Lets the eventual
 * settings UI plumb through stake tiers / explicit per-bot difficulties
 * without changing the simple `store.createGame(3)` call site.
 */
export interface CreateGameOptions {
  readonly humanPlayerName?: string;
  readonly botDifficulties?: readonly BotDifficulty[];
  readonly stakeTier?: StakeTier;
}

/**
 * Single source of truth for the current local game on the Angular side.
 * Components consume the exposed signals (`game`, `currentPlayer`,
 * `isYourTurn`, `mustCoverEight`, `canStartNextRound`, `isLoading`,
 * `error`) and call the action methods. Every action goes through `run()`
 * so loading and error state stay consistent.
 */
export class LocalGameStore {
  readonly #api = inject(LocalGameApi);
  readonly #destroyRef = inject(DestroyRef);
  readonly #zone = inject(NgZone);

  public readonly game = signal<LocalGameViewModel | null>(null);
  public readonly isLoading = signal<boolean>(false);
  public readonly error = signal<string | null>(null);

  public readonly currentPlayer = computed<PlayerViewModel | null>(() => {
    const view = this.game();
    if (view === null) {
      return null;
    }
    return view.players.find((p) => p.id === view.currentPlayerId) ?? null;
  });

  public readonly isYourTurn = computed<boolean>(() => {
    const view = this.game();
    return view !== null && view.currentPlayerId === view.yourPlayerId;
  });

  public readonly mustCoverEight = computed<boolean>(() => {
    return this.game()?.phase === 'mustCoverOwnEight';
  });

  public readonly canStartNextRound = computed<boolean>(() => {
    return this.game()?.phase === 'roundFinished';
  });

  public readonly canStartNewGame = computed<boolean>(() => {
    return this.game()?.phase === 'gameFinished';
  });

  /**
   * Player who just won the round (or `null` if the current snapshot is
   * not in `roundFinished`). Resolved against the current seat list so
   * the UI can show the display name without a second lookup.
   */
  public readonly roundWinner = computed<PlayerViewModel | null>(() => {
    return this.#findPlayerById(this.game()?.roundWinnerId ?? null);
  });

  /**
   * Player who just won the game (only set when `phase === 'gameFinished'`).
   */
  public readonly gameWinner = computed<PlayerViewModel | null>(() => {
    return this.#findPlayerById(this.game()?.gameWinnerId ?? null);
  });

  /**
   * Direction is not exposed on the snapshot, but the engine emits a
   * `directionChanged` event whenever it flips. We surface the latest one
   * we have observed by scanning the `lastEvents` from the most recent
   * command from newest to oldest.
   *
   * Returns `null` until the first direction event is observed (the engine
   * does emit one at round start in the events feed when applicable).
   */
  public readonly direction = computed<'clockwise' | 'counterClockwise' | null>(() => {
    const events = this.game()?.lastEvents ?? [];
    for (let i = events.length - 1; i >= 0; i -= 1) {
      const ev = events[i];
      if (ev.type === 'directionChanged') {
        return ev.newDirection;
      }
    }
    return null;
  });

  constructor() {
    const unlisten = this.#api.subscribeGameProgress((view) => {
      this.#zone.run(() => {
        this.game.set(view);
      });
    });
    this.#destroyRef.onDestroy(() => {
      unlisten();
    });
  }

  public reset(): void {
    this.game.set(null);
    this.error.set(null);
  }

  /**
   * Clear the current error message without touching the game state.
   * UI uses this from the dismiss control on the error banner.
   */
  public dismissError(): void {
    this.error.set(null);
  }

  public async createGame(botCount: number, options?: CreateGameOptions): Promise<void> {
    await this.#run(() => {
      return this.#api.createLocalGame({
        humanPlayerName: options?.humanPlayerName ?? DEFAULT_HUMAN_NAME,
        botCount,
        botDifficulties: options?.botDifficulties,
        stakeTier: options?.stakeTier,
      });
    });
  }

  public async playCard(card: CardModel, declaredSuit?: Suit): Promise<void> {
    await this.#run(() => this.#api.playCard(card.id, declaredSuit ?? null));
  }

  public async drawCard(): Promise<void> {
    await this.#run(() => this.#api.drawCard());
  }

  public async endTurn(): Promise<void> {
    await this.#run(() => this.#api.endTurn());
  }

  public async startNextRound(): Promise<void> {
    await this.#run(() => this.#api.startNextRound());
  }

  #findPlayerById(id: string | null): PlayerViewModel | null {
    if (id === null) {
      return null;
    }
    const view = this.game();
    if (view === null) {
      return null;
    }
    return view.players.find((p) => p.id === id) ?? null;
  }

  /**
   * Single-flight gate around every Tauri round-trip. If a command is
   * already running we drop the new one rather than queueing it: the UI
   * already disables actions while loading, so the only callers that hit
   * this path are double-clicks / racing event handlers, and serialising
   * them would just delay the UX without changing the outcome.
   */
  async #run(operation: () => Promise<LocalGameViewModel>): Promise<void> {
    if (this.isLoading()) {
      return;
    }
    this.error.set(null);
    this.isLoading.set(true);
    try {
      const view = await operation();
      this.game.set(view);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }
}
