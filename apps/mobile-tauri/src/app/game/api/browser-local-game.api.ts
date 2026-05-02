import type {
  CreateLocalGameRequest,
  LocalGameViewModel,
  Suit,
} from '../models';

import { LocalGameApi } from './local-game.api';

const RUNTIME_REQUIRED = 'local game requires the Tauri runtime';

/**
 * Fallback implementation used when Angular boots outside the Tauri host
 * (`ng serve` in a plain browser). Every action throws a structured error
 * so the store surfaces it via `error()` without silently no-oping.
 * Registered only via `{ provide: LocalGameApi, useClass: BrowserLocalGameApi }`.
 */
export class BrowserLocalGameApi extends LocalGameApi {
  public override createLocalGame(
    _request: CreateLocalGameRequest,
  ): Promise<LocalGameViewModel> {
    return Promise.reject(new Error(RUNTIME_REQUIRED));
  }

  public override playCard(
    _cardId: string,
    _declaredSuit: Suit | null,
  ): Promise<LocalGameViewModel> {
    return Promise.reject(new Error(RUNTIME_REQUIRED));
  }

  public override drawCard(): Promise<LocalGameViewModel> {
    return Promise.reject(new Error(RUNTIME_REQUIRED));
  }

  public override endTurn(): Promise<LocalGameViewModel> {
    return Promise.reject(new Error(RUNTIME_REQUIRED));
  }

  public override startNextRound(): Promise<LocalGameViewModel> {
    return Promise.reject(new Error(RUNTIME_REQUIRED));
  }

  public override keepActive(): Promise<LocalGameViewModel> {
    return Promise.reject(new Error(RUNTIME_REQUIRED));
  }

  public override waitForOthers(): Promise<LocalGameViewModel> {
    return Promise.reject(new Error(RUNTIME_REQUIRED));
  }
}
