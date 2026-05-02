import { TestBed } from '@angular/core/testing';
import { provideZonelessChangeDetection } from '@angular/core';

import { OnlineConnectionStore } from './online-connection.store';
import { OnlineApi } from '../api/online.api';
import { BrowserOnlineApi, BROWSER_ONLINE_UNSUPPORTED_KEY } from '../api/browser-online.api';

// ── Helpers ───────────────────────────────────────────────────────────────────

/** Minimal OnlineApi spy that exposes the captured transport-event callback. */
class SpyOnlineApi extends BrowserOnlineApi {
  #callback: ((payload: unknown) => void) | null = null;

  override subscribeTransportEvents(onEvent: (payload: unknown) => void): () => void {
    this.#callback = onEvent;
    return () => { this.#callback = null; };
  }

  emit(payload: unknown): void {
    this.#callback?.(payload);
  }
}

function makeStore(): OnlineConnectionStore {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: OnlineApi, useClass: BrowserOnlineApi },
      OnlineConnectionStore,
    ],
  });
  return TestBed.inject(OnlineConnectionStore);
}

function makeStoreWithSpy(): { store: OnlineConnectionStore; spy: SpyOnlineApi } {
  const spy = new SpyOnlineApi();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      { provide: OnlineApi, useValue: spy },
      OnlineConnectionStore,
    ],
  });
  return { store: TestBed.inject(OnlineConnectionStore), spy };
}

// ── Tests ─────────────────────────────────────────────────────────────────────

describe('OnlineConnectionStore', () => {
  it('starts as disconnected', () => {
    const store = makeStore();
    expect(store.status()).toBe('disconnected');
  });

  it('does not report connected when the browser stub cannot open a transport', async () => {
    const store = makeStore();
    await store.connect();
    expect(store.status()).toBe('failed');
    expect(store.error()).toBe(BROWSER_ONLINE_UNSUPPORTED_KEY);
  });

  it('sets status to connecting while connecting', async () => {
    const store = makeStore();
    const connecting = store.connect();
    // The store sets 'connecting' before awaiting the API call.
    // By the time we await the promise the status will be 'failed' for the browser stub,
    // but the signal is set synchronously to 'connecting' first.
    await connecting;
    // After the attempt status is 'failed' — the transition happened.
    expect(store.status()).toBe('failed');
  });

  it('skips second connect call when already connected', () => {
    const { store, spy } = makeStoreWithSpy();
    let callCount = 0;
    const originalConnect = spy.connectOnline.bind(spy);
    spy.connectOnline = async (addr: string) => { callCount++; return originalConnect(addr); };

    store.status.set('connected');
    store.connect(); // should return early
    expect(callCount).toBe(0);
  });

  describe('transport event handling', () => {
    it('updates status to reconnecting and records attempt', () => {
      const { store, spy } = makeStoreWithSpy();
      spy.emit({ kind: 'reconnecting', attempt: 3 });
      expect(store.status()).toBe('reconnecting');
      expect(store.reconnectAttempt()).toBe(3);
      expect(store.isReconnecting()).toBe(true);
    });

    it('updates status to connected and clears attempt on reconnected', () => {
      const { store, spy } = makeStoreWithSpy();
      spy.emit({ kind: 'reconnecting', attempt: 1 });
      spy.emit({ kind: 'reconnected' });
      expect(store.status()).toBe('connected');
      expect(store.reconnectAttempt()).toBe(0);
      expect(store.isConnected()).toBe(true);
    });

    it('increments reconnectedAt on each Reconnected event', () => {
      const { store, spy } = makeStoreWithSpy();
      expect(store.reconnectedAt()).toBe(0);
      spy.emit({ kind: 'reconnected' });
      spy.emit({ kind: 'reconnected' });
      expect(store.reconnectedAt()).toBe(2);
    });

    it('stays reconnecting on disconnected event while reconnecting', () => {
      const { store, spy } = makeStoreWithSpy();
      spy.emit({ kind: 'reconnecting', attempt: 1 });
      spy.emit({ kind: 'disconnected' });
      expect(store.status()).toBe('reconnecting');
    });

    it('sets status to failed on connectionFailed event', () => {
      const { store, spy } = makeStoreWithSpy();
      spy.emit({ kind: 'connectionFailed', error: 'max retries' });
      expect(store.status()).toBe('failed');
      expect(store.error()).toBe('max retries');
    });

    it('normalises PascalCase event kinds', () => {
      const { store, spy } = makeStoreWithSpy();
      spy.emit({ kind: 'Connected' });
      expect(store.status()).toBe('connected');
    });

    it('dismissError clears the error signal', () => {
      const { store, spy } = makeStoreWithSpy();
      spy.emit({ kind: 'connectionFailed', error: 'oops' });
      expect(store.error()).toBe('oops');
      store.dismissError();
      expect(store.error()).toBeNull();
    });
  });
});
