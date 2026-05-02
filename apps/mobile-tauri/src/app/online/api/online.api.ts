import type {
  CreateRoomRequest,
  FriendList,
  JoinRoomRequest,
  OnlineRoomListItem,
  OnlineRoomSnapshot,
  OnlineUserProfile,
} from '../models';

/**
 * Typed contract over the Tauri online commands.
 * Components and stores depend on this abstraction only.
 */
export abstract class OnlineApi {
  abstract connectOnline(serverAddress: string): Promise<void>;

  abstract authGuest(deviceId: string, displayName?: string): Promise<OnlineUserProfile>;
  abstract resumeSession(): Promise<{ sessionId: string; resumed: boolean }>;

  abstract createRoom(request: CreateRoomRequest): Promise<OnlineRoomSnapshot>;
  abstract listPublicRooms(): Promise<OnlineRoomListItem[]>;
  abstract joinRoom(request: JoinRoomRequest): Promise<OnlineRoomSnapshot>;
  abstract leaveRoom(): Promise<void>;
  /** Host starts the match when the room is waiting and at least two players are seated. */
  abstract startRoomGame(): Promise<OnlineRoomSnapshot>;

  /** Player confirms readiness during the ready-check phase. */
  abstract setReady(): Promise<OnlineRoomSnapshot>;

  abstract playCard(cardId: string, declaredSuit?: string): Promise<void>;
  abstract drawCard(): Promise<void>;
  abstract endTurn(): Promise<void>;
  /** Signal readiness to start the next round after a round ends. */
  abstract confirmNextRound(): Promise<void>;

  abstract searchUsers(query: string, limit?: number): Promise<OnlineUserProfile[]>;
  abstract sendFriendRequest(targetUserId: string): Promise<FriendList>;
  abstract respondFriendRequest(requesterUserId: string, accept: boolean): Promise<FriendList>;
  abstract getFriends(): Promise<FriendList>;

  /** Subscribe to Tauri transport events. Returns unlisten fn. */
  subscribeTransportEvents(_onEvent: (payload: unknown) => void): () => void {
    return () => {};
  }

  /**
   * Subscribe to room snapshot pushes (Tauri decodes zenoh → JSON before emit).
   * Returns unlisten fn.
   */
  subscribeRoomSnapshots(_onSnapshot: (snapshot: OnlineRoomSnapshot) => void): () => void {
    return () => {};
  }

  /** Subscribe to user inbox push events from zenoh. Returns unlisten fn. */
  subscribeUserInbox(_onNotification: (bytes: number[]) => void): () => void {
    return () => {};
  }

  /**
   * Subscribe to online game view updates (emitted by Tauri after applying server GameEventBatch).
   * The payload matches the `LocalGameViewModel` shape so the existing game board can render it.
   * Returns unlisten fn.
   */
  subscribeOnlineGameView(_onView: (view: unknown) => void): () => void {
    return () => {};
  }
}
