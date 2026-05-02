import type {
  CreateLocalGameRequest,
  LocalGameViewModel,
  Suit,
  TurnStatusModel,
} from '../models';

/**
 * Typed contract over the Tauri commands. Concrete implementations live
 * next to this file (`TauriLocalGameApi`, `BrowserLocalGameApi`) and are
 * wired through `provideLocalGameApi()`. Components and the store depend on
 * this abstraction only — they must never call `invoke` themselves.
 */
export abstract class LocalGameApi {
  public abstract createLocalGame(
    request: CreateLocalGameRequest,
  ): Promise<LocalGameViewModel>;

  public abstract playCard(
    cardId: string,
    declaredSuit: Suit | null,
  ): Promise<LocalGameViewModel>;

  public abstract drawCard(): Promise<LocalGameViewModel>;

  public abstract endTurn(): Promise<LocalGameViewModel>;

  public abstract startNextRound(): Promise<LocalGameViewModel>;

  /** Extends the turn countdown after «Stay» (warning phase only). */
  public abstract keepActive(): Promise<LocalGameViewModel>;

  /**
   * Drive all non-human players until it is the human's turn (or the
   * round/game ends). Returns the final view DTO. The implementation emits
   * incremental `game101-local-game-player-action` events while running, so
   * `subscribePlayerAction` updates `game()` in real time.
   */
  public abstract waitForOthers(): Promise<LocalGameViewModel>;

  /**
   * Subscribe to incremental snapshots emitted while `waitForOthers` runs.
   * Called once per step (each bot action). Default: no-op (browser/tests).
   */
  public subscribePlayerAction(_onUpdate: (view: LocalGameViewModel) => void): () => void {
    return () => {};
  }

  /** AFK / turn timer (~500ms). Default: no-op. */
  public subscribeTurnStatus(_onUpdate: (status: TurnStatusModel) => void): () => void {
    return () => {};
  }
}
