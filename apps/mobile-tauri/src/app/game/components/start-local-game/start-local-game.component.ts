import {
  ChangeDetectionStrategy,
  Component,
  inject,
  signal,
} from '@angular/core';

import { LocalGameStore } from '../../store/local-game.store';

const MIN_BOTS = 1;
const MAX_BOTS = 5;

@Component({
  selector: 'app-start-local-game',
  standalone: true,
  templateUrl: './start-local-game.component.html',
  styleUrl: './start-local-game.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class StartLocalGameComponent {
  readonly #store = inject(LocalGameStore);

  protected readonly _botCount = signal<number>(2);
  protected readonly _botCountOptions: readonly number[] = Array.from(
    { length: MAX_BOTS - MIN_BOTS + 1 },
    (_, i) => MIN_BOTS + i,
  );
  protected readonly _isLoading = this.#store.isLoading;
  protected readonly _error = this.#store.error;

  protected _selectBotCount(count: number): void {
    this._botCount.set(count);
  }

  protected async _onStart(): Promise<void> {
    await this.#store.createGame(this._botCount());
  }
}
