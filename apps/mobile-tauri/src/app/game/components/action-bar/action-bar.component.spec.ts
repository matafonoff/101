import { TestBed } from '@angular/core/testing';

import { LocalGameStore } from '../../store/local-game.store';
import { FakeLocalGameStore, makeView } from '../../testing/test-utils';

import { ActionBarComponent } from './action-bar.component';

const setup = () => {
  const store = new FakeLocalGameStore();
  TestBed.configureTestingModule({
    providers: [{ provide: LocalGameStore, useValue: store }],
  });
  const fixture = TestBed.createComponent(ActionBarComponent);
  return { fixture, store };
};

describe('ActionBarComponent', () => {
  it('disables both buttons before any game starts', () => {
    const { fixture } = setup();
    fixture.detectChanges();
    const draw: HTMLButtonElement = fixture.nativeElement.querySelector(
      '.action-bar__button--draw',
    );
    const end: HTMLButtonElement = fixture.nativeElement.querySelector('.action-bar__button--end');
    expect(draw.disabled).toBe(true);
    expect(end.disabled).toBe(true);
  });

  it('enables Draw on the human turn but keeps End disabled until canEndTurn', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ canEndTurn: false }));
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.action-bar__button--draw').disabled).toBe(false);
    expect(fixture.nativeElement.querySelector('.action-bar__button--end').disabled).toBe(true);
  });

  it('enables End once canEndTurn is true', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ canEndTurn: true }));
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.action-bar__button--end').disabled).toBe(false);
  });

  it('drives the store when buttons are clicked', async () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ canEndTurn: true }));
    fixture.detectChanges();

    fixture.nativeElement.querySelector('.action-bar__button--draw').click();
    fixture.nativeElement.querySelector('.action-bar__button--end').click();
    await fixture.whenStable();
    expect(store.drawCount).toBe(1);
    expect(store.endCount).toBe(1);
  });

  it('disables both buttons when round/game is finished', () => {
    const { fixture, store } = setup();
    store.game.set(makeView({ phase: 'roundFinished' }));
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.action-bar__button--draw').disabled).toBe(true);
    expect(fixture.nativeElement.querySelector('.action-bar__button--end').disabled).toBe(true);
  });
});
