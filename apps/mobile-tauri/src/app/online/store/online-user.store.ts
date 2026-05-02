import { effect, inject, signal } from '@angular/core';

import { OnlineApi } from '../api/online.api';
import { OnlineConnectionStore } from './online-connection.store';
import type { OnlineUserProfile } from '../models';

/**
 * Holds the authenticated user's profile and session state.
 */
export class OnlineUserStore {
  readonly #api = inject(OnlineApi);
  readonly #conn = inject(OnlineConnectionStore);

  public readonly profile = signal<OnlineUserProfile | null>(null);
  public readonly sessionId = signal<string | null>(null);
  public readonly isLoading = signal<boolean>(false);
  public readonly error = signal<string | null>(null);

  public readonly isAuthenticated = () => this.profile() !== null;

  constructor() {
    // When the transport reconnects, attempt to resume the previous session.
    effect(() => {
      const tick = this.#conn.reconnectedAt();
      if (tick > 0) {
        void this.resumeSession();
      }
    });
  }

  public async authGuest(deviceId: string, displayName?: string): Promise<void> {
    if (this.isLoading()) return;
    this.isLoading.set(true);
    this.error.set(null);
    try {
      const profile = await this.#api.authGuest(deviceId, displayName);
      this.profile.set(profile);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }

  public async resumeSession(): Promise<boolean> {
    try {
      const result = await this.#api.resumeSession();
      this.sessionId.set(result.sessionId);
      return result.resumed;
    } catch {
      return false;
    }
  }

  public signOut(): void {
    this.profile.set(null);
    this.sessionId.set(null);
  }

  public dismissError(): void {
    this.error.set(null);
  }
}
