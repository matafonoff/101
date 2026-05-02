import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  signal,
} from '@angular/core';
import { TranslocoPipe } from '@jsverse/transloco';

import { requiresSuitChoice } from '../../models';
import type { CardModel, Suit } from '../../models';
import { LocalGameStore } from '../../store/local-game.store';
import { CardComponent } from '../card/card.component';
import { SuitPickerDialogComponent } from '../suit-picker-dialog/suit-picker-dialog.component';

@Component({
  selector: 'app-hand',
  standalone: true,
  imports: [CardComponent, SuitPickerDialogComponent, TranslocoPipe],
  templateUrl: './hand.component.html',
  styleUrl: './hand.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class HandComponent {
  readonly #store = inject(LocalGameStore);
  readonly #pendingQueen = signal<CardModel | null>(null);

  protected readonly _cards = computed<readonly CardModel[]>(() => {
    return this.#store.game()?.yourHand ?? [];
  });

  protected readonly _interactionDisabled = computed<boolean>(() => {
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

  protected readonly _picker = computed<boolean>(() => this.#pendingQueen() !== null);

  protected async _onCardClicked(card: CardModel): Promise<void> {
    if (this._interactionDisabled()) {
      return;
    }
    if (requiresSuitChoice(card)) {
      const hand = this.#store.game()?.yourHand ?? [];
      if (hand.length === 1) {
        await this.#store.playCard(card);
        return;
      }
      this.#pendingQueen.set(card);
      return;
    }
    await this.#store.playCard(card);
  }

  protected async _onSuitPicked(suit: Suit): Promise<void> {
    const queen = this.#pendingQueen();
    this.#pendingQueen.set(null);
    if (queen !== null) {
      await this.#store.playCard(queen, suit);
    }
  }

  protected _onPickerCancelled(): void {
    this.#pendingQueen.set(null);
  }
}
