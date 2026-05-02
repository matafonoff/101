# Stage 02 — Protobuf Schema and Codegen

## Goal

Define the binary protocol used between:

```text
mobile Tauri Rust layer <-> backend Rust server
```

Use protobuf with `prost`.

## Crate

Work in:

```text
/crates/game101-protocol
```

## Proto files

Create:

```text
proto/game101/common.proto
proto/game101/error.proto
proto/game101/user.proto
proto/game101/friend.proto
proto/game101/room.proto
proto/game101/game.proto
proto/game101/envelope.proto
```

## Build setup

Use:

```toml
prost = "0.13"
prost-types = "0.13"

[build-dependencies]
prost-build = "0.13"
```

If the project already uses newer compatible versions, use those.

Create `build.rs` to compile all proto files.

## common.proto

Define:

```proto
syntax = "proto3";
package game101.common;

message UserId { string value = 1; }
message RoomId { string value = 2; }
message GameId { string value = 3; }
message MatchId { string value = 4; }
message CardId { string value = 5; }

message Revision { uint64 value = 1; }

message ServerTime {
  int64 unix_ms = 1;
}

enum Suit {
  SUIT_UNSPECIFIED = 0;
  SUIT_CLUBS = 1;
  SUIT_DIAMONDS = 2;
  SUIT_HEARTS = 3;
  SUIT_SPADES = 4;
}

enum Rank {
  RANK_UNSPECIFIED = 0;
  RANK_SIX = 1;
  RANK_SEVEN = 2;
  RANK_EIGHT = 3;
  RANK_NINE = 4;
  RANK_TEN = 5;
  RANK_JACK = 6;
  RANK_QUEEN = 7;
  RANK_KING = 8;
  RANK_ACE = 9;
}

message Card {
  CardId id = 1;
  Suit suit = 2;
  Rank rank = 3;
}
```

## error.proto

```proto
syntax = "proto3";
package game101.error;

enum ErrorCode {
  ERROR_CODE_UNSPECIFIED = 0;
  ERROR_CODE_UNAUTHORIZED = 1;
  ERROR_CODE_FORBIDDEN = 2;
  ERROR_CODE_NOT_FOUND = 3;
  ERROR_CODE_CONFLICT = 4;
  ERROR_CODE_INVALID_COMMAND = 5;
  ERROR_CODE_INVALID_PHASE = 6;
  ERROR_CODE_ROOM_FULL = 7;
  ERROR_CODE_RATE_LIMITED = 8;
  ERROR_CODE_TRANSPORT_ERROR = 9;
  ERROR_CODE_INTERNAL = 100;
}

message ErrorResponse {
  ErrorCode code = 1;
  string message = 2;
  bool retryable = 3;
}
```

## user.proto

Include:

- guest auth;
- profile;
- search.

Messages:

```proto
message AuthRequest {
  string device_id = 1;
  optional string preferred_username = 2;
  optional string display_name = 3;
}

message AuthResponse {
  string session_id = 1;
  UserProfile profile = 2;
}

message UserProfile {
  game101.common.UserId id = 1;
  string username = 2;
  string display_name = 3;
  UserKind kind = 4;
  optional string avatar_item_id = 5;
}

enum UserKind {
  USER_KIND_UNSPECIFIED = 0;
  USER_KIND_HUMAN = 1;
  USER_KIND_BOT = 2;
}

message SearchUsersRequest {
  string query = 1;
  uint32 limit = 2;
}

message SearchUsersResponse {
  repeated UserProfile users = 1;
}
```

## friend.proto

Messages:

```proto
message SendFriendRequest {
  game101.common.UserId target_user_id = 1;
}

message RespondFriendRequest {
  game101.common.UserId requester_user_id = 1;
  FriendResponse response = 2;
}

enum FriendResponse {
  FRIEND_RESPONSE_UNSPECIFIED = 0;
  FRIEND_RESPONSE_ACCEPT = 1;
  FRIEND_RESPONSE_REJECT = 2;
}

message GetFriendsRequest {}

message FriendListResponse {
  repeated game101.user.UserProfile friends = 1;
  repeated game101.user.UserProfile incoming_requests = 2;
  repeated game101.user.UserProfile outgoing_requests = 3;
}
```

## room.proto

Include:

- create/list/join/leave/subscribe;
- public/private rooms;
- spectators;
- snapshots.

Important: snapshots must not expose other players' hands.

## game.proto

Include:

- game commands;
- public game events;
- event batch.

Draw events for other users must include count only, not card identities.

## envelope.proto

One request envelope and one response envelope:

```proto
message ClientEnvelope {
  string request_id = 1;
  string session_id = 2;
  int64 client_time_ms = 3;

  oneof payload {
    game101.user.AuthRequest auth = 10;
    game101.room.CreateRoomRequest create_room = 20;
    game101.room.ListPublicRoomsRequest list_public_rooms = 21;
    game101.room.JoinRoomRequest join_room = 22;
    game101.room.LeaveRoomRequest leave_room = 23;
    game101.room.SubscribeRoomRequest subscribe_room = 24;
    game101.game.GameCommandRequest game_command = 30;
    game101.user.SearchUsersRequest search_users = 40;
    game101.friend.SendFriendRequest send_friend_request = 41;
    game101.friend.RespondFriendRequest respond_friend_request = 42;
    game101.friend.GetFriendsRequest get_friends = 43;
    HeartbeatRequest heartbeat = 90;
    ResumeSessionRequest resume_session = 91;
  }
}

message ServerEnvelope {
  string request_id = 1;
  string session_id = 2;
  int64 server_time_ms = 3;

  oneof payload {
    game101.user.AuthResponse auth = 10;
    game101.room.RoomSnapshot room_snapshot = 20;
    game101.room.ListPublicRoomsResponse list_public_rooms = 21;
    game101.room.RoomEvent room_event = 22;
    game101.game.GameEventBatch game_events = 30;
    game101.user.SearchUsersResponse search_users = 40;
    game101.friend.FriendListResponse friend_list = 41;
    HeartbeatResponse heartbeat = 90;
    ResumeSessionResponse resume_session = 91;
    game101.error.ErrorResponse error = 100;
  }
}
```

## Tests

Add tests:

- encode/decode `ClientEnvelope`;
- encode/decode `ServerEnvelope`;
- room snapshot roundtrip;
- game command roundtrip;
- game event batch roundtrip;
- unknown fields do not break decoding.

## Done criteria

- Protobuf schema compiles.
- Rust generated modules are exported by `game101-protocol`.
- `cargo test -p game101-protocol` passes.
- No business logic implemented in protocol crate.
