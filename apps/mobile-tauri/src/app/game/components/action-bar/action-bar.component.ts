import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
} from '@angular/core';

import { LocalGameStore } from '../../store/local-game.store';

@Component({
  selector: 'app-action-bar',
  standalone: true,
  templateUrl: './action-bar.component.html',
  styleUrl: './action-bar.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class ActionBarComponent {
  readonly #store = inject(LocalGameStore);

  protected readonly _drawDisabled = computed<boolean>(() => {
    const game = this.#store.game();
    if (game === null) {
      return true;
    }
    if (this.#store.isLoading()) {
      return true;
    }
    if (game.phase === 'roundFinished' || game.phase === 'gameFinished') {
      return true;
    }
    return !this.#store.isYourTurn();
  });

  protected readonly _endDisabled = computed<boolean>(() => {
    const game = this.#store.game();
    if (game === null || this.#store.isLoading()) {
      return true;
    }
    return !game.canEndTurn || !this.#store.isYourTurn();
  });

  protected async _onDraw(): Promise<void> {
    await this.#store.drawCard();
  }

  protected async _onEnd(): Promise<void> {
    await this.#store.endTurn();
  }
}
