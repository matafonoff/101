import type {
  BotDifficulty,
  CreateRoomRequest,
  FriendList,
  JoinRoomRequest,
  OnlineRoomListItem,
  OnlineRoomSeat,
  OnlineRoomSnapshot,
  OnlineUserProfile,
} from '../models';
import { RoomStatus } from '../models';
import { OnlineApi } from './online.api';

type RuntimeRoomStatus = 'Waiting' | 'ReadyCheck' | 'InGame';

interface RuntimeRoom {
  readonly roomId: string;
  readonly maxPlayers: number;
  hostUserId: string;
  status: RuntimeRoomStatus;
  seats: Array<string | null>;
  spectators: Set<string>;
  revision: number;
  progress: number;
  /** user_id → ready flag; populated during ReadyCheck phase */
  readyMap: Map<string, boolean>;
  readyCheckDeadlineMs?: number;
}

interface RuntimeBot {
  readonly profile: OnlineUserProfile;
  difficulty: BotDifficulty;
}

interface UserBalance {
  recent: boolean[];
  matchesSinceAdjustment: number;
}

interface RuntimeState {
  readonly users: Map<string, OnlineUserProfile>;
  readonly bots: RuntimeBot[];
  readonly rooms: Map<string, RuntimeRoom>;
  readonly friendLinks: Map<string, Set<string>>;
  readonly userBalance: Map<string, UserBalance>;
  lastActivityAt: number;
}

const OFFLINE_BANNER_KEY = 'online.offline.moreInOnline';
const SEAT_CHOICE_REQUIRED_KEY = 'Seat choice required';
const OFFLINE_SESSION_ID = 'offline-session';
const TICK_INTERVAL_MS = 3000;
const IDLE_TICK_SKIP_MS = 120_000;

export const BROWSER_ONLINE_UNSUPPORTED_KEY = OFFLINE_BANNER_KEY;

const BOT_DIFFICULTIES: readonly BotDifficulty[] = ['dummy', 'intermediate', 'pro'] as const;

const runtime: RuntimeState = createRuntime();
let tickerStarted = false;
let runtimeRevision = 0;

const roomSnapshotListeners = new Set<(snapshot: OnlineRoomSnapshot) => void>();
const transportListeners = new Set<(payload: unknown) => void>();

const userSessionByDevice = new Map<string, OnlineUserProfile>();

function createRuntime(): RuntimeState {
  const users = new Map<string, OnlineUserProfile>();
  const bots: RuntimeBot[] = [];
  const rooms = new Map<string, RuntimeRoom>();
  const friendLinks = new Map<string, Set<string>>();
  const userBalance = new Map<string, UserBalance>();

  for (let i = 1; i <= 20; i += 1) {
    const id = `bot-${String(i).padStart(2, '0')}`;
    const profile: OnlineUserProfile = {
      id,
      username: `bot_${String(i).padStart(2, '0')}`,
      displayName: `Bot ${i}`,
      avatarItemId: null,
    };
    users.set(id, profile);
    bots.push({
      profile,
      difficulty: BOT_DIFFICULTIES[Math.floor(Math.random() * BOT_DIFFICULTIES.length)],
    });
  }

  const pickBot = () => bots[Math.floor(Math.random() * bots.length)]?.profile.id ?? bots[0]!.profile.id;
  for (let i = 1; i <= 4; i += 1) {
    const roomId = `offline-room-${i}`;
    const seats = Array.from({ length: 6 }, () => null as string | null);
    const occupied = i <= 2 ? 5 : 3;
    for (let s = 0; s < occupied; s += 1) {
      seats[s] = pickBot();
    }
    const hostUserId = seats.find((seat) => seat !== null) ?? bots[0]!.profile.id;
    rooms.set(roomId, {
      roomId,
      maxPlayers: 6,
      hostUserId,
      status: i <= 2 ? 'InGame' : 'Waiting',
      seats,
      spectators: new Set<string>(),
      revision: 0,
      progress: i <= 2 ? 30 + Math.floor(Math.random() * 40) : 0,
      readyMap: new Map(),
    });
  }

  return { users, bots, rooms, friendLinks, userBalance, lastActivityAt: Date.now() };
}

function nowMs(): number {
  return Date.now();
}

function touchRuntime(): void {
  runtime.lastActivityAt = nowMs();
}

function userFor(userId: string): OnlineUserProfile {
  const user = runtime.users.get(userId);
  if (user) {
    return user;
  }
  const fallback: OnlineUserProfile = {
    id: userId,
    username: userId,
    displayName: userId,
    avatarItemId: null,
  };
  runtime.users.set(userId, fallback);
  return fallback;
}

