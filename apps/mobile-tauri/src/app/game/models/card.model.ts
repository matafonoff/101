export type Suit = 'clubs' | 'diamonds' | 'hearts' | 'spades';

export type Rank =
  | 'six'
  | 'seven'
  | 'eight'
  | 'nine'
  | 'ten'
  | 'jack'
  | 'queen'
  | 'king'
  | 'ace';

export interface CardModel {
  readonly id: string;
  readonly suit: Suit;
  readonly rank: Rank;
}

/**
 * A queen may cover anything but obliges the player to pick the next active
 * suit. Components use this helper to know whether to prompt for a suit
 * before submitting a play.
 */
export const requiresSuitChoice = (card: CardModel): boolean => {
  return card.rank === 'queen';
};
