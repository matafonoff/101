import { TestBed } from '@angular/core/testing';

import { provideTestI18n } from '../../../core/i18n/test-i18n.providers';
import { LocalGameStore } from '../../store/local-game.store';
import { FakeLocalGameStore, makeView } from '../../testing/test-utils';

import { ActionBarComponent } from './action-bar.component';

const setup = () => {
  const store = new FakeLocalGameStore();
  TestBed.configureTestingModule({
    providers: [{ provide: LocalGameStore, useValue: store }, ...provideTestI18n()],
  });
  const fixture = TestBed.createComponent(ActionBarComponent);
  return { fixture, store };
};

const drawBtn = (el: HTMLElement): HTMLButtonElement | null =>
  el.querySelector('.action-bar__button--draw');
const endBtn = (el: HTMLElement): HTMLButtonElement | null =>
  el.querySelector('.action-bar__button--end');

describe('ActionBarComponent', () => {
  it('hides both buttons before any game starts', () => {
    const { fixture } = setup();
    fixture.detectChanges();
    expect(drawBtn(fixture.nativeElement)).toBeNull();
    expect(endBtn(fixture.nativeElement)).toBeNull();
  });

  it('shows Draw on the human turn (canDraw=true) but hides End until canEndTurn', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ canDraw: true, canEndTurn: false }));
    fixture.detectChanges();
    expect(drawBtn(fixture.nativeElement)).not.toBeNull();
    expect(endBtn(fixture.nativeElement)).toBeNull();
  });

  it('hides Draw once canDraw is false (e.g. already drew)', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ canDraw: false, canEndTurn: true }));
    fixture.detectChanges();
    expect(drawBtn(fixture.nativeElement)).toBeNull();
  });

  it('shows End once canEndTurn is true', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ canEndTurn: true }));
    fixture.detectChanges();
    expect(endBtn(fixture.nativeElement)).not.toBeNull();
  });

  it('drives the store when buttons are clicked', async () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ canDraw: true, canEndTurn: true }));
    fixture.detectChanges();

    drawBtn(fixture.nativeElement)!.click();
    endBtn(fixture.nativeElement)!.click();
    await fixture.whenStable();
    expect(store.drawCount).toBe(1);
    expect(store.endCount).toBe(1);
  });

  it('hides both buttons when round is finished (not the human turn)', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ phase: 'roundFinished', currentPlayerId: 'bot-1' }));
    fixture.detectChanges();
    expect(drawBtn(fixture.nativeElement)).toBeNull();
    expect(endBtn(fixture.nativeElement)).toBeNull();
  });

  it('disables buttons while loading', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ canDraw: true, canEndTurn: true }));
    store.isLoading.set(true);
    fixture.detectChanges();
    expect(drawBtn(fixture.nativeElement)?.disabled).toBe(true);
    expect(endBtn(fixture.nativeElement)?.disabled).toBe(true);
  });
});
