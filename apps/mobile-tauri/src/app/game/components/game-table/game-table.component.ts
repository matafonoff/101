import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
} from '@angular/core';

import type { GamePhase, LocalGameViewModel } from '../../models';
import { LocalGameStore } from '../../store/local-game.store';
import { ActionBarComponent } from '../action-bar/action-bar.component';
import { CardComponent } from '../card/card.component';
import { EventFeedComponent } from '../event-feed/event-feed.component';
import { HandComponent } from '../hand/hand.component';
import { PlayerStripComponent } from '../player-strip/player-strip.component';
import { RoundResultComponent } from '../round-result/round-result.component';

const PHASE_LABELS: Record<GamePhase, string> = {
  normal: 'Normal',
  mustCoverOwnEight: 'Must cover own 8',
  chooseSuit: 'Choose suit',
  roundFinished: 'Round finished',
  gameFinished: 'Game finished',
};

@Component({
  selector: 'app-game-table',
  standalone: true,
  imports: [
    ActionBarComponent,
    CardComponent,
    EventFeedComponent,
    HandComponent,
    PlayerStripComponent,
    RoundResultComponent,
  ],
  templateUrl: './game-table.component.html',
  styleUrl: './game-table.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GameTableComponent {
  readonly #store = inject(LocalGameStore);

  protected readonly _game = this.#store.game;
  protected readonly _error = this.#store.error;
  protected readonly _isLoading = this.#store.isLoading;
  protected readonly _direction = this.#store.direction;
  protected readonly _currentPlayer = this.#store.currentPlayer;

  protected readonly _phaseLabel = computed<string>(() => {
    const game: LocalGameViewModel | null = this._game();
    if (game === null) {
      return '';
    }
    return PHASE_LABELS[game.phase];
  });

  protected _onDismissError(): void {
    this.#store.dismissError();
  }
}
