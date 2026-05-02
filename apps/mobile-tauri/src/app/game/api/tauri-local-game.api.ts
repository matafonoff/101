import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import type {
  BotDifficulty,
  CardModel,
  CreateLocalGameRequest,
  GameEventModel,
  GamePhase,
  LocalGameViewModel,
  PlayerKind,
  PlayerStatus,
  PlayerViewModel,
  Rank,
  StakeTier,
  Suit,
  TurnStatusLevel,
  TurnStatusModel,
} from '../models';

import { LocalGameApi } from './local-game.api';

// ---------------------------------------------------------------------------
// Wire-format types — match the Rust DTOs returned over Tauri verbatim. Kept
// file-private so the rest of the app never touches them.
// ---------------------------------------------------------------------------

interface CardWire {
  readonly id: string;
  readonly suit: Suit;
  readonly rank: Rank;
}

interface PlayerWire {
  readonly id: string;
  readonly displayName: string;
  readonly kind: PlayerKind;
  readonly status: PlayerStatus;
  readonly handSize: number;
  readonly totalScore: number;
  readonly botDifficulty: BotDifficulty | null;
  readonly avatarUrl: string | null;
  readonly readyForNextRound: boolean;
}

type EventWire =
  | {
      readonly type: 'roundStarted';
      readonly roundId: string;
      readonly dealerId: string;
      readonly opening: CardWire;
    }
  | {
      readonly type: 'cardPlayed';
      readonly playerId: string;
      readonly card: CardWire;
      readonly declaredSuit: Suit | null;
    }
  | {
      readonly type: 'cardsDrawn';
      readonly playerId: string;
      readonly cards: readonly CardWire[] | null;
      readonly count: number;
    }
  | { readonly type: 'deckShuffled' }
  | { readonly type: 'turnSkipped'; readonly playerId: string }
  | { readonly type: 'suitDeclared'; readonly playerId: string; readonly suit: Suit }
  | {
      readonly type: 'directionChanged';
      readonly newDirection: 'clockwise' | 'counterClockwise';
    }
  | { readonly type: 'turnChanged'; readonly nextPlayerId: string }
  | {
      readonly type: 'roundFinished';
      readonly winnerId: string;
      readonly roundId: string;
    }
  | {
      readonly type: 'scoreApplied';
      readonly playerId: string;
      readonly delta: number;
      readonly total: number;
    }
  | { readonly type: 'playerEliminated'; readonly playerId: string }
  | { readonly type: 'playerKickedAfk'; readonly playerId: string }
  | { readonly type: 'gameFinished'; readonly winnerId: string }
  | {
      readonly type: 'roundHandsSnapshot';
      readonly seats: readonly {
        readonly playerId: string;
        readonly cards: readonly CardWire[];
      }[];
    };

interface PlayerRevealedHandWire {
  readonly playerId: string;
  readonly cards: readonly CardWire[];
}

interface LocalGameViewWire {
  readonly players: readonly PlayerWire[];
  readonly currentPlayerId: string;
  readonly yourPlayerId: string;
  readonly topDiscard: CardWire;
  readonly discardStack: readonly CardWire[];
  readonly declaredSuit: Suit | null;
  readonly phase: GamePhase;
  readonly yourHand: readonly CardWire[];
  readonly canEndTurn: boolean;
  readonly canDraw: boolean;
  readonly roundNumber: number;
  readonly lastEvents: readonly EventWire[];
  readonly roundWinnerId: string | null;
  readonly gameWinnerId: string | null;
  readonly revealedHandsAtRoundEnd: readonly PlayerRevealedHandWire[] | null;
}

interface CreateLocalGameRequestWire {
  readonly humanPlayerName: string;
  readonly botCount: number;
  readonly botDifficulties: readonly BotDifficulty[] | null;
  readonly stakeTier: StakeTier | null;
}

interface TurnStatusWire {
  readonly currentPlayerId: string;
  readonly elapsedMs: number;
  readonly warnAfterMs: number;
  readonly kickAfterMs: number;
  readonly remainingUntilKickMs: number;
  readonly level: string;
  readonly bot: boolean;
  readonly canStay: boolean;
  readonly afkHintRu: string | null;
}

// ---------------------------------------------------------------------------
// Mapping
// ---------------------------------------------------------------------------

const mapTurnStatusLevel = (raw: string): TurnStatusLevel => {
  if (raw === 'warning' || raw === 'kick') {
    return raw;
  }
  return 'normal';
};

const mapTurnStatus = (wire: TurnStatusWire): TurnStatusModel => {
  return {
    currentPlayerId: wire.currentPlayerId,
    elapsedMs: wire.elapsedMs,
    warnAfterMs: wire.warnAfterMs,
    kickAfterMs: wire.kickAfterMs,
    remainingUntilKickMs: wire.remainingUntilKickMs,
    level: mapTurnStatusLevel(wire.level),
    bot: wire.bot,
    canStay: wire.canStay,
    afkHintRu: wire.afkHintRu,
  };
};

const mapCard = (wire: CardWire): CardModel => {
  return { id: wire.id, suit: wire.suit, rank: wire.rank };
};

const mapPlayer = (wire: PlayerWire): PlayerViewModel => {
  return {
    id: wire.id,
    displayName: wire.displayName,
    kind: wire.kind,
    status: wire.status,
    cardsCount: wire.handSize,
    totalScore: wire.totalScore,
    botDifficulty: wire.botDifficulty,
    avatarUrl: wire.avatarUrl,
    readyForNextRound: wire.readyForNextRound,
  };
};

