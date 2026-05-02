import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

import type {
  CreateRoomRequest,
  FriendList,
  JoinRoomRequest,
  OnlineRoomListItem,
  OnlineRoomSeat,
  OnlineRoomSnapshot,
  OnlineUserProfile,
} from '../models';
import { OnlineApi } from './online.api';

// ── Wire types matching Rust camelCase DTOs ───────────────────────────────────

interface UserProfileWire {
  readonly id: string;
  readonly username: string;
  readonly displayName: string;
  readonly avatarItemId: string | null;
}

interface RoomSnapshotWire {
  readonly roomId: string;
  readonly status: string;
  readonly seatCount: number;
  readonly maxPlayers?: number;
  readonly hostUserId: string;
  readonly seats?: readonly RoomSeatWire[];
  readonly revision?: number;
  readonly readyCheckDeadlineMs?: number | null;
}

interface RoomListItemWire {
  readonly roomId: string;
  readonly hostUserId: string;
  readonly maxPlayers: number;
  readonly seatCount: number;
  readonly openSeatCount?: number;
  readonly status: string;
  readonly seats?: readonly RoomSeatWire[];
}

interface RoomSeatWire {
  readonly seatIndex: number;
  readonly userId: string | null;
  readonly displayName: string;
  readonly isBot: boolean;
  readonly isSpectator: boolean;
  readonly difficulty: 'dummy' | 'intermediate' | 'pro' | null;
  readonly isReady?: boolean;
}

interface FriendListWire {
  readonly friends: readonly UserProfileWire[];
  readonly incomingRequests: readonly UserProfileWire[];
  readonly outgoingRequests: readonly UserProfileWire[];
}

// ── Mapping ───────────────────────────────────────────────────────────────────

const mapProfile = (w: UserProfileWire): OnlineUserProfile => ({
  id: w.id,
  username: w.username,
  displayName: w.displayName,
  avatarItemId: w.avatarItemId ?? null,
});

const mapSnapshot = (w: RoomSnapshotWire): OnlineRoomSnapshot => {
  const maxPlayers = w.maxPlayers ?? Math.max(w.seatCount, 2);
  const seats: readonly OnlineRoomSeat[] =
    w.seats && w.seats.length > 0
      ? w.seats.map((s) => ({
          seatIndex: s.seatIndex,
          userId: s.userId ?? null,
          displayName: s.displayName,
          isBot: s.isBot,
          isSpectator: s.isSpectator,
          difficulty: s.difficulty ?? null,
          isReady: s.isReady ?? false,
        }))
      : Array.from({ length: maxPlayers }, (_, idx) => ({
          seatIndex: idx + 1,
          userId: idx < w.seatCount ? `seat-${idx + 1}` : null,
          displayName: idx < w.seatCount ? `Seat ${idx + 1}` : '',
          isBot: false,
          isSpectator: false,
          difficulty: null,
          isReady: false,
        }));
  return {
    roomId: w.roomId,
    status: w.status,
    seatCount: w.seatCount,
    maxPlayers,
    hostUserId: w.hostUserId,
    seats,
    revision: w.revision ?? 0,
    readyCheckDeadlineMs: w.readyCheckDeadlineMs ?? undefined,
  };
};

const mapListItem = (w: RoomListItemWire): OnlineRoomListItem => ({
  roomId: w.roomId,
  hostUserId: w.hostUserId,
  maxPlayers: w.maxPlayers,
  seatCount: w.seatCount,
  openSeatCount: w.openSeatCount ?? Math.max(0, w.maxPlayers - w.seatCount),
  status: w.status,
  seats: w.seats?.map((s) => ({
    seatIndex: s.seatIndex,
    userId: s.userId ?? null,
    displayName: s.displayName,
    isBot: s.isBot,
    isSpectator: s.isSpectator,
    difficulty: s.difficulty ?? null,
    isReady: s.isReady ?? false,
  })),
});

const mapFriendList = (w: FriendListWire): FriendList => ({
  friends: w.friends.map(mapProfile),
  incomingRequests: w.incomingRequests.map(mapProfile),
  outgoingRequests: w.outgoingRequests.map(mapProfile),
});

// ── Implementation ────────────────────────────────────────────────────────────

export class TauriOnlineApi extends OnlineApi {
  override async connectOnline(serverAddress: string): Promise<void> {
    await invoke('connect_online', { locators: serverAddress ? [serverAddress] : [] });
  }

