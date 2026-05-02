import { TestBed } from '@angular/core/testing';

import { provideTestI18n } from '../../../core/i18n/test-i18n.providers';
import { LocalGameStore } from '../../store/local-game.store';
import { FakeLocalGameStore, card, makeView } from '../../testing/test-utils';

import { HandComponent } from './hand.component';

const setup = () => {
  const store = new FakeLocalGameStore();
  TestBed.configureTestingModule({
    providers: [{ provide: LocalGameStore, useValue: store }, ...provideTestI18n()],
  });
  const fixture = TestBed.createComponent(HandComponent);
  return { fixture, store };
};

describe('HandComponent', () => {
  it('renders the human hand from the store', () => {
    const { fixture, store } = setup();
    store.game.set(makeView());
    fixture.detectChanges();
    const cards = fixture.nativeElement.querySelectorAll('.card');
    expect(cards.length).toBe(2);
  });

  it('plays a non-queen card directly via the store', async () => {
    const { fixture, store } = setup();
    store.game.set(makeView());
    fixture.detectChanges();

    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.card'),
    );
    buttons[0].click();
    await fixture.whenStable();

    expect(store.playCalls.count).toBe(1);
    expect(store.playCalls.last?.card.id).toBe('h1');
    expect(store.playCalls.last?.suit).toBeUndefined();
  });

  it('plays the queen without suit picker when it is the only card', async () => {
    const { fixture, store } = setup();
    store.game.set(
      makeView({
        yourHand: [card('h2', 'spades', 'queen')],
      }),
    );
    fixture.detectChanges();

    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.card'),
    );
    buttons[0].click();
    await fixture.whenStable();

    expect(fixture.nativeElement.querySelector('.suit-picker-dialog')).toBeNull();
    expect(store.playCalls.count).toBe(1);
    expect(store.playCalls.last?.card.id).toBe('h2');
    expect(store.playCalls.last?.suit).toBeUndefined();
  });

  it('opens the suit picker for a queen and plays after a suit is chosen', async () => {
    const { fixture, store } = setup();
    store.game.set(makeView());
    fixture.detectChanges();

    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.card'),
    );
    // h2 is the queen of spades.
    buttons[1].click();
    fixture.detectChanges();

    const dialog = fixture.nativeElement.querySelector('.suit-picker-dialog');
    expect(dialog).not.toBeNull();
    expect(store.playCalls.count).toBe(0);

    const suitButtons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.suit-picker-dialog__option'),
    );
    // Pick hearts (index 2).
    suitButtons[2].click();
    await fixture.whenStable();

    expect(store.playCalls.count).toBe(1);
    expect(store.playCalls.last?.card.id).toBe('h2');
    expect(store.playCalls.last?.suit).toBe('hearts');
  });

  it('disables interaction when not the human turn', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ currentPlayerId: 'bot-1' }));
    fixture.detectChanges();

    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.card'),
    );
    expect(buttons[0].disabled).toBe(true);
  });

  it('disables interaction in roundFinished/gameFinished phases', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ phase: 'roundFinished' }));
    fixture.detectChanges();
    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.card'),
    );
    expect(buttons[0].disabled).toBe(true);
  });

  it('renders empty state when the hand is empty', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ yourHand: [card('only', 'hearts', 'six')] }));
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelectorAll('.card').length).toBe(1);

    store.game.set(makeView({ yourHand: [] }));
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.hand__empty')).not.toBeNull();
  });
});
