import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
} from '@angular/core';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';

import type { BotDifficulty, PlayerViewModel } from '../../models';

@Component({
  selector: 'app-player-strip',
  standalone: true,
  imports: [TranslocoPipe],
  templateUrl: './player-strip.component.html',
  styleUrl: './player-strip.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PlayerStripComponent {
  readonly #transloco = inject(TranslocoService);

  public readonly players = input.required<readonly PlayerViewModel[]>();
  public readonly currentPlayerId = input.required<string>();
  public readonly yourPlayerId = input.required<string>();

  protected _difficultyLabel(diff: BotDifficulty): string {
    this.#transloco.activeLang();
    return this.#transloco.translate(`difficulty.${diff}`);
  }

  protected readonly _rows = computed(() => {
    const current = this.currentPlayerId();
    const me = this.yourPlayerId();
    return this.players().map((p) => ({
      ...p,
      isCurrent: p.id === current,
      isYou: p.id === me,
    }));
  });
}
