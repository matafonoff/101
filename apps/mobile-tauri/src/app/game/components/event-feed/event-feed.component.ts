import {
  ChangeDetectionStrategy,
  Component,
  computed,
  inject,
  input,
} from '@angular/core';
import { TranslocoPipe, TranslocoService } from '@jsverse/transloco';

import type { GameEventModel, PlayerViewModel } from '../../models';

interface FeedRow {
  readonly key: string;
  readonly text: string;
}

const SUIT_GLYPHS: Record<string, string> = {
  clubs: '\u2663',
  diamonds: '\u2666',
  hearts: '\u2665',
  spades: '\u2660',
};

const RANK_LABELS: Record<string, string> = {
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
  selector: 'app-event-feed',
  standalone: true,
  imports: [TranslocoPipe],
  templateUrl: './event-feed.component.html',
  styleUrl: './event-feed.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class EventFeedComponent {
  readonly #transloco = inject(TranslocoService);

  public readonly events = input.required<readonly GameEventModel[]>();
  public readonly players = input.required<readonly PlayerViewModel[]>();

  protected readonly _rows = computed<readonly FeedRow[]>(() => {
    this.#transloco.activeLang();
    const lookup = new Map<string, string>();
    for (const player of this.players()) {
      lookup.set(player.id, player.displayName);
    }
    const name = (id: string): string => lookup.get(id) ?? id.slice(0, 6);

    return this.events().map((ev, idx) => {
      return { key: `${idx}-${ev.type}`, text: this.#describe(ev, name) };
    });
  });

  #suitLabel(suit: string): string {
    return this.#transloco.translate(`suit.${suit}`);
  }

  #describe(ev: GameEventModel, name: (id: string) => string): string {
    switch (ev.type) {
      case 'roundStarted': {
        const openingCard = `${RANK_LABELS[ev.opening.rank]}${SUIT_GLYPHS[ev.opening.suit]}`;
        return this.#transloco.translate('eventFeed.roundStarted', {
          dealer: name(ev.dealerId),
          card: openingCard,
        });
      }
      case 'cardPlayed': {
        const card = `${RANK_LABELS[ev.card.rank]}${SUIT_GLYPHS[ev.card.suit]}`;
        const declaredPart =
          ev.declaredSuit !== null
            ? this.#transloco.translate('eventFeed.declaredPart', {
                suit: this.#suitLabel(ev.declaredSuit),
              })
            : '';
        return this.#transloco.translate('eventFeed.cardPlayed', {
          player: name(ev.playerId),
          card,
          declaredPart,
        });
      }
      case 'cardsDrawn': {
        if (ev.count === 1) {
          return this.#transloco.translate('eventFeed.cardsDrawnOne', {
            player: name(ev.playerId),
          });
        }
        return this.#transloco.translate('eventFeed.cardsDrawnMany', {
          player: name(ev.playerId),
          count: ev.count,
        });
      }
      case 'deckShuffled': {
        return this.#transloco.translate('eventFeed.deckShuffled');
      }
      case 'turnSkipped': {
        return this.#transloco.translate('eventFeed.turnSkipped', { player: name(ev.playerId) });
      }
      case 'suitDeclared': {
        return this.#transloco.translate('eventFeed.suitDeclared', {
          player: name(ev.playerId),
          suit: this.#suitLabel(ev.suit),
        });
      }
      case 'directionChanged': {
        const key =
          ev.newDirection === 'clockwise'
            ? 'eventFeed.directionClockwise'
            : 'eventFeed.directionCounterClockwise';
        return this.#transloco.translate(key);
      }
      case 'turnChanged': {
        return this.#transloco.translate('eventFeed.turnChanged', { player: name(ev.nextPlayerId) });
      }
      case 'roundFinished': {
        return this.#transloco.translate('eventFeed.roundFinished', { player: name(ev.winnerId) });
      }
      case 'roundHandsSnapshot': {
        return this.#transloco.translate('eventFeed.roundHandsSnapshot', {
          count: ev.seats.length,
        });
      }
      case 'scoreApplied': {
        const sign = ev.delta > 0 ? '+' : '';
        return this.#transloco.translate('eventFeed.scoreApplied', {
          player: name(ev.playerId),
          sign,
          delta: ev.delta,
          total: ev.total,
        });
      }
      case 'playerEliminated': {
        return this.#transloco.translate('eventFeed.playerEliminated', { player: name(ev.playerId) });
      }
      case 'playerKickedAfk': {
        return this.#transloco.translate('eventFeed.playerKickedAfk', { player: name(ev.playerId) });
      }
      case 'gameFinished': {
        return this.#transloco.translate('eventFeed.gameFinished', { player: name(ev.winnerId) });
      }
    }
  }
}
