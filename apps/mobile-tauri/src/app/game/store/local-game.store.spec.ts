import { TestBed } from '@angular/core/testing';

import { LocalGameApi } from '../api/local-game.api';
import type {
  CardModel,
  CreateLocalGameRequest,
  LocalGameViewModel,
  Suit,
} from '../models';

import { LocalGameStore } from './local-game.store';

const human = 'human-1';
const bot = 'bot-1';

const card = (id: string, suit: Suit = 'hearts'): CardModel => {
  return { id, suit, rank: 'six' };
};

const baseView = (overrides: Partial<LocalGameViewModel> = {}): LocalGameViewModel => {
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
      },
      {
        id: bot,
        displayName: 'Bot 1',
        kind: 'bot',
        status: 'active',
        cardsCount: 4,
        totalScore: 0,
        botDifficulty: 'intermediate',
      },
    ],
    currentPlayerId: human,
    yourPlayerId: human,
    topDiscard: card('top'),
    declaredSuit: null,
    phase: 'normal',
    yourHand: [card('h1'), card('h2', 'spades')],
    canEndTurn: false,
    roundNumber: 1,
    lastEvents: [],
    roundWinnerId: null,
    gameWinnerId: null,
    ...overrides,
  };
};

class FakeLocalGameApi extends LocalGameApi {
  public lastCreate: CreateLocalGameRequest | null = null;
  public lastPlay: { cardId: string; declaredSuit: Suit | null } | null = null;
  public drawCount = 0;
  public endCount = 0;
  public nextRoundCount = 0;
  public nextResult: LocalGameViewModel | Error = baseView();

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

  #yield(): LocalGameViewModel {
    if (this.nextResult instanceof Error) {
      throw this.nextResult;
    }
    return this.nextResult;
  }
}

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

  it('createGame forwards botCount and stores the view', async () => {
    const { store, api } = setup();
    api.nextResult = baseView();

    await store.createGame(3);

    expect(api.lastCreate).toEqual({
      humanPlayerName: 'You',
      botCount: 3,
      botDifficulties: undefined,
      stakeTier: undefined,
    });
    expect(store.game()).not.toBeNull();
    expect(store.currentPlayer()?.id).toBe(human);
    expect(store.isYourTurn()).toBe(true);
  });

  it('passes optional difficulties and stake to the API', async () => {
    const { store, api } = setup();
    await store.createGame(2, {
      humanPlayerName: 'Alice',
      botDifficulties: ['pro', 'intermediate'],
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
    await store.createGame(2);
    expect(store.game()).toBeNull();
    expect(store.error()).toBe('boom');
    expect(store.isLoading()).toBe(false);
  });

  it('mustCoverEight reflects phase', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'mustCoverOwnEight' });
    await store.createGame(2);
    expect(store.mustCoverEight()).toBe(true);
  });

  it('canStartNextRound when round is finished, canStartNewGame on game finish', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'roundFinished', roundWinnerId: bot });
    await store.createGame(2);
    expect(store.canStartNextRound()).toBe(true);
    expect(store.canStartNewGame()).toBe(false);

    api.nextResult = baseView({ phase: 'gameFinished', gameWinnerId: bot });
    await store.createGame(2);
    expect(store.canStartNewGame()).toBe(true);
  });

  it('roundWinner resolves the player that just won the round', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'roundFinished', roundWinnerId: bot });
    await store.createGame(2);
    expect(store.roundWinner()?.id).toBe(bot);
    expect(store.roundWinner()?.displayName).toBe('Bot 1');
    expect(store.gameWinner()).toBeNull();
  });

  it('gameWinner resolves the player that just won the game', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'gameFinished', gameWinnerId: human });
    await store.createGame(2);
    expect(store.gameWinner()?.id).toBe(human);
    expect(store.gameWinner()?.displayName).toBe('You');
    expect(store.roundWinner()).toBeNull();
  });

  it('roundWinner and gameWinner are null while a round is in progress', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'normal' });
    await store.createGame(2);
    expect(store.roundWinner()).toBeNull();
    expect(store.gameWinner()).toBeNull();
  });

  it('roundWinner returns null when the id is unknown to the seat list', async () => {
    const { store, api } = setup();
    api.nextResult = baseView({ phase: 'roundFinished', roundWinnerId: 'ghost' });
    await store.createGame(2);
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
    await store.createGame(2);
    expect(store.direction()).toBe('counterClockwise');
  });

  it('reset clears game and error', async () => {
    const { store, api } = setup();
    api.nextResult = new Error('boom');
    await store.createGame(2);
    expect(store.error()).toBe('boom');

    store.reset();
    expect(store.game()).toBeNull();
    expect(store.error()).toBeNull();
  });

  it('dismissError clears the error message but keeps the game', async () => {
    const { store, api } = setup();
    api.nextResult = baseView();
    await store.createGame(2);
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

    const inflight = store.createGame(2);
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
