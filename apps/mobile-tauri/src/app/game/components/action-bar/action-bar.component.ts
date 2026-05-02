import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
} from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

import { LocalGameStore } from '../../store/local-game.store';

@Component({
  selector: 'app-action-bar',
  standalone: true,
  imports: [TranslocoPipe],
  templateUrl: './action-bar.component.html',
  styleUrl: './action-bar.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ActionBarComponent {
  readonly #store = inject(LocalGameStore);

  /** Show Draw only when drawing is a legal option for the human this turn. */
  protected readonly _drawVisible = computed<boolean>(() => {
    const game = this.#store.game();
    return (
      game !== null &&
      game.canDraw &&
      this.#store.isYourTurn()
    );
  });

  /** Show End turn only when the human has already drawn and may pass. */
  protected readonly _endVisible = computed<boolean>(() => {
    const game = this.#store.game();
    return (
      game !== null &&
      game.canEndTurn &&
      this.#store.isYourTurn()
    );
  });

  protected readonly _actionsDisabled = computed<boolean>(() => this.#store.isLoading());

  protected async _onDraw(): Promise<void> {
    await this.#store.drawCard();
  }

  protected async _onEnd(): Promise<void> {
    await this.#store.endTurn();
  }
}
