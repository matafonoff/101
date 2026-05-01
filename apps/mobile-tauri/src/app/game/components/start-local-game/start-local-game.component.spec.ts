import { TestBed } from '@angular/core/testing';

import { LocalGameStore } from '../../store/local-game.store';
import { FakeLocalGameStore } from '../../testing/test-utils';

import { StartLocalGameComponent } from './start-local-game.component';

const setup = () => {
  const fakeStore = new FakeLocalGameStore();
  TestBed.configureTestingModule({
    providers: [{ provide: LocalGameStore, useValue: fakeStore }],
  });
  const fixture = TestBed.createComponent(StartLocalGameComponent);
  fixture.detectChanges();
  return { fixture, fakeStore };
};

describe('StartLocalGameComponent', () => {
  it('shows five bot count options', () => {
    const { fixture } = setup();
    const buttons = fixture.nativeElement.querySelectorAll('.start-local-game__option');
    expect(buttons.length).toBe(5);
  });

  it('default selection is 2 and switches on click', () => {
    const { fixture } = setup();
    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.start-local-game__option'),
    );
    expect(buttons[1].classList.contains('start-local-game__option--active')).toBe(true);

    buttons[3].click();
    fixture.detectChanges();
    expect(buttons[3].classList.contains('start-local-game__option--active')).toBe(true);
    expect(buttons[1].classList.contains('start-local-game__option--active')).toBe(false);
  });

  it('start calls store.createGame with the selected count', async () => {
    const { fixture, fakeStore } = setup();
    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.start-local-game__option'),
    );
    buttons[2].click();
    fixture.detectChanges();

    const start: HTMLButtonElement = fixture.nativeElement.querySelector(
      '.start-local-game__start',
    );
    start.click();
    await fixture.whenStable();
    expect(fakeStore.createCalls.count).toBe(1);
    expect(fakeStore.createCalls.last).toBe(3);
  });

  it('renders error from the store', () => {
    const { fixture, fakeStore } = setup();
    fakeStore.error.set('boom');
    fixture.detectChanges();
    const error = fixture.nativeElement.querySelector('.start-local-game__error');
    expect(error.textContent).toContain('boom');
  });
});
