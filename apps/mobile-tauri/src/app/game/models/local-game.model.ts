import type { CardModel, Suit } from './card.model';
import type { GameEventModel } from './event.model';
import type { BotDifficulty, PlayerViewModel } from './player.model';

export type StakeTier = 'low' | 'medium' | 'high';

export type GamePhase =
  | 'normal'
  | 'mustCoverOwnEight'
  | 'chooseSuit'
  | 'roundFinished'
  | 'gameFinished';

/**
 * Snapshot returned after every command. The only revealed hand is
 * `yourHand`; opponent rows expose only `cardsCount`.
 */
export interface LocalGameViewModel {
  readonly players: readonly PlayerViewModel[];
  readonly currentPlayerId: string;
  readonly yourPlayerId: string;
  readonly topDiscard: CardModel;
  readonly declaredSuit: Suit | null;
  readonly phase: GamePhase;
  readonly yourHand: readonly CardModel[];
  readonly canEndTurn: boolean;
  readonly roundNumber: number;
  readonly lastEvents: readonly GameEventModel[];
  readonly roundWinnerId: string | null;
  readonly gameWinnerId: string | null;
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
