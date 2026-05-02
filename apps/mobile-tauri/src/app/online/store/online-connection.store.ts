import { DestroyRef, inject, signal } from '@angular/core';

import { OnlineApi } from '../api/online.api';
import { GAME101_DEV_ZENOH_LOCATOR } from '../online-server.config';
import type { ConnectionStatus } from '../models';

/**
 * Manages the transport connection lifecycle.
 * Listens to Tauri `online-transport-event` to track real-time status.
 *
 * `reconnectedAt` is incremented every time the transport fires `Reconnected`.
 * Other stores can use `effect(() => store.reconnectedAt())` to react.
 */
export class OnlineConnectionStore {
  readonly #api = inject(OnlineApi);
  readonly #destroyRef = inject(DestroyRef);

  public readonly status = signal<ConnectionStatus>('disconnected');
  public readonly serverAddress = signal<string>('');
  public readonly error = signal<string | null>(null);
  public readonly reconnectAttempt = signal<number>(0);
  /** Increments each time the transport successfully reconnects. */
  public readonly reconnectedAt = signal<number>(0);

  public readonly isConnected = () => {
    const s = this.status();
    return s === 'connected' || s === 'simulated-connected';
  };
  public readonly isReconnecting = () => this.status() === 'reconnecting';

  constructor() {
    const unlisten = this.#api.subscribeTransportEvents((payload) => {
      this.#handleTransportEvent(payload);
    });
    this.#destroyRef.onDestroy(unlisten);
  }

  /** Connects to the fixed dev server endpoint unless `address` is passed (e.g. tests). */
  public async connect(address: string = GAME101_DEV_ZENOH_LOCATOR): Promise<void> {
    if (this.status() === 'connected') {
      return;
    }

    this.status.set('connecting');
    this.error.set(null);
    this.serverAddress.set(address);
    try {
      await this.#api.connectOnline(address);
      this.status.set('connected');
    } catch (err) {
      this.status.set('failed');
      this.error.set(err instanceof Error ? err.message : String(err));
    }
  }

  public dismissError(): void {
    this.error.set(null);
  }

  /**
   * Serde `rename_all = "camelCase"` sends tags like `connected`, `connectionFailed`.
   * If the payload ever uses PascalCase (`Connected`), normalize only when the first char is uppercase.
   */
  #transportEventKind(kind: string | undefined): string | undefined {
    if (!kind) return undefined;
    const c0 = kind.charCodeAt(0);
    if (c0 >= 0x41 && c0 <= 0x5a) {
      return kind.charAt(0).toLowerCase() + kind.slice(1);
    }
    return kind;
  }

  #handleTransportEvent(payload: unknown): void {
    if (!payload || typeof payload !== 'object') return;
    const p = payload as Record<string, unknown>;
    const rawKind = p['kind'] as string | undefined;
    const kind = this.#transportEventKind(rawKind);

    switch (kind) {
      case 'connected':
        this.status.set('connected');
        this.reconnectAttempt.set(0);
        this.error.set(null);
        break;
      case 'simulatedConnected':
        this.status.set('simulated-connected');
        this.reconnectAttempt.set(0);
        this.error.set(null);
        break;
      case 'connecting':
        this.status.set('connecting');
        break;
      case 'reconnecting':
        this.status.set('reconnecting');
        this.reconnectAttempt.set((p['attempt'] as number | undefined) ?? 0);
        break;
      case 'reconnected':
        this.status.set('connected');
        this.reconnectAttempt.set(0);
        this.reconnectedAt.update((n) => n + 1);
        break;
      case 'disconnected':
        if (this.status() !== 'reconnecting') {
          this.status.set('disconnected');
        }
        break;
      case 'connectionFailed':
        this.status.set('failed');
        this.error.set((p['error'] as string | undefined) ?? 'Connection failed');
        break;
      default:
        break;
    }
  }
}
