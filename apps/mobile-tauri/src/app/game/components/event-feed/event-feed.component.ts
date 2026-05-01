import {
  ChangeDetectionStrategy,
  Component,
  computed,
  input,
} from '@angular/core';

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
  templateUrl: './event-feed.component.html',
  styleUrl: './event-feed.component.scss',
  changeDetection: ChangeDetectionStrategy.OnPush,
})
export class EventFeedComponent {
  public readonly events = input.required<readonly GameEventModel[]>();
  public readonly players = input.required<readonly PlayerViewModel[]>();

  protected readonly _rows = computed<readonly FeedRow[]>(() => {
    const lookup = new Map<string, string>();
    for (const player of this.players()) {
      lookup.set(player.id, player.displayName);
    }
    const name = (id: string): string => lookup.get(id) ?? id.slice(0, 6);

    return this.events().map((ev, idx) => {
      return { key: `${idx}-${ev.type}`, text: this.#describe(ev, name) };
    });
  });

  #describe(ev: GameEventModel, name: (id: string) => string): string {
    switch (ev.type) {
      case 'roundStarted': {
        return `Round started · dealer ${name(ev.dealerId)} · top ${RANK_LABELS[ev.opening.rank]}${SUIT_GLYPHS[ev.opening.suit]}`;
      }
      case 'cardPlayed': {
        const card = `${RANK_LABELS[ev.card.rank]}${SUIT_GLYPHS[ev.card.suit]}`;
        const declared = ev.declaredSuit !== null ? ` (declared ${ev.declaredSuit})` : '';
        return `${name(ev.playerId)} played ${card}${declared}`;
      }
      case 'cardsDrawn': {
        return `${name(ev.playerId)} drew ${ev.count} card${ev.count === 1 ? '' : 's'}`;
      }
      case 'deckShuffled': {
        return 'Deck reshuffled';
      }
      case 'turnSkipped': {
        return `${name(ev.playerId)} skipped`;
      }
      case 'suitDeclared': {
        return `${name(ev.playerId)} declared ${ev.suit}`;
      }
      case 'directionChanged': {
        return `Direction · ${ev.newDirection}`;
      }
      case 'turnChanged': {
        return `Turn → ${name(ev.nextPlayerId)}`;
      }
      case 'roundFinished': {
        return `Round won by ${name(ev.winnerId)}`;
      }
      case 'scoreApplied': {
        const sign = ev.delta > 0 ? '+' : '';
        return `${name(ev.playerId)} ${sign}${ev.delta} (total ${ev.total})`;
      }
      case 'playerEliminated': {
        return `${name(ev.playerId)} eliminated`;
      }
      case 'gameFinished': {
        return `Game won by ${name(ev.winnerId)}`;
      }
    }
  }
}
