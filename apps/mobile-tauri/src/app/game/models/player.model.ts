export type PlayerKind = 'human' | 'bot';

export type PlayerStatus = 'active' | 'eliminated';

export type BotDifficulty = 'dummy' | 'intermediate' | 'pro';

export interface PlayerViewModel {
  readonly id: string;
  readonly displayName: string;
  readonly kind: PlayerKind;
  readonly status: PlayerStatus;
  readonly cardsCount: number;
  readonly totalScore: number;
  /** Surfaced for seat labels; `null` for the human or unrecognised kinds. */
  readonly botDifficulty: BotDifficulty | null;
}
