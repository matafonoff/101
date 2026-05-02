import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
  output,
} from '@angular/core';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';

import type { Suit } from '../../models';

interface SuitOption {
  readonly suit: Suit;
  readonly glyph: string;
  readonly red: boolean;
  readonly labelKey: string;
}

const SUIT_SPECS: readonly Omit<SuitOption, 'labelKey'>[] = [
  { suit: 'clubs', glyph: '\u2663', red: false },
  { suit: 'diamonds', glyph: '\u2666', red: true },
  { suit: 'hearts', glyph: '\u2665', red: true },
  { suit: 'spades', glyph: '\u2660', red: false },
];

@Component({
  selector: 'app-suit-picker-dialog',
  standalone: true,
  imports: [TranslocoPipe],
  templateUrl: './suit-picker-dialog.component.html',
  styleUrl: './suit-picker-dialog.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SuitPickerDialogComponent {
  readonly #transloco = inject(TranslocoService);

  public readonly open = input<boolean>(false);
  public readonly suitPicked = output<Suit>();
  public readonly cancelled = output<void>();

  protected readonly _options = computed<readonly SuitOption[]>(() => {
    this.#transloco.activeLang();
    return SUIT_SPECS.map((o) => ({
      ...o,
      labelKey: `suit.${o.suit}`,
    }));
  });

  protected _onPick(suit: Suit): void {
    this.suitPicked.emit(suit);
  }

  protected _onCancel(): void {
    this.cancelled.emit();
  }
}
