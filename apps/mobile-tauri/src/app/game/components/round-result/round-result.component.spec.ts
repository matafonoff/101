import { TestBed } from '@angular/core/testing';

import { LocalGameStore } from '../../store/local-game.store';
import { BOT_ID, FakeLocalGameStore, HUMAN_ID, makeView } from '../../testing/test-utils';

import { RoundResultComponent } from './round-result.component';

const setup = () => {
  const store = new FakeLocalGameStore();
  TestBed.configureTestingModule({
    providers: [{ provide: LocalGameStore, useValue: store }],
  });
  const fixture = TestBed.createComponent(RoundResultComponent);
  return { fixture, store };
};

describe('RoundResultComponent', () => {
  it('renders nothing while the round is in progress', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ phase: 'normal' }));
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.round-result')).toBeNull();
  });

  it('renders winner and Next round button at round end', async () => {
    const { fixture, store } = setup();
    store.game.set(
      makeView({
        phase: 'roundFinished',
        roundWinnerId: BOT_ID,
        lastEvents: [
          { type: 'scoreApplied', playerId: HUMAN_ID, delta: 10, total: 10 },
          { type: 'scoreApplied', playerId: BOT_ID, delta: -20, total: -20 },
        ],
      }),
    );
    fixture.detectChanges();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('Round finished');
    expect(text).toContain('Bot 1');
    const cta: HTMLButtonElement = fixture.nativeElement.querySelector('.round-result__cta');
    expect(cta.textContent).toContain('Next round');
    cta.click();
    await fixture.whenStable();
    expect(store.nextRoundCount).toBe(1);
  });

  it('renders New game CTA at game end and resets the store', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ phase: 'gameFinished', gameWinnerId: HUMAN_ID }));
    fixture.detectChanges();
    const cta: HTMLButtonElement = fixture.nativeElement.querySelector('.round-result__cta');
    expect(cta.textContent).toContain('New game');
    cta.click();
    expect(store.resetCount).toBe(1);
  });

  it('shows the round winner at round end and the game winner at game end', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ phase: 'roundFinished', roundWinnerId: BOT_ID }));
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('Bot 1');

    store.game.set(makeView({ phase: 'gameFinished', gameWinnerId: HUMAN_ID }));
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('You');
  });

  it('renders score deltas with sign and totals', () => {
    const { fixture, store } = setup();
    store.game.set(
      makeView({
        phase: 'roundFinished',
        roundWinnerId: HUMAN_ID,
        lastEvents: [
          { type: 'scoreApplied', playerId: HUMAN_ID, delta: 7, total: 7 },
          { type: 'scoreApplied', playerId: BOT_ID, delta: -3, total: -3 },
        ],
      }),
    );
    fixture.detectChanges();
    const rows = fixture.nativeElement.querySelectorAll('.round-result__score');
    expect(rows.length).toBe(2);
    expect(rows[0].textContent).toContain('+7');
    expect(rows[0].textContent).toContain('total 7');
    expect(rows[1].textContent).toContain('-3');
  });
});