const mapEvent = (wire: EventWire): GameEventModel => {
  switch (wire.type) {
    case 'roundStarted': {
      return {
        type: 'roundStarted',
        roundId: wire.roundId,
        dealerId: wire.dealerId,
        opening: mapCard(wire.opening),
      };
    }
    case 'cardPlayed': {
      return {
        type: 'cardPlayed',
        playerId: wire.playerId,
        card: mapCard(wire.card),
        declaredSuit: wire.declaredSuit,
      };
    }
    case 'cardsDrawn': {
      return {
        type: 'cardsDrawn',
        playerId: wire.playerId,
        cards: wire.cards === null ? null : wire.cards.map(mapCard),
        count: wire.count,
      };
    }
    case 'deckShuffled': {
      return { type: 'deckShuffled' };
    }
    case 'turnSkipped': {
      return { type: 'turnSkipped', playerId: wire.playerId };
    }
    case 'suitDeclared': {
      return { type: 'suitDeclared', playerId: wire.playerId, suit: wire.suit };
    }
    case 'directionChanged': {
      return { type: 'directionChanged', newDirection: wire.newDirection };
    }
    case 'turnChanged': {
      return { type: 'turnChanged', nextPlayerId: wire.nextPlayerId };
    }
    case 'roundFinished': {
      return {
        type: 'roundFinished',
        winnerId: wire.winnerId,
        roundId: wire.roundId,
      };
    }
    case 'scoreApplied': {
      return {
        type: 'scoreApplied',
        playerId: wire.playerId,
        delta: wire.delta,
        total: wire.total,
      };
    }
    case 'playerEliminated': {
      return { type: 'playerEliminated', playerId: wire.playerId };
    }
    case 'playerKickedAfk': {
      return { type: 'playerKickedAfk', playerId: wire.playerId };
    }
    case 'gameFinished': {
      return { type: 'gameFinished', winnerId: wire.winnerId };
    }
    case 'roundHandsSnapshot': {
      return {
        type: 'roundHandsSnapshot',
        seats: wire.seats.map((s) => ({
          playerId: s.playerId,
          cards: s.cards.map(mapCard),
        })),
      };
    }
  }
};

const mapView = (wire: LocalGameViewWire): LocalGameViewModel => {
  return {
    players: wire.players.map(mapPlayer),
    currentPlayerId: wire.currentPlayerId,
    yourPlayerId: wire.yourPlayerId,
    topDiscard: mapCard(wire.topDiscard),
    discardStack: wire.discardStack.map(mapCard),
    declaredSuit: wire.declaredSuit,
    phase: wire.phase,
    yourHand: wire.yourHand.map(mapCard),
    canEndTurn: wire.canEndTurn,
    canDraw: wire.canDraw,
    roundNumber: wire.roundNumber,
    lastEvents: wire.lastEvents.map(mapEvent),
    roundWinnerId: wire.roundWinnerId,
    gameWinnerId: wire.gameWinnerId,
    revealedHandsAtRoundEnd:
      wire.revealedHandsAtRoundEnd === null
        ? null
        : wire.revealedHandsAtRoundEnd.map((h) => ({
            playerId: h.playerId,
            cards: h.cards.map(mapCard),
          })),
  };
};

const toWireRequest = (request: CreateLocalGameRequest): CreateLocalGameRequestWire => {
  return {
    humanPlayerName: request.humanPlayerName,
    botCount: request.botCount,
    botDifficulties:
      request.botDifficulties === undefined ? null : [...request.botDifficulties],
    stakeTier: request.stakeTier ?? null,
  };
};

// ---------------------------------------------------------------------------
// Implementation
// ---------------------------------------------------------------------------

/** Registered only via `{ provide: LocalGameApi, useClass: TauriLocalGameApi }`. */
export class TauriLocalGameApi extends LocalGameApi {
  public override subscribePlayerAction(
    onUpdate: (view: LocalGameViewModel) => void,
  ): () => void {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen<LocalGameViewWire>('game101-local-game-player-action', (event) => {
      onUpdate(mapView(event.payload));
    }).then((fn) => {
      if (disposed) {
        fn();
        return;
      }
      unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }

  public override subscribeTurnStatus(onUpdate: (status: TurnStatusModel) => void): () => void {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen<TurnStatusWire>('game101-local-game-turn-status', (event) => {
      onUpdate(mapTurnStatus(event.payload));
    }).then((fn) => {
      if (disposed) {
        fn();
        return;
      }
      unlisten = fn;
    });
    return () => {
      disposed = true;
      unlisten?.();
    };
  }

  public override async createLocalGame(
    request: CreateLocalGameRequest,
  ): Promise<LocalGameViewModel> {
    const wire = await invoke<LocalGameViewWire>('create_local_game', {
      request: toWireRequest(request),
    });
    return mapView(wire);
  }

  public override async playCard(
    cardId: string,
    declaredSuit: Suit | null,
  ): Promise<LocalGameViewModel> {
    const wire = await invoke<LocalGameViewWire>('play_card', {
      cardId,
      declaredSuit,
    });
    return mapView(wire);
  }

  public override async drawCard(): Promise<LocalGameViewModel> {
    const wire = await invoke<LocalGameViewWire>('draw_card');
    return mapView(wire);
  }

  public override async endTurn(): Promise<LocalGameViewModel> {
    const wire = await invoke<LocalGameViewWire>('end_turn');
    return mapView(wire);
  }

  public override async startNextRound(): Promise<LocalGameViewModel> {
    const wire = await invoke<LocalGameViewWire>('confirm_next_round');
    return mapView(wire);
  }

  public override async keepActive(): Promise<LocalGameViewModel> {
    const wire = await invoke<LocalGameViewWire>('keep_active');
    return mapView(wire);
  }

  public override async waitForOthers(): Promise<LocalGameViewModel> {
    const wire = await invoke<LocalGameViewWire>('wait_for_others');
    return mapView(wire);
  }
}
