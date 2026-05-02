import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import { provideTestI18n } from './core/i18n/test-i18n.providers';
import { App } from './app';
import { provideLocalGameApi } from './game/api/local-game.api.providers';
import { LocalGameStore } from './game/store/local-game.store';
import { BrowserOnlineApi } from './online/api/browser-online.api';
import { OnlineApi } from './online/api/online.api';
import { FriendStore } from './online/store/friend.store';
import { OnlineConnectionStore } from './online/store/online-connection.store';
import { OnlineGameStore } from './online/store/online-game.store';
import { OnlineRoomStore } from './online/store/online-room.store';
import { OnlineUserStore } from './online/store/online-user.store';

const setup = () => {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: OnlineApi, useClass: BrowserOnlineApi },
      OnlineConnectionStore,
      OnlineUserStore,
      OnlineRoomStore,
      OnlineGameStore,
      FriendStore,
      provideLocalGameApi(),
      LocalGameStore,
      ...provideTestI18n({ defaultLang: 'ru' }),
    ],
  });
  const fixture = TestBed.createComponent(App);
  return { fixture };
};

describe('App', () => {
  beforeEach(() => {
    localStorage.clear();
  });

  it('renders the online shell and local play when not connected (no mode toggle)', () => {
    const { fixture } = setup();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('app-online-panel')).not.toBeNull();
    expect(fixture.nativeElement.querySelector('.app__mode-toggle')).toBeNull();
    expect(fixture.nativeElement.querySelector('app-start-local-game')).not.toBeNull();
    expect(fixture.nativeElement.querySelector('app-game-table')).toBeNull();
  });

  it('renders the title', () => {
    const { fixture } = setup();
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.app__title').textContent).toContain('Игра 101');
  });

  it('switches title language when the locale select is used', () => {
    const { fixture } = setup();
    fixture.detectChanges();
    const title = (): HTMLElement => fixture.nativeElement.querySelector('.app__title');
    expect(title().textContent).toContain('Игра 101');

    const select = fixture.nativeElement.querySelector('.app__lang-select') as HTMLSelectElement;
    select.value = 'en';
    select.dispatchEvent(new Event('change', { bubbles: true }));
    fixture.detectChanges();
    expect(title().textContent).toContain('Game 101');
  });
});
