import {
  ChangeDetectionStrategy,
  Component,
  computed,
  input,
  signal,
} from '@angular/core';
import { NgStyle } from '@angular/common';
import { TranslocoPipe } from '@jsverse/transloco';

import type { CardModel } from '../../models';
import { CardComponent } from '../card/card.component';

/**
 * Shows only the top discard card until clicked; then fans the full
 * `discardStack` (bottom → top) like an opened deck.
 */
@Component({
  selector: 'app-discard-fan',
  standalone: true,
  imports: [CardComponent, NgStyle, TranslocoPipe],
  templateUrl: './discard-fan.component.html',
  styleUrl: './discard-fan.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class DiscardFanComponent {
  readonly stack = input.required<readonly CardModel[]>();

  protected readonly _open = signal(false);

  protected readonly _top = computed<CardModel | null>(() => {
    const s = this.stack();
    return s.length > 0 ? s[s.length - 1]! : null;
  });

  protected _toggle(): void {
    if (this.stack().length === 0) {
      return;
    }
    this._open.update((v) => !v);
  }

  protected _close(): void {
    this._open.set(false);
  }

  protected _slotStyle(i: number): Record<string, string> {
    const n = this.stack().length;
    if (n <= 1) {
      return { transform: 'none', zIndex: '1' };
    }
    const spread = 22;
    const rot = -spread + (2 * spread * i) / (n - 1);
    const lift = 10 * Math.sin((i / (n - 1)) * Math.PI);
    return {
      transform: `rotate(${rot}deg) translateY(-${lift}px)`,
      zIndex: String(i + 1),
    };
  }
}
