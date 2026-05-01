import {
  ChangeDetectionStrategy,
  Component,
  computed,
  input,
} from '@angular/core';

import type { PlayerViewModel } from '../../models';

@Component({
  selector: 'app-player-strip',
  standalone: true,
  templateUrl: './player-strip.component.html',
  styleUrl: './player-strip.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class PlayerStripComponent {
  public readonly players = input.required<readonly PlayerViewModel[]>();
  public readonly currentPlayerId = input.required<string>();
  public readonly yourPlayerId = input.required<string>();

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
