import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
} from '@angular/core';

import type { GameEventModel } from '../../models';
import { LocalGameStore } from '../../store/local-game.store';

interface ScoreRow {
  readonly key: string;
  readonly playerName: string;
  readonly delta: number;
  readonly total: number;
}

@Component({
  selector: 'app-round-result',
  standalone: true,
  templateUrl: './round-result.component.html',
  styleUrl: './round-result.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class RoundResultComponent {
  readonly #store = inject(LocalGameStore);

  protected readonly _phase = computed<string | null>(() => this.#store.game()?.phase ?? null);

  /**
   * The display name to show in the panel. We deliberately read the
   * round/game winner separately per phase: the engine fills only one of
   * them at a time, and mixing both into a single `??` chain would hide
   * data inconsistencies.
   */
  protected readonly _winnerName = computed<string | null>(() => {
    if (this._phase() === 'gameFinished') {
      return this.#store.gameWinner()?.displayName ?? null;
    }
    if (this._phase() === 'roundFinished') {
      return this.#store.roundWinner()?.displayName ?? null;
    }
    return null;
  });

  protected readonly _scores = computed<readonly ScoreRow[]>(() => {
    const game = this.#store.game();
    if (game === null) {
      return [];
    }
    const lookup = new Map<string, string>();
    for (const player of game.players) {
      lookup.set(player.id, player.displayName);
    }
    return game.lastEvents
      .filter((ev): ev is Extract<GameEventModel, { type: 'scoreApplied' }> => {
        return ev.type === 'scoreApplied';
      })
      .map((ev, idx) => ({
        key: `${idx}-${ev.playerId}`,
        playerName: lookup.get(ev.playerId) ?? ev.playerId,
        delta: ev.delta,
        total: ev.total,
      }));
  });

  protected async _onNextRound(): Promise<void> {
    await this.#store.startNextRound();
  }

  protected _onNewGame(): void {
    this.#store.reset();
  }
}