function difficultyFor(userId: string | null): BotDifficulty | null {
  if (!userId || !userId.startsWith('bot-')) {
    return null;
  }
  return runtime.bots.find((b) => b.profile.id === userId)?.difficulty ?? null;
}

function toSeat(seatIndex: number, seatUserId: string | null, readyMap?: Map<string, boolean>): OnlineRoomSeat {
  const profile = seatUserId ? userFor(seatUserId) : null;
  return {
    seatIndex,
    userId: profile?.id ?? null,
    displayName: profile?.displayName ?? '',
    isBot: Boolean(profile?.id.startsWith('bot-')),
    isSpectator: false,
    difficulty: difficultyFor(seatUserId),
    isReady: seatUserId ? (readyMap?.get(seatUserId) ?? false) : false,
  };
}

/** Align with server `RoomStatus` wire values. */
function roomStatusWire(room: RuntimeRoom): string {
  if (room.status === 'InGame') return RoomStatus.InGame;
  if (room.status === 'ReadyCheck') return RoomStatus.ReadyCheck;
  return RoomStatus.Waiting;
}

function toSnapshot(room: RuntimeRoom): OnlineRoomSnapshot {
  const seats = room.seats.map((seatUserId, idx) => toSeat(idx + 1, seatUserId, room.readyMap));
  return {
    roomId: room.roomId,
    status: roomStatusWire(room),
    seatCount: room.seats.filter((s) => s !== null).length,
    maxPlayers: room.maxPlayers,
    hostUserId: room.hostUserId,
    seats,
    revision: room.revision,
    readyCheckDeadlineMs: room.readyCheckDeadlineMs,
  };
}

function toListItem(room: RuntimeRoom): OnlineRoomListItem {
  const seatCount = room.seats.filter((s) => s !== null).length;
  return {
    roomId: room.roomId,
    hostUserId: room.hostUserId,
    maxPlayers: room.maxPlayers,
    seatCount,
    openSeatCount: room.maxPlayers - seatCount,
    status: roomStatusWire(room),
    seats: room.seats.map((seatUserId, idx) => toSeat(idx + 1, seatUserId, room.readyMap)),
  };
}

function emitRoomSnapshot(room: RuntimeRoom): void {
  const snapshot = toSnapshot(room);
  for (const listener of roomSnapshotListeners) {
    listener(snapshot);
  }
}

function emitTransport(kind: string): void {
  for (const listener of transportListeners) {
    listener({ kind });
  }
}

function ensureOpenSeatForInGame(room: RuntimeRoom): void {
  if (room.status !== 'InGame') {
    return;
  }
  const openCount = room.seats.filter((s) => s === null).length;
  if (openCount > 0) {
    return;
  }
  const targetIdx = room.seats.findIndex((s) => s !== null && s.startsWith('bot-'));
  if (targetIdx >= 0) {
    room.seats[targetIdx] = null;
    room.revision += 1;
  }
}

function randomBotByDifficulty(level: BotDifficulty): RuntimeBot | undefined {
  const candidates = runtime.bots.filter((b) => b.difficulty === level);
  if (candidates.length === 0) {
    return undefined;
  }
  return candidates[Math.floor(Math.random() * candidates.length)];
}

function adjustBotDifficultyForUser(userId: string): void {
  const entry = runtime.userBalance.get(userId);
  if (!entry || entry.recent.length < 8 || entry.matchesSinceAdjustment < 2) {
    return;
  }
  const wins = entry.recent.filter(Boolean).length;
  const winRate = wins / entry.recent.length;
  if (winRate > 0.62) {
    const target = randomBotByDifficulty('dummy') ?? randomBotByDifficulty('intermediate');
    if (target) {
      target.difficulty = target.difficulty === 'dummy' ? 'intermediate' : 'pro';
      entry.matchesSinceAdjustment = 0;
    }
  } else if (winRate < 0.38) {
    const target = randomBotByDifficulty('pro') ?? randomBotByDifficulty('intermediate');
    if (target) {
      target.difficulty = target.difficulty === 'pro' ? 'intermediate' : 'dummy';
      entry.matchesSinceAdjustment = 0;
    }
  }
}

function recordUserResult(userId: string, won: boolean): void {
  const entry = runtime.userBalance.get(userId) ?? { recent: [], matchesSinceAdjustment: 0 };
  entry.recent.push(won);
  if (entry.recent.length > 8) {
    entry.recent.shift();
  }
  entry.matchesSinceAdjustment += 1;
  runtime.userBalance.set(userId, entry);
  adjustBotDifficultyForUser(userId);
}

