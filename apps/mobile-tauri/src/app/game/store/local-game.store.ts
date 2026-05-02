import { computed, DestroyRef, inject, signal } from '@angular/core';

import { LocalGameApi } from '../api/local-game.api';
import type {
  BotDifficulty,
  CardModel,
  LocalGameViewModel,
  PlayerViewModel,
  StakeTier,
  Suit,
  TurnStatusModel,
} from '../models';

const DEFAULT_HUMAN_NAME = 'You';

/**
 * Optional overrides for `LocalGameStore.createGame`.
 */
export interface CreateGameOptions {
  readonly humanPlayerName?: string;
  readonly stakeTier?: StakeTier;
}

/**
 * Single source of truth for the current local game on the Angular side.
 * Components consume the exposed signals and call the action methods.
 * Every action goes through `#run()` so loading and error state stay
 * consistent. NgZone is not used — the app runs in zoneless mode and
 * Angular signals schedule change detection automatically.
 */
export class LocalGameStore {
  readonly #api = inject(LocalGameApi);
  readonly #destroyRef = inject(DestroyRef);

  public readonly game = signal<LocalGameViewModel | null>(null);
  public readonly isLoading = signal<boolean>(false);
  public readonly error = signal<string | null>(null);
  /** AFK / turn timer from Tauri (~500ms); null until first payload. */
  public readonly turnStatus = signal<TurnStatusModel | null>(null);
  /** True while `waitForOthers` is running (other players are taking their turns). */
  public readonly othersThinking = signal<boolean>(false);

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

  /** Human may press Ready (between-round acknowledgement). */
  public readonly canConfirmNextRound = computed<boolean>(() => {
    const view = this.game();
    if (view === null || view.phase !== 'roundFinished') {
      return false;
    }
    const you = view.players.find((p) => p.id === view.yourPlayerId);
    return (
      you !== undefined &&
      you.status === 'active' &&
      !you.readyForNextRound
    );
  });

  /** True when the local human seat is eliminated (AFK kick or score); bots should finish without your input. */
  public readonly isHumanEliminated = computed<boolean>(() => {
    const view = this.game();
    if (view === null) {
      return false;
    }
    const you = view.players.find((p) => p.id === view.yourPlayerId);
    return you?.status === 'eliminated';
  });

  public readonly canStartNewGame = computed<boolean>(() => {
    return this.game()?.phase === 'gameFinished';
  });

  public readonly roundWinner = computed<PlayerViewModel | null>(() => {
    return this.#findPlayerById(this.game()?.roundWinnerId ?? null);
  });

  public readonly gameWinner = computed<PlayerViewModel | null>(() => {
    return this.#findPlayerById(this.game()?.gameWinnerId ?? null);
  });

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
    const unlistenAction = this.#api.subscribePlayerAction((view) => {
      this.game.set(view);
      const latest = this.game();
      if (latest === null) {
        return;
      }
      // If the server pushed a state where it is no longer our turn (e.g. after
      // an AFK kick moved the turn to a bot), drive the bot loop automatically.
      if (
        latest.currentPlayerId !== latest.yourPlayerId &&
        latest.phase !== 'roundFinished' &&
        latest.phase !== 'gameFinished' &&
        !this.othersThinking()
      ) {
        void this.#runWaitForOthers();
      }
    });
    const unlistenTurn = this.#api.subscribeTurnStatus((status) => {
      this.turnStatus.set(status);
    });
    this.#destroyRef.onDestroy(() => {
      unlistenAction();
      unlistenTurn();
    });
  }

  public reset(): void {
    this.game.set(null);
    this.error.set(null);
    this.turnStatus.set(null);
  }

  public dismissError(): void {
    this.error.set(null);
  }

  /**
   * Start a new game with explicit per-seat bot difficulties.
   * `difficulties.length` determines `botCount`.
   */
  public async createGame(
    difficulties: readonly BotDifficulty[],
    options?: CreateGameOptions,
  ): Promise<void> {
    await this.#run(() => {
      return this.#api.createLocalGame({
        humanPlayerName: options?.humanPlayerName ?? DEFAULT_HUMAN_NAME,
        botCount: difficulties.length,
        botDifficulties: difficulties,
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

  /** Extends your turn by 30s after the warning; does not use the loading gate. */
  public async keepActive(): Promise<void> {
    try {
      const view = await this.#api.keepActive();
      this.game.set(view);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    }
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
   * Drive all non-human players (via `wait_for_others`) if it is not currently
   * the human's turn. Sets `othersThinking` for the duration so the UI can
   * show a loading indicator.
   */
  async #runWaitForOthers(): Promise<void> {
    const view = this.game();
    if (view === null) {
      return;
    }
    if (
      view.currentPlayerId === view.yourPlayerId ||
      view.phase === 'roundFinished' ||
      view.phase === 'gameFinished'
    ) {
      return;
    }
    this.othersThinking.set(true);
    try {
      const finalView = await this.#api.waitForOthers();
      this.game.set(finalView);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.othersThinking.set(false);
    }
  }

  /**
   * Single-flight gate around every Tauri round-trip. After a successful
   * command, automatically triggers `#runWaitForOthers` if other players
   * need to act.
   */
  async #run(operation: () => Promise<LocalGameViewModel>): Promise<void> {
    if (this.isLoading()) {
      return;
    }
    this.error.set(null);
    this.isLoading.set(true);
    let succeeded = false;
    let view: LocalGameViewModel | null = null;
    try {
      view = await operation();
      this.game.set(view);
      succeeded = true;
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
    if (succeeded && view !== null) {
      void this.#runWaitForOthers();
    }
  }
}
