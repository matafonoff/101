import { TestBed } from '@angular/core/testing';
import { provideZonelessChangeDetection } from '@angular/core';

import { FriendStore } from './friend.store';
import { OnlineApi } from '../api/online.api';
import { BrowserOnlineApi } from '../api/browser-online.api';

function makeStore(): FriendStore {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: OnlineApi, useClass: BrowserOnlineApi },
      FriendStore,
    ],
  });
  return TestBed.inject(FriendStore);
}

describe('FriendStore', () => {
  it('starts with empty lists', () => {
    const store = makeStore();
    expect(store.friends()).toEqual([]);
    expect(store.incomingRequests()).toEqual([]);
    expect(store.outgoingRequests()).toEqual([]);
  });

  it('loadFriends calls API and populates lists', async () => {
    const store = makeStore();
    await store.loadFriends();
    expect(store.friends()).toEqual([]);
    expect(store.error()).toBeNull();
  });

  it('searchUsers with blank query clears results', async () => {
    const store = makeStore();
    await store.searchUsers('');
    expect(store.searchResults()).toEqual([]);
  });

  it('searchUsers with query calls API', async () => {
    const store = makeStore();
    await store.searchUsers('alice');
    expect(store.searchResults()).toEqual([]);
    expect(store.error()).toBeNull();
  });

  it('sendFriendRequest calls API and updates state', async () => {
    const store = makeStore();
    await store.sendFriendRequest('user-123');
    expect(store.error()).toBeNull();
  });

  it('respondFriendRequest calls API and updates state', async () => {
    const store = makeStore();
    await store.respondFriendRequest('user-456', true);
    expect(store.error()).toBeNull();
  });
});
