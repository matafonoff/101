import { ChangeDetectionStrategy, Component, inject } from '@angular/core';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';

import type { GamePhase, Suit } from '../../models';
import { LocalGameStore } from '../../store/local-game.store';
import { ActionBarComponent } from '../action-bar/action-bar.component';
import { DiscardFanComponent } from '../discard-fan/discard-fan.component';
import { EventFeedComponent } from '../event-feed/event-feed.component';
import { HandComponent } from '../hand/hand.component';
import { PlayerStripComponent } from '../player-strip/player-strip.component';
import { RoundResultComponent } from '../round-result/round-result.component';
import { WaitingForComponent } from '../waiting-for/waiting-for.component';

@Component({
  selector: 'app-game-table',
  standalone: true,
  imports: [
    ActionBarComponent,
    DiscardFanComponent,
    EventFeedComponent,
    HandComponent,
    PlayerStripComponent,
    RoundResultComponent,
    WaitingForComponent,
    TranslocoPipe,
  ],
  templateUrl: './game-table.component.html',
  styleUrl: './game-table.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class GameTableComponent {
  readonly #store = inject(LocalGameStore);
  readonly #transloco = inject(TranslocoService);

  protected readonly _game = this.#store.game;
  protected readonly _error = this.#store.error;
  protected readonly _isLoading = this.#store.isLoading;
  protected readonly _direction = this.#store.direction;
  protected readonly _currentPlayer = this.#store.currentPlayer;

  protected _suitLabel(suit: Suit): string {
    this.#transloco.activeLang();
    return this.#transloco.translate(`suit.${suit}`);
  }

  protected _phaseKey(phase: GamePhase): string {
    return `phase.${phase}`;
  }

  protected _directionKey(dir: string): string {
    return `direction.${dir}`;
  }

  protected _onDismissError(): void {
    this.#store.dismissError();
  }
}
