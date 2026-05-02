import { TestBed } from '@angular/core/testing';

import { LocalGameApi } from '../api/local-game.api';
import type {
  BotDifficulty,
  CardModel,
  CreateLocalGameRequest,
  LocalGameViewModel,
  Suit,
  TurnStatusModel,
} from '../models';

import { LocalGameStore } from './local-game.store';

const human = 'human-1';
const bot = 'bot-1';

const card = (id: string, suit: Suit = 'hearts'): CardModel => {
  return { id, suit, rank: 'six' };
};

const baseView = (overrides: Partial<LocalGameViewModel> = {}): LocalGameViewModel => {
  const top = card('top');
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
    yourHand: [card('h1'), card('h2', 'spades')],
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

/** Noop unsubscribe returned by stub event subscriptions. */
const noop = () => {};

class FakeLocalGameApi extends LocalGameApi {
  public lastCreate: CreateLocalGameRequest | null = null;
  public lastPlay: { cardId: string; declaredSuit: Suit | null } | null = null;
  public drawCount = 0;
  public endCount = 0;
  public nextRoundCount = 0;
  public waitForOthersCount = 0;
  public keepActiveCount = 0;
  public nextResult: LocalGameViewModel | Error = baseView();

  private playerActionCb: ((view: LocalGameViewModel) => void) | null = null;

  public override subscribePlayerAction(cb: (view: LocalGameViewModel) => void): () => void {
    this.playerActionCb = cb;
    return noop;
  }

  /** Simulate a Tauri push (`game101-local-game-player-action`). */
  public emitPlayerAction(view: LocalGameViewModel): void {
    this.playerActionCb?.(view);
  }

  public override subscribeTurnStatus(_cb: (status: TurnStatusModel) => void): () => void {
    return noop;
  }

  public override async createLocalGame(
    request: CreateLocalGameRequest,
  ): Promise<LocalGameViewModel> {
    this.lastCreate = request;
    return this.#yield();
  }

  public override async playCard(
    cardId: string,
    declaredSuit: Suit | null,
  ): Promise<LocalGameViewModel> {
    this.lastPlay = { cardId, declaredSuit };
    return this.#yield();
  }

  public override async drawCard(): Promise<LocalGameViewModel> {
    this.drawCount += 1;
    return this.#yield();
  }

  public override async endTurn(): Promise<LocalGameViewModel> {
    this.endCount += 1;
    return this.#yield();
  }

  public override async startNextRound(): Promise<LocalGameViewModel> {
    this.nextRoundCount += 1;
    return this.#yield();
  }

  public override async keepActive(): Promise<LocalGameViewModel> {
    this.keepActiveCount += 1;
    return this.#yield();
  }

  public override async waitForOthers(): Promise<LocalGameViewModel> {
    this.waitForOthersCount += 1;
    return this.#yield();
  }

  #yield(): LocalGameViewModel {
    if (this.nextResult instanceof Error) {
      throw this.nextResult;
    }
    return this.nextResult;
  }
}

const TWO_BOTS: readonly BotDifficulty[] = ['intermediate', 'intermediate'];

const setup = (): { store: LocalGameStore; api: FakeLocalGameApi } => {
  const api = new FakeLocalGameApi();
  TestBed.configureTestingModule({
    providers: [LocalGameStore, { provide: LocalGameApi, useValue: api }],
  });
  return { store: TestBed.inject(LocalGameStore), api };
};

