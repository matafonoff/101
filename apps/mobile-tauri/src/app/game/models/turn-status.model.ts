export type TurnStatusLevel = 'normal' | 'warning' | 'kick';

export interface TurnStatusModel {
  readonly currentPlayerId: string;
  readonly elapsedMs: number;
  readonly warnAfterMs: number;
  readonly kickAfterMs: number;
  readonly remainingUntilKickMs: number;
  readonly level: TurnStatusLevel;
  readonly bot: boolean;
  /** True only while Stay may be pressed (warning level, not yet used this turn). */
  readonly canStay: boolean;
  readonly afkHintRu: string | null;
}
