import {
  ChangeDetectionStrategy,
  Component,
  input,
  output,
} from '@angular/core';

import type { Suit } from '../../models';

interface SuitOption {
  readonly suit: Suit;
  readonly glyph: string;
  readonly red: boolean;
}

const SUIT_OPTIONS: readonly SuitOption[] = [
  { suit: 'clubs', glyph: '\u2663', red: false },
  { suit: 'diamonds', glyph: '\u2666', red: true },
  { suit: 'hearts', glyph: '\u2665', red: true },
  { suit: 'spades', glyph: '\u2660', red: false },
];

@Component({
  selector: 'app-suit-picker-dialog',
  standalone: true,
  templateUrl: './suit-picker-dialog.component.html',
  styleUrl: './suit-picker-dialog.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class SuitPickerDialogComponent {
  public readonly open = input<boolean>(false);
  public readonly suitPicked = output<Suit>();
  public readonly cancelled = output<void>();

  protected readonly _options = SUIT_OPTIONS;

  protected _onPick(suit: Suit): void {
    this.suitPicked.emit(suit);
  }

  protected _onCancel(): void {
    this.cancelled.emit();
  }
}
