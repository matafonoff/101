import {
  ChangeDetectionStrategy,
  Component,
  inject,
  signal,
} from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

import type { BotDifficulty } from '../../models';
import { LocalGameStore } from '../../store/local-game.store';

const MIN_BOTS = 1;
const MAX_BOTS = 5;

export const DIFFICULTY_OPTIONS: readonly BotDifficulty[] = ['dummy', 'intermediate', 'pro'];

@Component({
  selector: 'app-start-local-game',
  standalone: true,
  imports: [TranslocoPipe],
  templateUrl: './start-local-game.component.html',
  styleUrl: './start-local-game.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class StartLocalGameComponent {
  readonly #store = inject(LocalGameStore);

  protected readonly _bots = signal<BotDifficulty[]>(['intermediate']);
  protected readonly _difficultyOptions = DIFFICULTY_OPTIONS;
  protected readonly _isLoading = this.#store.isLoading;
  protected readonly _error = this.#store.error;

  protected _difficultyKey(diff: BotDifficulty): string {
    return `difficulty.${diff}`;
  }

  protected _canAddBot(): boolean {
    return this._bots().length < MAX_BOTS;
  }

  protected _canRemoveBot(): boolean {
    return this._bots().length > MIN_BOTS;
  }

  protected _addBot(): void {
    if (this._canAddBot()) {
      this._bots.update((bots) => [...bots, 'intermediate']);
    }
  }

  protected _removeBot(index: number): void {
    if (this._canRemoveBot()) {
      this._bots.update((bots) => bots.filter((_, i) => i !== index));
    }
  }

  protected _setDifficulty(index: number, diff: BotDifficulty): void {
    this._bots.update((bots) => {
      const next = [...bots];
      next[index] = diff;
      return next;
    });
  }

  protected async _onStart(): Promise<void> {
    await this.#store.createGame(this._bots());
  }
}