function resolveRoomMatch(room: RuntimeRoom): void {
  const humanPlayers = room.seats.filter((s): s is string => s !== null && !s.startsWith('bot-'));
  if (humanPlayers.length === 0) {
    room.progress = 0;
    room.status = Math.random() > 0.35 ? 'InGame' : 'Waiting';
    room.revision += 1;
    ensureOpenSeatForInGame(room);
    emitRoomSnapshot(room);
    return;
  }

  for (const userId of humanPlayers) {
    const botLevels = room.seats
      .map((seatId) => difficultyFor(seatId))
      .filter((d): d is BotDifficulty => d !== null);
    const botPower = botLevels.reduce((acc, lvl) => acc + (lvl === 'pro' ? 3 : lvl === 'intermediate' ? 2 : 1), 0);
    const avgPower = botLevels.length > 0 ? botPower / botLevels.length : 2;
    const winChance = Math.min(0.75, Math.max(0.25, 0.62 - (avgPower - 2) * 0.15));
    recordUserResult(userId, Math.random() < winChance);
  }

  room.progress = 0;
  room.status = 'Waiting';
  room.revision += 1;
  emitRoomSnapshot(room);
}

function tickOfflineRuntime(): void {
  if (nowMs() - runtime.lastActivityAt > IDLE_TICK_SKIP_MS) {
    return;
  }
  runtimeRevision += 1;
  for (const room of runtime.rooms.values()) {
    if (room.status === 'InGame') {
      room.progress += 10 + Math.floor(Math.random() * 18);
      if (room.progress >= 100) {
        resolveRoomMatch(room);
      } else {
        ensureOpenSeatForInGame(room);
      }
    } else if (Math.random() > 0.75) {
      room.status = 'InGame';
      room.progress = 5;
      room.revision += 1;
      ensureOpenSeatForInGame(room);
      emitRoomSnapshot(room);
    }
  }
}

function ensureTickerStarted(): void {
  if (tickerStarted) {
    return;
  }
  tickerStarted = true;
  setInterval(() => tickOfflineRuntime(), TICK_INTERVAL_MS);
}

export class BrowserOnlineApi extends OnlineApi {
  #activeRoomId: string | null = null;
  #currentUserId: string | null = null;

  constructor() {
    super();
    ensureTickerStarted();
    emitTransport('simulatedConnected');
  }

  async #ensureUser(): Promise<OnlineUserProfile> {
    if (this.#currentUserId) {
      return userFor(this.#currentUserId);
    }
    const generated = await this.authGuest(`offline-device-${Math.floor(Math.random() * 100_000)}`);
    return generated;
  }

  override connectOnline(_: string): Promise<void> {
    touchRuntime();
    emitTransport('simulatedConnected');
    return Promise.resolve();
  }

  override authGuest(deviceId: string, displayName?: string): Promise<OnlineUserProfile> {
    touchRuntime();
    const existing = userSessionByDevice.get(deviceId);
    if (existing) {
      this.#currentUserId = existing.id;
      return Promise.resolve(existing);
    }
    const suffix = String(Math.floor(Math.random() * 9999)).padStart(4, '0');
    const profile: OnlineUserProfile = {
      id: `guest-${deviceId}-${suffix}`,
      username: `guest_${suffix}`,
      displayName: displayName?.trim() ? displayName.trim() : `Guest ${suffix}`,
      avatarItemId: null,
    };
    runtime.users.set(profile.id, profile);
    userSessionByDevice.set(deviceId, profile);
    this.#currentUserId = profile.id;
    return Promise.resolve(profile);
  }

