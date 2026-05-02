import { TestBed } from '@angular/core/testing';
import { provideZonelessChangeDetection } from '@angular/core';

import { OnlineRoomStore } from './online-room.store';
import { OnlineGameStore } from './online-game.store';
import { OnlineApi } from '../api/online.api';
import { BrowserOnlineApi } from '../api/browser-online.api';
import { RoomStatus, type OnlineRoomSnapshot } from '../models';

function makeStore(): OnlineRoomStore {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: OnlineApi, useClass: BrowserOnlineApi },
      OnlineGameStore,
      OnlineRoomStore,
    ],
  });
  return TestBed.inject(OnlineRoomStore);
}

describe('OnlineRoomStore', () => {
  it('starts with no active room', () => {
    const store = makeStore();
    expect(store.activeRoom()).toBeNull();
    expect(store.isInRoom()).toBe(false);
  });

  it('applySnapshot sets the active room', () => {
    const store = makeStore();
    const snapshot: OnlineRoomSnapshot = {
      roomId: 'room-1',
      status: RoomStatus.Waiting,
      seatCount: 2,
      maxPlayers: 4,
      hostUserId: 'user-1',
      seats: [
        { seatIndex: 1, userId: 'user-1', displayName: 'u1', isBot: false, isSpectator: false, difficulty: null, isReady: false },
        { seatIndex: 2, userId: 'user-2', displayName: 'u2', isBot: false, isSpectator: false, difficulty: null, isReady: false },
        { seatIndex: 3, userId: null, displayName: '', isBot: false, isSpectator: false, difficulty: null, isReady: false },
        { seatIndex: 4, userId: null, displayName: '', isBot: false, isSpectator: false, difficulty: null, isReady: false },
      ],
    };
    store.applySnapshot(snapshot);
    expect(store.activeRoom()).toEqual(snapshot);
    expect(store.isInRoom()).toBe(true);
  });

  it('clearActiveRoom removes the room', () => {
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
    store.clearActiveRoom();
    expect(store.activeRoom()).toBeNull();
  });

  it('listRooms populates publicRooms from API', async () => {
    const store = makeStore();
    await store.listRooms();
    expect(store.publicRooms().length).toBeGreaterThanOrEqual(3);
  });

  it('createRoom sets activeRoom from API response', async () => {
    const store = makeStore();
    await store.createRoom({ maxPlayers: 4, public: true });
    expect(store.activeRoom()).not.toBeNull();
    expect(store.activeRoom()?.roomId.startsWith('offline-user-room-')).toBe(true);
  });
});