  override async authGuest(deviceId: string, displayName?: string): Promise<OnlineUserProfile> {
    const wire = await invoke<UserProfileWire>('auth_guest', {
      request: { deviceId, preferredUsername: null, displayName: displayName ?? null },
    });
    return mapProfile(wire);
  }

  override async resumeSession(): Promise<{ sessionId: string; resumed: boolean }> {
    return invoke('resume_online_session');
  }

  override async createRoom(request: CreateRoomRequest): Promise<OnlineRoomSnapshot> {
    const wire = await invoke<RoomSnapshotWire>('create_online_room', {
      request: {
        maxPlayers: request.maxPlayers,
        public: request.public,
        password: request.password ?? null,
      },
    });
    return mapSnapshot(wire);
  }

  override async listPublicRooms(): Promise<OnlineRoomListItem[]> {
    const wires = await invoke<RoomListItemWire[]>('list_public_rooms');
    return wires.map(mapListItem);
  }

  override async joinRoom(request: JoinRoomRequest): Promise<OnlineRoomSnapshot> {
    const wire = await invoke<RoomSnapshotWire>('join_online_room', {
      request: {
        roomId: request.roomId,
        password: request.password ?? null,
        asSpectator: request.asSpectator,
        seatIndex: request.seatIndex ?? null,
      },
    });
    return mapSnapshot(wire);
  }

  override async leaveRoom(): Promise<void> {
    await invoke('leave_online_room');
  }

  override async startRoomGame(): Promise<OnlineRoomSnapshot> {
    const wire = await invoke<RoomSnapshotWire>('start_online_room_game');
    return mapSnapshot(wire);
  }

  override async setReady(): Promise<OnlineRoomSnapshot> {
    const wire = await invoke<RoomSnapshotWire>('set_ready_online');
    return mapSnapshot(wire);
  }

  override async playCard(cardId: string, declaredSuit?: string): Promise<void> {
    await invoke('online_play_card', { cardId, declaredSuit: declaredSuit ?? null });
  }

  override async drawCard(): Promise<void> {
    await invoke('online_draw_card');
  }

  override async endTurn(): Promise<void> {
    await invoke('online_end_turn');
  }

  override async confirmNextRound(): Promise<void> {
    await invoke('online_confirm_next_round');
  }

  override async searchUsers(query: string, limit = 10): Promise<OnlineUserProfile[]> {
    const wires = await invoke<UserProfileWire[]>('search_users', { query, limit });
    return wires.map(mapProfile);
  }

  override async sendFriendRequest(targetUserId: string): Promise<FriendList> {
    const wire = await invoke<FriendListWire>('send_friend_request', { targetUserId });
    return mapFriendList(wire);
  }

  override async respondFriendRequest(
    requesterUserId: string,
    accept: boolean,
  ): Promise<FriendList> {
    const wire = await invoke<FriendListWire>('respond_friend_request', {
      requesterUserId,
      accept,
    });
    return mapFriendList(wire);
  }

  override async getFriends(): Promise<FriendList> {
    const wire = await invoke<FriendListWire>('get_friends');
    return mapFriendList(wire);
  }

  override subscribeTransportEvents(onEvent: (payload: unknown) => void): () => void {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen<unknown>('online-transport-event', (ev) => onEvent(ev.payload)).then((fn) => {
      if (disposed) { fn(); return; }
      unlisten = fn;
    });
    return () => { disposed = true; unlisten?.(); };
  }

  override subscribeRoomSnapshots(onSnapshot: (snapshot: OnlineRoomSnapshot) => void): () => void {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen<RoomSnapshotWire>('online-room-snapshot', (ev) => {
      onSnapshot(mapSnapshot(ev.payload));
    }).then((fn) => {
      if (disposed) { fn(); return; }
      unlisten = fn;
    });
    return () => { disposed = true; unlisten?.(); };
  }

  override subscribeUserInbox(onNotification: (bytes: number[]) => void): () => void {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen<number[]>('online-user-notification', (ev) => onNotification(ev.payload)).then((fn) => {
      if (disposed) { fn(); return; }
      unlisten = fn;
    });
    return () => { disposed = true; unlisten?.(); };
  }

  override subscribeOnlineGameView(onView: (view: unknown) => void): () => void {
    let unlisten: (() => void) | undefined;
    let disposed = false;
    void listen<unknown>('online-game-events', (ev) => onView(ev.payload)).then((fn) => {
      if (disposed) { fn(); return; }
      unlisten = fn;
    });
    return () => { disposed = true; unlisten?.(); };
  }
}
