import { inject, signal } from '@angular/core';

import { OnlineApi } from '../api/online.api';
import type { OnlineUserProfile } from '../models';

/**
 * Manages friends list, incoming/outgoing requests, and user search results.
 */
export class FriendStore {
  readonly #api = inject(OnlineApi);

  public readonly friends = signal<readonly OnlineUserProfile[]>([]);
  public readonly incomingRequests = signal<readonly OnlineUserProfile[]>([]);
  public readonly outgoingRequests = signal<readonly OnlineUserProfile[]>([]);
  public readonly searchResults = signal<readonly OnlineUserProfile[]>([]);
  public readonly isLoading = signal<boolean>(false);
  public readonly error = signal<string | null>(null);

  public async loadFriends(): Promise<void> {
    this.isLoading.set(true);
    this.error.set(null);
    try {
      const list = await this.#api.getFriends();
      this.friends.set(list.friends);
      this.incomingRequests.set(list.incomingRequests);
      this.outgoingRequests.set(list.outgoingRequests);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }

  public async searchUsers(query: string): Promise<void> {
    if (!query.trim()) {
      this.searchResults.set([]);
      return;
    }
    this.isLoading.set(true);
    this.error.set(null);
    try {
      const results = await this.#api.searchUsers(query);
      this.searchResults.set(results);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }

  public async sendFriendRequest(targetUserId: string): Promise<void> {
    this.isLoading.set(true);
    this.error.set(null);
    try {
      const list = await this.#api.sendFriendRequest(targetUserId);
      this.friends.set(list.friends);
      this.outgoingRequests.set(list.outgoingRequests);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }

  public async respondFriendRequest(requesterUserId: string, accept: boolean): Promise<void> {
    this.isLoading.set(true);
    this.error.set(null);
    try {
      const list = await this.#api.respondFriendRequest(requesterUserId, accept);
      this.friends.set(list.friends);
      this.incomingRequests.set(list.incomingRequests);
    } catch (err) {
      this.error.set(err instanceof Error ? err.message : String(err));
    } finally {
      this.isLoading.set(false);
    }
  }

  public clearSearch(): void {
    this.searchResults.set([]);
  }

  public dismissError(): void {
    this.error.set(null);
  }
}
