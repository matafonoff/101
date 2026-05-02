import { signal, type WritableSignal } from '@angular/core';

import { LocalGameApi } from '../api/local-game.api';
import type {
  BotDifficulty,
  CardModel,
  CreateLocalGameRequest,
  LocalGameViewModel,
  PlayerViewModel,
  Suit,
  TurnStatusModel,
} from '../models';

/** Tiny stub of `LocalGameApi` for component tests that don't need a real store. */
export class StubLocalGameApi extends LocalGameApi {
  public override createLocalGame(_request: CreateLocalGameRequest): Promise<LocalGameViewModel> {
    return Promise.resolve(makeView());
  }
  public override playCard(_cardId: string, _declaredSuit: Suit | null): Promise<LocalGameViewModel> {
    return Promise.resolve(makeView());
  }
  public override drawCard(): Promise<LocalGameViewModel> {
    return Promise.resolve(makeView());
  }
  public override endTurn(): Promise<LocalGameViewModel> {
    return Promise.resolve(makeView());
  }
  public override startNextRound(): Promise<LocalGameViewModel> {
    return Promise.resolve(makeView());
  }
  public override keepActive(): Promise<LocalGameViewModel> {
    return Promise.resolve(makeView());
  }
  public override waitForOthers(): Promise<LocalGameViewModel> {
    return Promise.resolve(makeView());
  }
}

export interface FakeStoreSignals {
  readonly game: WritableSignal<LocalGameViewModel | null>;
  readonly isLoading: WritableSignal<boolean>;
  readonly error: WritableSignal<string | null>;
}

/**
 * A fake store that exposes the same surface the components rely on without
 * depending on the real implementation. Components only inject
 * `LocalGameStore`, so we provide an instance of this class under that
 * token in the test bed.
 */
export class FakeLocalGameStore {
  public readonly game = signal<LocalGameViewModel | null>(null);
  public readonly isLoading = signal<boolean>(false);
  public readonly error = signal<string | null>(null);
  public readonly turnStatus = signal<TurnStatusModel | null>(null);
  public readonly othersThinking = signal<boolean>(false);

  public readonly currentPlayer = (): PlayerViewModel | null => {
    const view = this.game();
    if (view === null) {
      return null;
    }
    return view.players.find((p) => p.id === view.currentPlayerId) ?? null;
  };

  public readonly isYourTurn = (): boolean => {
    const view = this.game();
    return view !== null && view.currentPlayerId === view.yourPlayerId;
  };

  public readonly mustCoverEight = (): boolean => this.game()?.phase === 'mustCoverOwnEight';
  public readonly canStartNextRound = (): boolean => this.game()?.phase === 'roundFinished';
  public readonly canConfirmNextRound = (): boolean => {
    const view = this.game();
    if (view === null || view.phase !== 'roundFinished') {
      return false;
    }
    const you = view.players.find((p) => p.id === view.yourPlayerId);
    return (
      you !== undefined && you.status === 'active' && !you.readyForNextRound
    );
  };
  public readonly canStartNewGame = (): boolean => this.game()?.phase === 'gameFinished';

  public readonly isHumanEliminated = (): boolean => {
    const view = this.game();
    if (view === null) {
      return false;
    }
    const you = view.players.find((p) => p.id === view.yourPlayerId);
    return you?.status === 'eliminated';
  };
  public readonly roundWinner = (): PlayerViewModel | null =>
    this.#findPlayerById(this.game()?.roundWinnerId ?? null);
  public readonly gameWinner = (): PlayerViewModel | null =>
    this.#findPlayerById(this.game()?.gameWinnerId ?? null);
  public readonly direction = (): 'clockwise' | 'counterClockwise' | null => {
    const events = this.game()?.lastEvents ?? [];
    for (let i = events.length - 1; i >= 0; i -= 1) {
      const ev = events[i];
      if (ev.type === 'directionChanged') {
        return ev.newDirection;
      }
    }
    return null;
  };

  public createCalls: { count: number; last?: readonly BotDifficulty[] } = { count: 0 };
  public playCalls: { count: number; last?: { card: CardModel; suit?: Suit } } = { count: 0 };
  public drawCount = 0;
  public endCount = 0;
  public nextRoundCount = 0;
  public resetCount = 0;
  public dismissErrorCount = 0;
  public keepActiveCount = 0;

  public createGame(difficulties: readonly BotDifficulty[]): Promise<void> {
    this.createCalls = { count: this.createCalls.count + 1, last: difficulties };
    return Promise.resolve();
  }
  public playCard(card: CardModel, suit?: Suit): Promise<void> {
    this.playCalls = { count: this.playCalls.count + 1, last: { card, suit } };
    return Promise.resolve();
  }
  public drawCard(): Promise<void> {
    this.drawCount += 1;
    return Promise.resolve();
  }
  public endTurn(): Promise<void> {
    this.endCount += 1;
    return Promise.resolve();
  }
  public startNextRound(): Promise<void> {
    this.nextRoundCount += 1;
    return Promise.resolve();
  }
  public reset(): void {
    this.resetCount += 1;
    this.game.set(null);
    this.error.set(null);
    this.turnStatus.set(null);
  }
  public dismissError(): void {
    this.dismissErrorCount += 1;
    this.error.set(null);
  }
  public keepActive(): Promise<void> {
    this.keepActiveCount += 1;
    return Promise.resolve();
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
}

const human = 'human-1';
const bot = 'bot-1';

export const card = (
  id: string,
  suit: Suit = 'hearts',
  rank: CardModel['rank'] = 'six',
): CardModel => {
  return { id, suit, rank };
};

export const makeView = (overrides: Partial<LocalGameViewModel> = {}): LocalGameViewModel => {
  const top = card('top', 'spades', 'queen');
  return {
    players: [
      {
        id: human,
        displayName: 'You',
        kind: 'human',
        status: 'active',
        cardsCount: 4,
        totalScore: 0,
        botDifficulty: null,
        avatarUrl: null,
        readyForNextRound: false,
      },
      {
        id: bot,
        displayName: 'Bot 1',
        kind: 'bot',
        status: 'active',
        cardsCount: 4,
        totalScore: 0,
        botDifficulty: 'intermediate',
        avatarUrl: null,
        readyForNextRound: false,
      },
    ],
    currentPlayerId: human,
    yourPlayerId: human,
    topDiscard: top,
    discardStack: [top],
    declaredSuit: null,
    phase: 'normal',
    yourHand: [card('h1', 'hearts', 'six'), card('h2', 'spades', 'queen')],
    canEndTurn: false,
    canDraw: true,
    roundNumber: 1,
    lastEvents: [],
    roundWinnerId: null,
    gameWinnerId: null,
    revealedHandsAtRoundEnd: null,
    ...overrides,
  };
};

export const HUMAN_ID = human;
export const BOT_ID = bot;
