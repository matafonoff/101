import { TestBed } from '@angular/core/testing';

import { provideTestI18n } from '../../../core/i18n/test-i18n.providers';
import { LocalGameStore } from '../../store/local-game.store';
import { FakeLocalGameStore } from '../../testing/test-utils';

import { StartLocalGameComponent } from './start-local-game.component';

const setup = () => {
  const fakeStore = new FakeLocalGameStore();
  TestBed.configureTestingModule({
    providers: [{ provide: LocalGameStore, useValue: fakeStore }, ...provideTestI18n()],
  });
  const fixture = TestBed.createComponent(StartLocalGameComponent);
  fixture.detectChanges();
  return { fixture, fakeStore };
};

describe('StartLocalGameComponent', () => {
  it('starts with 1 bot row and 3 difficulty buttons for it', () => {
    const { fixture } = setup();
    const rows = fixture.nativeElement.querySelectorAll('.start-local-game__bot-row');
    expect(rows.length).toBe(1);
    const diffButtons = rows[0].querySelectorAll('.start-local-game__option');
    expect(diffButtons.length).toBe(3);
  });

  it('default difficulty for bot 1 is "intermediate" (Medium active)', () => {
    const { fixture } = setup();
    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.start-local-game__option'),
    );
    const active = buttons.filter((b) => b.classList.contains('start-local-game__option--active'));
    expect(active.length).toBe(1);
    expect(active[0].textContent?.trim()).toBe('Medium');
  });

  it('switches difficulty when another option is clicked', () => {
    const { fixture } = setup();
    const buttons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.start-local-game__option'),
    );
    buttons[2].click(); // Hard
    fixture.detectChanges();
    expect(buttons[2].classList.contains('start-local-game__option--active')).toBe(true);
    expect(buttons[1].classList.contains('start-local-game__option--active')).toBe(false);
  });

  it('adds a second bot when "+ Add bot" is clicked', () => {
    const { fixture } = setup();
    const addBtn: HTMLButtonElement = fixture.nativeElement.querySelector(
      '.start-local-game__add-bot',
    );
    addBtn.click();
    fixture.detectChanges();
    const rows = fixture.nativeElement.querySelectorAll('.start-local-game__bot-row');
    expect(rows.length).toBe(2);
  });

  it('start calls store.createGame with the difficulties array', async () => {
    const { fixture, fakeStore } = setup();
    // Change to "Hard" for the only bot
    const diffButtons: HTMLButtonElement[] = Array.from(
      fixture.nativeElement.querySelectorAll('.start-local-game__option'),
    );
    diffButtons[2].click(); // pro
    fixture.detectChanges();

    const start: HTMLButtonElement = fixture.nativeElement.querySelector(
      '.start-local-game__start',
    );
    start.click();
    await fixture.whenStable();
    expect(fakeStore.createCalls.count).toBe(1);
    expect(fakeStore.createCalls.last).toEqual(['pro']);
  });

  it('renders error from the store', () => {
    const { fixture, fakeStore } = setup();
    fakeStore.error.set('boom');
    fixture.detectChanges();
    const error = fixture.nativeElement.querySelector('.start-local-game__error');
    expect(error.textContent).toContain('boom');
  });
});
