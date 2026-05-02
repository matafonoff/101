import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import { provideTestI18n } from '../../../core/i18n/test-i18n.providers';
import { provideLocalGameApi } from '../../../game/api/local-game.api.providers';
import { LocalGameStore } from '../../../game/store/local-game.store';
import { BrowserOnlineApi } from '../../api/browser-online.api';
import { OnlineApi } from '../../api/online.api';
import { OnlineConnectionStore } from '../../store/online-connection.store';
import { OnlineUserStore } from '../../store/online-user.store';

import { ConnectPanelComponent } from './connect-panel.component';

const setup = () => {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: OnlineApi, useClass: BrowserOnlineApi },
      OnlineConnectionStore,
      OnlineUserStore,
      provideLocalGameApi(),
      LocalGameStore,
      ...provideTestI18n({ defaultLang: 'en' }),
    ],
  });
  const fixture = TestBed.createComponent(ConnectPanelComponent);
  fixture.detectChanges();
  return { fixture, store: TestBed.inject(OnlineConnectionStore) };
};

describe('ConnectPanelComponent', () => {
  it('shows retry when disconnected', () => {
    const { fixture } = setup();
    const btn = fixture.nativeElement.querySelector('button');
    expect(btn?.textContent?.trim()).toBe('Try again');
  });

  it('shows connecting hint while status is connecting', async () => {
    const { fixture, store } = setup();
    store.status.set('connecting');
    fixture.detectChanges();
    const hint = fixture.nativeElement.querySelector('.connect-panel__hint');
    expect(hint?.textContent?.trim()).toBe('Connecting to server…');
  });

  it('shows no disconnect button when connected (disconnect is automatic)', () => {
    const { fixture, store } = setup();
    store.status.set('connected');
    fixture.detectChanges();
    const buttons: NodeListOf<HTMLButtonElement> =
      fixture.nativeElement.querySelectorAll('button');
    const labels = Array.from(buttons).map((b) => b.textContent?.trim());
    expect(labels).not.toContain('Disconnect');
  });

  it('shows retry button when status is failed', () => {
    const { fixture, store } = setup();
    store.status.set('failed');
    fixture.detectChanges();
    const btn = fixture.nativeElement.querySelector('.connect-panel__form button');
    expect(btn?.textContent?.trim()).toBe('Try again');
  });
});
