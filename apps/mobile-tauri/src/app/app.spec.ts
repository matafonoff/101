import { TestBed } from '@angular/core/testing';

import { App } from './app';
import { LocalGameStore } from './game/store/local-game.store';
import { FakeLocalGameStore, makeView } from './game/testing/test-utils';

const setup = () => {
  const store = new FakeLocalGameStore();
  TestBed.configureTestingModule({
    providers: [{ provide: LocalGameStore, useValue: store }],
  });
  const fixture = TestBed.createComponent(App);
  return { fixture, store };
};

describe('App', () => {
  it('shows the start screen before any game exists', () => {
    const { fixture } = setup();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('app-start-local-game')).not.toBeNull();
    expect(fixture.nativeElement.querySelector('app-game-table')).toBeNull();
  });

  it('shows the game table once the store has a game', () => {
    const { fixture, store } = setup();
    store.game.set(makeView());
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('app-game-table')).not.toBeNull();
    expect(fixture.nativeElement.querySelector('app-start-local-game')).toBeNull();
  });

  it('renders the title', () => {
    const { fixture } = setup();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.app__title').textContent).toContain('Game 101');
  });
});
