import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';

import { provideTestI18n } from '../../../core/i18n/test-i18n.providers';
import { provideLocalGameApi } from '../../../game/api/local-game.api.providers';
import { LocalGameStore } from '../../../game/store/local-game.store';
import { BrowserOnlineApi } from '../../api/browser-online.api';
import { OnlineApi } from '../../api/online.api';
import { OnlineConnectionStore } from '../../store/online-connection.store';
import { OnlineGameStore } from '../../store/online-game.store';
import { OnlineRoomStore } from '../../store/online-room.store';
import { OnlineUserStore } from '../../store/online-user.store';
import { FriendStore } from '../../store/friend.store';

import { OnlinePanelComponent } from './online-panel.component';

describe('OnlinePanelComponent', () => {
  it('renders tabs and header status', () => {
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
        ...provideTestI18n({ defaultLang: 'en' }),
      ],
    });
    const fixture = TestBed.createComponent(OnlinePanelComponent);
    fixture.detectChanges();
    expect(fixture.nativeElement.querySelector('.online-panel__tabs')).not.toBeNull();
    expect(fixture.nativeElement.querySelector('.online-panel__header')).not.toBeNull();
    expect(fixture.nativeElement.textContent).not.toContain('Connection');
  });
});