describe('LocalGameStore', () => {
  it('starts empty', () => {
    const { store } = setup();
    expect(store.game()).toBeNull();
    expect(store.isLoading()).toBe(false);
    expect(store.error()).toBeNull();
    expect(store.currentPlayer()).toBeNull();
    expect(store.isYourTurn()).toBe(false);
  });

  it('createGame forwards difficulties and botCount to the API', async () => {
    const { store, api } = setup();
    api.nextResult = baseView();
    const diffs: readonly BotDifficulty[] = ['pro', 'intermediate', 'dummy'];
    await store.createGame(diffs);

    expect(api.lastCreate).toEqual({
      humanPlayerName: 'You',
      botCount: 3,
      botDifficulties: diffs,
      stakeTier: undefined,
    });
    expect(store.game()).not.toBeNull();
    expect(store.currentPlayer()?.id).toBe(human);
    expect(store.isYourTurn()).toBe(true);
  });

  it('passes optional humanPlayerName and stake to the API', async () => {
    const { store, api } = setup();
    await store.createGame(['pro', 'intermediate'], {
      humanPlayerName: 'Alice',
      stakeTier: 'high',
    });

    expect(api.lastCreate).toEqual({
      humanPlayerName: 'Alice',
      botCount: 2,
      botDifficulties: ['pro', 'intermediate'],
      stakeTier: 'high',
    });
  });

  it('playCard forwards id and declared suit', async () => {
    const { store, api } = setup();
    await store.playCard(card('xyz'), 'spades');
    expect(api.lastPlay).toEqual({ cardId: 'xyz', declaredSuit: 'spades' });
  });

  it('playCard without suit sends null declaredSuit', async () => {
    const { store, api } = setup();
    await store.playCard(card('xyz'));
    expect(api.lastPlay).toEqual({ cardId: 'xyz', declaredSuit: null });
  });

  it('drawCard / endTurn / startNextRound forward through the API', async () => {
    const { store, api } = setup();
    await store.drawCard();
    await store.endTurn();
    await store.startNextRound();
    expect(api.drawCount).toBe(1);
    expect(api.endCount).toBe(1);
    expect(api.nextRoundCount).toBe(1);
  });

  it('captures errors thrown by the API', async () => {
    const { store, api } = setup();
    api.nextResult = new Error('boom');
    await store.createGame(TWO_BOTS);
    expect(store.game()).toBeNull();
    expect(store.error()).toBe('boom');
    expect(store.isLoading()).toBe(false);
  });

  it('mustCoverEight reflects phase', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'mustCoverOwnEight' });
    await store.createGame(TWO_BOTS);
    expect(store.mustCoverEight()).toBe(true);
  });

  it('isHumanEliminated is true when your seat is eliminated', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({
      phase: 'roundFinished',
      roundWinnerId: bot,
      players: [
        {
          id: human,
          displayName: 'You',
          kind: 'human',
          status: 'eliminated',
          cardsCount: 0,
          totalScore: 101,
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
    });
    await store.createGame(TWO_BOTS);
    expect(store.isHumanEliminated()).toBe(true);
    expect(store.canConfirmNextRound()).toBe(false);
  });

  it('canStartNextRound when round is finished, canStartNewGame on game finish', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'roundFinished', roundWinnerId: bot });
    await store.createGame(TWO_BOTS);
    expect(store.canStartNextRound()).toBe(true);
    expect(store.canStartNewGame()).toBe(false);

    api.nextResult = baseView({ phase: 'gameFinished', gameWinnerId: bot });
    await store.createGame(TWO_BOTS);
    expect(store.canStartNewGame()).toBe(true);
  });

  it('roundWinner resolves the player that just won the round', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'roundFinished', roundWinnerId: bot });
    await store.createGame(TWO_BOTS);
    expect(store.roundWinner()?.id).toBe(bot);
    expect(store.roundWinner()?.displayName).toBe('Bot 1');
    expect(store.gameWinner()).toBeNull();
  });

  it('gameWinner resolves the player that just won the game', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'gameFinished', gameWinnerId: human });
    await store.createGame(TWO_BOTS);
    expect(store.gameWinner()?.id).toBe(human);
    expect(store.gameWinner()?.displayName).toBe('You');
    expect(store.roundWinner()).toBeNull();
  });

  it('roundWinner and gameWinner are null while a round is in progress', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'normal' });
    await store.createGame(TWO_BOTS);
    expect(store.roundWinner()).toBeNull();
    expect(store.gameWinner()).toBeNull();
  });

  it('roundWinner returns null when the id is unknown to the seat list', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'roundFinished', roundWinnerId: 'ghost' });
    await store.createGame(TWO_BOTS);
    expect(store.roundWinner()).toBeNull();
  });

  it('direction reads the latest directionChanged in lastEvents', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({
      lastEvents: [
        { type: 'directionChanged', newDirection: 'clockwise' },
        { type: 'turnChanged', nextPlayerId: bot },
        { type: 'directionChanged', newDirection: 'counterClockwise' },
      ],
    });
    await store.createGame(TWO_BOTS);
    expect(store.direction()).toBe('counterClockwise');
  });

  it('reset clears game and error', async () => {
    const { store, api } = setup();
    api.nextResult = new Error('boom');
    await store.createGame(TWO_BOTS);
    expect(store.error()).toBe('boom');

    store.reset();
    expect(store.game()).toBeNull();
    expect(store.error()).toBeNull();
  });

  it('dismissError clears the error message but keeps the game', async () => {
    const { store, api } = setup();
    api.nextResult = baseView();
    await store.createGame(TWO_BOTS);
    api.nextResult = new Error('nope');
    await store.drawCard();
    expect(store.error()).toBe('nope');
    expect(store.game()).not.toBeNull();

    store.dismissError();
    expect(store.error()).toBeNull();
    expect(store.game()).not.toBeNull();
  });

  it('skips overlapping commands while a previous one is still loading', async () => {
    const api = new FakeLocalGameApi();
    TestBed.configureTestingModule({
      providers: [LocalGameStore, { provide: LocalGameApi, useValue: api }],
    });
    const store = TestBed.inject(LocalGameStore);

    let resolveFirst: ((view: LocalGameViewModel) => void) | null = null;
    const slow = new Promise<LocalGameViewModel>((resolve) => {
      resolveFirst = resolve;
    });
    api.createLocalGame = (request) => {
      api.lastCreate = request;
      return slow;
    };

    const inflight = store.createGame(TWO_BOTS);
    expect(store.isLoading()).toBe(true);

    api.nextResult = baseView({ phase: 'normal' });
    await store.drawCard();
    expect(api.drawCount).toBe(0);

    resolveFirst!(baseView());
    await inflight;
    expect(store.isLoading()).toBe(false);
    expect(store.game()).not.toBeNull();
  });
});
