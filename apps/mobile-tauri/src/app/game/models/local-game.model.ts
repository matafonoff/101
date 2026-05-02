import type { CardModel, Suit } from './card.model';
import type { GameEventModel } from './event.model';
import type { BotDifficulty, PlayerViewModel } from './player.model';

/** One seat at round end (from the engine snapshot before hands are cleared). */
export interface PlayerRevealedHandRow {
  readonly playerId: string;
  readonly cards: readonly CardModel[];
}

export type StakeTier = 'low' | 'medium' | 'high';

export type GamePhase =
  | 'normal'
  | 'mustCoverOwnEight'
  | 'chooseSuit'
  | 'roundFinished'
  | 'gameFinished';

/**
 * Snapshot returned after every command. During play the only revealed hand is
 * `yourHand`; opponent rows expose only `cardsCount`. After a round ends,
 * `revealedHandsAtRoundEnd` lists every seated hand from the engine snapshot.
 */
export interface LocalGameViewModel {
  readonly players: readonly PlayerViewModel[];
  readonly currentPlayerId: string;
  readonly yourPlayerId: string;
  readonly topDiscard: CardModel;
  /** Full discard pile bottom → top (same order as the engine). */
  readonly discardStack: readonly CardModel[];
  readonly declaredSuit: Suit | null;
  readonly phase: GamePhase;
  readonly yourHand: readonly CardModel[];
  readonly canEndTurn: boolean;
  readonly canDraw: boolean;
  readonly roundNumber: number;
  readonly lastEvents: readonly GameEventModel[];
  readonly roundWinnerId: string | null;
  readonly gameWinnerId: string | null;
  /** Non-null only while `phase === 'roundFinished'` when the runtime kept snapshot events. */
  readonly revealedHandsAtRoundEnd: readonly PlayerRevealedHandRow[] | null;
}

/**
 * Request sent to `create_local_game`. `botDifficulties` (when present)
 * wins over `stakeTier`; if neither is supplied the runtime falls back to
 * its medium preset.
 */
export interface CreateLocalGameRequest {
  readonly humanPlayerName: string;
  readonly botCount: number;
  readonly botDifficulties?: readonly BotDifficulty[];
  readonly stakeTier?: StakeTier;
}
