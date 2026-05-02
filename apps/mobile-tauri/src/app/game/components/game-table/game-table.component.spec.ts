import { TestBed } from '@angular/core/testing';

import { provideTestI18n } from '../../../core/i18n/test-i18n.providers';
import { LocalGameStore } from '../../store/local-game.store';
import { FakeLocalGameStore, makeView } from '../../testing/test-utils';

import { GameTableComponent } from './game-table.component';

const setup = () => {
  const store = new FakeLocalGameStore();
  TestBed.configureTestingModule({
    providers: [{ provide: LocalGameStore, useValue: store }, ...provideTestI18n()],
  });
  const fixture = TestBed.createComponent(GameTableComponent);
  return { fixture, store };
};

describe('GameTableComponent', () => {
  it('renders nothing when there is no active game', () => {
    const { fixture } = setup();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.game-table')).toBeNull();
  });

  it('renders header with round, phase and current turn', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ roundNumber: 3, phase: 'normal' }));
    fixture.detectChanges();
    const text = fixture.nativeElement.textContent;
    expect(text).toContain('Round 3');
    expect(text).toContain('Normal');
    expect(text).toContain('Turn: You');
  });

  it('shows direction when present in lastEvents', () => {
    const { fixture, store } = setup();
    store.game.set(
      makeView({
        lastEvents: [{ type: 'directionChanged', newDirection: 'counterClockwise' }],
      }),
    );
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('ccw');
  });

  it('renders the declared suit badge when set', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ declaredSuit: 'hearts' }));
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.game-table__declared').textContent).toContain(
      'hearts',
    );
  });

  it('renders the error message from the store', () => {
    const { fixture, store } = setup();
    store.game.set(makeView());
    store.error.set('something went wrong');
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.game-table__error').textContent).toContain(
      'something went wrong',
    );
  });

  it('dismiss button clears the error via the store', () => {
    const { fixture, store } = setup();
    store.game.set(makeView());
    store.error.set('boom');
    fixture.detectChanges();
    const dismiss: HTMLButtonElement =
      fixture.nativeElement.querySelector('.game-table__error-dismiss');
    expect(dismiss).not.toBeNull();
    dismiss.click();
    fixture.detectChanges();
    expect(store.dismissErrorCount).toBe(1);
    expect(fixture.nativeElement.querySelector('.game-table__error')).toBeNull();
  });

  it('shows the loading indicator while a command is in flight', () => {
    const { fixture, store } = setup();
    store.game.set(makeView());
    store.isLoading.set(true);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.game-table__loading')).not.toBeNull();
    store.isLoading.set(false);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.game-table__loading')).toBeNull();
  });
});
