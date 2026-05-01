import { TestBed } from '@angular/core/testing';

import { BOT_ID, HUMAN_ID, makeView } from '../../testing/test-utils';

import { PlayerStripComponent } from './player-strip.component';

const setup = () => {
  const view = makeView();
  const fixture = TestBed.createComponent(PlayerStripComponent);
  fixture.componentRef.setInput('players', view.players);
  fixture.componentRef.setInput('currentPlayerId', view.currentPlayerId);
  fixture.componentRef.setInput('yourPlayerId', view.yourPlayerId);
  fixture.detectChanges();
  return { fixture, view };
};

describe('PlayerStripComponent', () => {
  it('renders one row per player', () => {
    const { fixture } = setup();
    const rows = fixture.nativeElement.querySelectorAll('.player-strip__row');
    expect(rows.length).toBe(2);
  });

  it('marks the current player and the human', () => {
    const { fixture } = setup();
    const rows: HTMLElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.player-strip__row'),
    );
    expect(rows[0].classList.contains('player-strip__row--current')).toBe(true);
    expect(rows[0].classList.contains('player-strip__row--you')).toBe(true);
    expect(rows[1].classList.contains('player-strip__row--current')).toBe(false);
  });

  it('shows bot difficulty badge for bots', () => {
    const { fixture } = setup();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('intermediate');
    expect(text).toContain('you');
  });

  it('marks an eliminated row', () => {
    const view = makeView({
      players: [
        { id: HUMAN_ID, displayName: 'You', kind: 'human', status: 'active', cardsCount: 1, totalScore: 0, botDifficulty: null },
        { id: BOT_ID, displayName: 'Bot', kind: 'bot', status: 'eliminated', cardsCount: 0, totalScore: 110, botDifficulty: 'pro' },
      ],
    });
    const fixture = TestBed.createComponent(PlayerStripComponent);
    fixture.componentRef.setInput('players', view.players);
    fixture.componentRef.setInput('currentPlayerId', view.currentPlayerId);
    fixture.componentRef.setInput('yourPlayerId', view.yourPlayerId);
    fixture.detectChanges();
    const rows = fixture.nativeElement.querySelectorAll('.player-strip__row');
    expect(rows[1].classList.contains('player-strip__row--eliminated')).toBe(true);
  });
});
