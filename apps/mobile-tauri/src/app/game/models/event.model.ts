import type { CardModel, Suit } from './card.model';

export type DirectionDirection = 'clockwise' | 'counterClockwise';

/**
 * UI-safe events emitted alongside every command result. Mirrors the Rust
 * `GameEventDto` union: `cards` on `cardsDrawn` is `null` when the drawer
 * is not the human, and `deckShuffled` carries no payload.
 */
export type GameEventModel =
  | {
      readonly type: 'roundStarted';
      readonly roundId: string;
      readonly dealerId: string;
      readonly opening: CardModel;
    }
  | {
      readonly type: 'cardPlayed';
      readonly playerId: string;
      readonly card: CardModel;
      readonly declaredSuit: Suit | null;
    }
  | {
      readonly type: 'cardsDrawn';
      readonly playerId: string;
      readonly cards: readonly CardModel[] | null;
      readonly count: number;
    }
  | { readonly type: 'deckShuffled' }
  | { readonly type: 'turnSkipped'; readonly playerId: string }
  | { readonly type: 'suitDeclared'; readonly playerId: string; readonly suit: Suit }
  | { readonly type: 'directionChanged'; readonly newDirection: DirectionDirection }
  | { readonly type: 'turnChanged'; readonly nextPlayerId: string }
  | {
      readonly type: 'roundFinished';
      readonly winnerId: string;
      readonly roundId: string;
    }
  | {
      readonly type: 'roundHandsSnapshot';
      readonly seats: readonly {
        readonly playerId: string;
        readonly cards: readonly CardModel[];
      }[];
    }
  | {
      readonly type: 'scoreApplied';
      readonly playerId: string;
      readonly delta: number;
      readonly total: number;
    }
  | { readonly type: 'playerEliminated'; readonly playerId: string }
  | { readonly type: 'playerKickedAfk'; readonly playerId: string }
  | { readonly type: 'gameFinished'; readonly winnerId: string };
