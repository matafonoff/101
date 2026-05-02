import { TestBed } from '@angular/core/testing';
import { provideZonelessChangeDetection } from '@angular/core';

import { OnlineGameStore } from './online-game.store';
import { OnlineApi } from '../api/online.api';
import { BrowserOnlineApi } from '../api/browser-online.api';
import { RoomStatus, type OnlineRoomSnapshot } from '../models';

function makeStore(): OnlineGameStore {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: OnlineApi, useClass: BrowserOnlineApi },
      OnlineGameStore,
    ],
  });
  return TestBed.inject(OnlineGameStore);
}

describe('OnlineGameStore', () => {
  it('starts with no snapshot', () => {
    const store = makeStore();
    expect(store.roomSnapshot()).toBeNull();
  });

  it('applySnapshot updates roomSnapshot', () => {
    const store = makeStore();
    const snapshot: OnlineRoomSnapshot = {
      roomId: 'r1',
      status: RoomStatus.Waiting,
      seatCount: 3,
      maxPlayers: 4,
      hostUserId: 'u1',
      seats: [
        { seatIndex: 1, userId: 'u1', displayName: 'u1', isBot: false, isSpectator: false, difficulty: null, isReady: false },
        { seatIndex: 2, userId: 'u2', displayName: 'u2', isBot: false, isSpectator: false, difficulty: null, isReady: false },
        { seatIndex: 3, userId: 'u3', displayName: 'u3', isBot: false, isSpectator: false, difficulty: null, isReady: false },
        { seatIndex: 4, userId: null, displayName: '', isBot: false, isSpectator: false, difficulty: null, isReady: false },
      ],
    };
    store.applySnapshot(snapshot);
    expect(store.roomSnapshot()).toEqual(snapshot);
  });

  it('reset clears snapshot and error', () => {
    const store = makeStore();
    store.applySnapshot({
      roomId: 'r',
      status: RoomStatus.Waiting,
      seatCount: 1,
      maxPlayers: 2,
      hostUserId: 'u',
      seats: [
        { seatIndex: 1, userId: 'u', displayName: 'u', isBot: false, isSpectator: false, difficulty: null, isReady: false },
        { seatIndex: 2, userId: null, displayName: '', isBot: false, isSpectator: false, difficulty: null, isReady: false },
      ],
    });
    store.reset();
    expect(store.roomSnapshot()).toBeNull();
    expect(store.error()).toBeNull();
  });

  it('playCard resolves without error via browser stub', async () => {
    const store = makeStore();
    await store.playCard('card-1');
    expect(store.error()).toBeNull();
  });
});
