import {
  ChangeDetectionStrategy,
  Component,
  computed,
  input,
  output,
} from '@angular/core';

import type { CardModel, Rank, Suit } from '../../models';

const SUIT_GLYPHS: Record<Suit, string> = {
  clubs: '\u2663',
  diamonds: '\u2666',
  hearts: '\u2665',
  spades: '\u2660',
};

const RANK_LABELS: Record<Rank, string> = {
  six: '6',
  seven: '7',
  eight: '8',
  nine: '9',
  ten: '10',
  jack: 'J',
  queen: 'Q',
  king: 'K',
  ace: 'A',
};

@Component({
  selector: 'app-card',
  standalone: true,
  templateUrl: './card.component.html',
  styleUrl: './card.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class CardComponent {
  public readonly card = input.required<CardModel>();
  public readonly disabled = input<boolean>(false);
  public readonly selected = input<boolean>(false);
  public readonly cardClicked = output<CardModel>();

  protected readonly _rankLabel = computed<string>(() => RANK_LABELS[this.card().rank]);
  protected readonly _suitGlyph = computed<string>(() => SUIT_GLYPHS[this.card().suit]);
  protected readonly _isRed = computed<boolean>(() => {
    const suit = this.card().suit;
    return suit === 'hearts' || suit === 'diamonds';
  });

  protected _onClick(): void {
    if (this.disabled()) {
      return;
    }
    this.cardClicked.emit(this.card());
  }
}
