import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
} from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

import type { CardModel, GameEventModel } from '../../models';
import { LocalGameStore } from '../../store/local-game.store';
import { CardComponent } from '../card/card.component';

interface ScoreRow {
  readonly key: string;
  readonly playerName: string;
  readonly delta: number;
  readonly total: number;
}

interface RevealedHandRow {
  readonly playerId: string;
  readonly displayName: string;
  readonly cards: readonly CardModel[];
}

@Component({
  selector: 'app-round-result',
  standalone: true,
  imports: [CardComponent, TranslocoPipe],
  templateUrl: './round-result.component.html',
  styleUrl: './round-result.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class RoundResultComponent {
  readonly #store = inject(LocalGameStore);

  protected readonly _phase = computed<string | null>(() => this.#store.game()?.phase ?? null);

  /** When true, you cannot continue the round — the app advances automatically. */
  protected readonly _humanEliminated = computed<boolean>(() => this.#store.isHumanEliminated());

  protected readonly _loading = computed<boolean>(() => this.#store.isLoading());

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

  protected readonly _players = computed(() => this.#store.game()?.players ?? []);

  /** Only active seats confirm the next round; eliminated players are omitted from this list. */
  protected readonly _playersConfirmingRound = computed(() =>
    this._players().filter((p) => p.status === 'active'),
  );

  protected readonly _canPressReady = computed<boolean>(() => this.#store.canConfirmNextRound());

  protected readonly _revealedHands = computed<readonly RevealedHandRow[]>(() => {
    const view = this.#store.game();
    if (view === null || view.phase !== 'roundFinished' || view.revealedHandsAtRoundEnd === null) {
      return [];
    }
    return view.revealedHandsAtRoundEnd.map((row) => {
      const player = view.players.find((p) => p.id === row.playerId);
      return {
        playerId: row.playerId,
        displayName: player?.displayName ?? row.playerId,
        cards: row.cards,
      };
    });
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

  protected async _onReady(): Promise<void> {
    await this.#store.startNextRound();
  }

  protected _onNewGame(): void {
    this.#store.reset();
  }
}
