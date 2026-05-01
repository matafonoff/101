import type {
  CreateLocalGameRequest,
  LocalGameViewModel,
  Suit,
} from '../models';

/**
 * Typed contract over the Stage 07 Tauri commands. Concrete implementations
 * live next to this file (`TauriLocalGameApi`, `BrowserLocalGameApi`) and
 * are wired through `provideLocalGameApi()`. Components and the store
 * depend on this abstraction only — they must never call `invoke`
 * themselves.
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

  /**
   * Tauri pushes snapshots while bot pacing blocks the main invoke; the store
   * subscribes to keep `game()` current. Default: no-op (browser / tests).
   */
  public subscribeGameProgress(_onUpdate: (view: LocalGameViewModel) => void): () => void {
    return () => {};
  }
}
