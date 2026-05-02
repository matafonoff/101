import { TestBed } from '@angular/core/testing';

import { provideTestI18n } from '../../../core/i18n/test-i18n.providers';
import type { GameEventModel } from '../../models';
import { BOT_ID, HUMAN_ID, makeView } from '../../testing/test-utils';

import { EventFeedComponent } from './event-feed.component';

const renderWith = (events: readonly GameEventModel[]) => {
  TestBed.configureTestingModule({
    providers: [...provideTestI18n()],
  });
  const view = makeView({ lastEvents: events });
  const fixture = TestBed.createComponent(EventFeedComponent);
  fixture.componentRef.setInput('events', view.lastEvents);
  fixture.componentRef.setInput('players', view.players);
  fixture.detectChanges();
  return fixture;
};

describe('EventFeedComponent', () => {
  it('shows empty state when there are no events', () => {
    const fixture = renderWith([]);
    expect(fixture.nativeElement.querySelector('.event-feed__empty')).not.toBeNull();
  });

  it('describes a CardPlayed event with player name and rank/suit', () => {
    const fixture = renderWith([
      {
        type: 'cardPlayed',
        playerId: BOT_ID,
        card: { id: 'c1', suit: 'spades', rank: 'queen' },
        declaredSuit: 'hearts',
      },
    ]);
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('Bot 1 played');
    expect(text).toContain('Q');
    expect(text).toContain('declared hearts');
  });

  it('describes CardsDrawn with proper pluralisation', () => {
    const fixture = renderWith([
      { type: 'cardsDrawn', playerId: HUMAN_ID, cards: null, count: 1 },
      { type: 'cardsDrawn', playerId: BOT_ID, cards: null, count: 2 },
    ]);
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('You drew 1 card');
    expect(text).toContain('Bot 1 drew 2 cards');
  });

  it('handles all simple event variants without throwing', () => {
    const fixture = renderWith([
      { type: 'deckShuffled' },
      { type: 'turnSkipped', playerId: BOT_ID },
      { type: 'suitDeclared', playerId: HUMAN_ID, suit: 'clubs' },
      { type: 'directionChanged', newDirection: 'counterClockwise' },
      { type: 'turnChanged', nextPlayerId: HUMAN_ID },
      { type: 'roundFinished', winnerId: BOT_ID, roundId: 'r' },
      { type: 'scoreApplied', playerId: HUMAN_ID, delta: -10, total: -10 },
      { type: 'playerEliminated', playerId: BOT_ID },
      { type: 'gameFinished', winnerId: HUMAN_ID },
    ]);
    const rows = fixture.nativeElement.querySelectorAll('.event-feed__row');
    expect(rows.length).toBe(9);
  });
});