  override resumeSession(): Promise<{ sessionId: string; resumed: boolean }> {
    touchRuntime();
    return Promise.resolve({ sessionId: OFFLINE_SESSION_ID, resumed: this.#currentUserId !== null });
  }

  override async createRoom(request: CreateRoomRequest): Promise<OnlineRoomSnapshot> {
    touchRuntime();
    const user = await this.#ensureUser();
    const roomId = `offline-user-room-${Math.floor(Math.random() * 999999)}`;
    const maxPlayers = Math.min(6, Math.max(2, request.maxPlayers));
    const seats = Array.from({ length: maxPlayers }, () => null as string | null);
    seats[0] = user.id;
    if (maxPlayers > 2) {
      const fillerBots = runtime.bots.slice(0, Math.min(2, maxPlayers - 1));
      for (let i = 0; i < fillerBots.length; i += 1) {
        seats[i + 1] = fillerBots[i]!.profile.id;
      }
    }
    const room: RuntimeRoom = {
      roomId,
      maxPlayers,
      hostUserId: user.id,
      status: 'Waiting',
      seats,
      spectators: new Set<string>(),
      revision: 0,
      progress: 0,
      readyMap: new Map(),
    };
    runtime.rooms.set(room.roomId, room);
    this.#activeRoomId = room.roomId;
    emitRoomSnapshot(room);
    return toSnapshot(room);
  }

  override listPublicRooms(): Promise<OnlineRoomListItem[]> {
    touchRuntime();
    return Promise.resolve(Array.from(runtime.rooms.values()).map((room) => toListItem(room)));
  }

  override async joinRoom(request: JoinRoomRequest): Promise<OnlineRoomSnapshot> {
    touchRuntime();
    const room = runtime.rooms.get(request.roomId);
    if (!room) {
      return Promise.reject(new Error('Room not found'));
    }
    const user = await this.#ensureUser();
    this.#activeRoomId = room.roomId;

    if (request.asSpectator) {
      room.spectators.add(user.id);
      room.revision += 1;
      emitRoomSnapshot(room);
      return toSnapshot(room);
    }

    if (room.seats.some((seatId) => seatId === user.id)) {
      return toSnapshot(room);
    }

    const openSeatIndices = room.seats
      .map((seatUserId, idx) => (seatUserId === null ? idx + 1 : 0))
      .filter((idx) => idx > 0);

    if (openSeatIndices.length === 0) {
      room.spectators.add(user.id);
      room.revision += 1;
      emitRoomSnapshot(room);
      return toSnapshot(room);
    }

    let chosenSeat = request.seatIndex;
    if (chosenSeat === undefined || chosenSeat === null) {
      if (openSeatIndices.length === 1) {
        chosenSeat = openSeatIndices[0];
      } else {
        return Promise.reject(new Error(SEAT_CHOICE_REQUIRED_KEY));
      }
    }
    if (!openSeatIndices.includes(chosenSeat)) {
      return Promise.reject(new Error('Selected seat is not available'));
    }

    room.seats[chosenSeat - 1] = user.id;
    room.spectators.delete(user.id);
    if (!room.hostUserId || !room.seats.includes(room.hostUserId)) {
      room.hostUserId = user.id;
    }
    room.revision += 1;
    emitRoomSnapshot(room);
    return toSnapshot(room);
  }

  override async leaveRoom(): Promise<void> {
    touchRuntime();
    if (!this.#activeRoomId || !this.#currentUserId) {
      return;
    }
    const room = runtime.rooms.get(this.#activeRoomId);
    if (!room) {
      this.#activeRoomId = null;
      return;
    }
    room.spectators.delete(this.#currentUserId);
    const pos = room.seats.findIndex((seatId) => seatId === this.#currentUserId);
    if (pos >= 0) {
      room.seats[pos] = null;
    }
    if (room.hostUserId === this.#currentUserId) {
      room.hostUserId = room.seats.find((seatId) => seatId !== null) ?? room.hostUserId;
    }
    room.revision += 1;
    ensureOpenSeatForInGame(room);
    emitRoomSnapshot(room);
    this.#activeRoomId = null;
  }

  override async startRoomGame(): Promise<OnlineRoomSnapshot> {
    touchRuntime();
    const user = await this.#ensureUser();
    const roomId = this.#activeRoomId;
    if (!roomId) {
      return Promise.reject(new Error('Not in a room'));
    }
    const room = runtime.rooms.get(roomId);
    if (!room) {
      return Promise.reject(new Error('Room not found'));
    }
    if (room.hostUserId !== user.id) {
      return Promise.reject(new Error('Only the host can start the game'));
    }
    const occupied = room.seats.filter((s) => s !== null).length;
    if (occupied < 2) {
      return Promise.reject(new Error('Need at least two players'));
    }
    if (room.status === 'ReadyCheck' || room.status === 'InGame') {
      return toSnapshot(room);
    }
    // If everyone already confirmed ready during Waiting, start immediately.
    const humanSeats = room.seats.filter((s): s is string => s !== null && !s.startsWith('bot-'));
    const allAlreadyReady = humanSeats.every((s) => room.readyMap.get(s) === true);
    if (allAlreadyReady) {
      room.status = 'InGame';
      room.progress = 5;
      room.readyCheckDeadlineMs = undefined;
      ensureOpenSeatForInGame(room);
      room.revision += 1;
      emitRoomSnapshot(room);
      return toSnapshot(room);
    }
    // Enter ready-check phase: bots are auto-ready, humans keep their existing flags.
    room.status = 'ReadyCheck';
    room.readyCheckDeadlineMs = Date.now() + 30_000;
    for (const seatId of room.seats) {
      if (seatId && seatId.startsWith('bot-')) {
        room.readyMap.set(seatId, true);
      }
    }
    room.revision += 1;
    emitRoomSnapshot(room);
    return toSnapshot(room);
  }

  override async setReady(): Promise<OnlineRoomSnapshot> {
    touchRuntime();
    const user = await this.#ensureUser();
    const roomId = this.#activeRoomId;
    if (!roomId) {
      return Promise.reject(new Error('Not in a room'));
    }
    const room = runtime.rooms.get(roomId);
    if (!room) {
      return Promise.reject(new Error('Room not found'));
    }
    if (room.status !== 'ReadyCheck' && room.status !== 'Waiting') {
      return Promise.reject(new Error('Not in a ready-acceptable phase'));
    }
    room.readyMap.set(user.id, true);
    // Auto-start only during ReadyCheck; in Waiting the host presses Start.
    const allReady = room.seats
      .filter((s): s is string => s !== null)
      .every((s) => room.readyMap.get(s) === true);
    if (allReady && room.status === 'ReadyCheck') {
      room.status = 'InGame';
      room.progress = 5;
      room.readyCheckDeadlineMs = undefined;
      ensureOpenSeatForInGame(room);
    }
    room.revision += 1;
    emitRoomSnapshot(room);
    return toSnapshot(room);
  }

  override playCard(_c: string, _s?: string): Promise<void> {
    touchRuntime();
    return Promise.resolve();
  }

  override drawCard(): Promise<void> {
    touchRuntime();
    return Promise.resolve();
  }

  override endTurn(): Promise<void> {
    touchRuntime();
    return Promise.resolve();
  }

  override confirmNextRound(): Promise<void> {
    touchRuntime();
    return Promise.resolve();
  }

  override async searchUsers(q: string): Promise<OnlineUserProfile[]> {
    touchRuntime();
    const needle = q.trim().toLowerCase();
    if (!needle) {
      return [];
    }
    const user = await this.#ensureUser();
    return Array.from(runtime.users.values())
      .filter((candidate) => candidate.id !== user.id)
      .filter((candidate) => {
        const normalized = `${candidate.username} ${candidate.displayName}`.toLowerCase();
        return normalized.includes(needle);
      })
      .slice(0, 15);
  }

  override async sendFriendRequest(targetUserId: string): Promise<FriendList> {
    touchRuntime();
    const user = await this.#ensureUser();
    const bucket = runtime.friendLinks.get(user.id) ?? new Set<string>();
    bucket.add(targetUserId);
    runtime.friendLinks.set(user.id, bucket);
    return this.getFriends();
  }

  override async respondFriendRequest(requesterUserId: string, accept: boolean): Promise<FriendList> {
    touchRuntime();
    const user = await this.#ensureUser();
    const requesterLinks = runtime.friendLinks.get(requesterUserId) ?? new Set<string>();
    if (accept) {
      requesterLinks.add(user.id);
      runtime.friendLinks.set(requesterUserId, requesterLinks);
      const myLinks = runtime.friendLinks.get(user.id) ?? new Set<string>();
      myLinks.add(requesterUserId);
      runtime.friendLinks.set(user.id, myLinks);
    } else {
      requesterLinks.delete(user.id);
      runtime.friendLinks.set(requesterUserId, requesterLinks);
    }
    return this.getFriends();
  }

  override async getFriends(): Promise<FriendList> {
    touchRuntime();
    const user = await this.#ensureUser();
    const mine = runtime.friendLinks.get(user.id) ?? new Set<string>();
    const friends = Array.from(mine)
      .map((id) => runtime.users.get(id))
      .filter((x): x is OnlineUserProfile => x !== undefined);
    return {
      friends,
      incomingRequests: [],
      outgoingRequests: [],
    };
  }

  override subscribeTransportEvents(onEvent: (payload: unknown) => void): () => void {
    transportListeners.add(onEvent);
    onEvent({ kind: 'simulatedConnected' });
    return () => {
      transportListeners.delete(onEvent);
    };
  }

  override subscribeRoomSnapshots(onSnapshot: (snapshot: OnlineRoomSnapshot) => void): () => void {
    roomSnapshotListeners.add(onSnapshot);
    if (this.#activeRoomId) {
      const room = runtime.rooms.get(this.#activeRoomId);
      if (room) {
        onSnapshot(toSnapshot(room));
      }
    }
    return () => {
      roomSnapshotListeners.delete(onSnapshot);
    };
  }

  override subscribeOnlineGameView(_onView: (view: unknown) => void): () => void {
    // Browser mock does not push game events; game view is always null.
    return () => {};
  }

  static offlineHintKey(): string {
    return OFFLINE_BANNER_KEY;
  }
}
