export type BotDifficulty = 'dummy' | 'intermediate' | 'pro';

/** Wire values produced by the server's `RoomStatus` protobuf enum (serialised as i32 strings). */
export const RoomStatus = {
  Waiting: '1',
  InGame: '2',
  ReadyCheck: '4',
} as const;

export type RoomStatusWire = (typeof RoomStatus)[keyof typeof RoomStatus];

export interface OnlineRoomSeat {
  readonly seatIndex: number;
  readonly userId: string | null;
  readonly displayName: string;
  readonly isBot: boolean;
  readonly isSpectator: boolean;
  readonly difficulty: BotDifficulty | null;
  readonly isReady: boolean;
}

export interface OnlineRoomSnapshot {
  readonly roomId: string;
  readonly status: string;
  readonly seatCount: number;
  readonly maxPlayers: number;
  readonly hostUserId: string;
  readonly seats: readonly OnlineRoomSeat[];
  /** Server monotonic lobby/runtime revision; used to ignore stale zenoh pushes. */
  readonly revision?: number;
  /** Unix epoch millis when the ready-check phase expires. Present only during ready-check (status '4'). */
  readonly readyCheckDeadlineMs?: number;
}

export interface OnlineRoomListItem {
  readonly roomId: string;
  readonly hostUserId: string;
  readonly maxPlayers: number;
  readonly seatCount: number;
  readonly openSeatCount: number;
  readonly status: string;
  readonly seats?: readonly OnlineRoomSeat[];
}

export interface CreateRoomRequest {
  readonly maxPlayers: number;
  readonly public: boolean;
  readonly password?: string;
}

export interface JoinRoomRequest {
  readonly roomId: string;
  readonly password?: string;
  readonly asSpectator: boolean;
  readonly seatIndex?: number;
}
