# Stage 13 — Angular Online UI and Stores

## Goal

Add Angular online mode UI and stores without mixing online and local game state.

## Stores

Create:

```text
OnlineConnectionStore
OnlineUserStore
OnlineRoomStore
OnlineGameStore
FriendStore
```

Use Angular signals.

## Connection UI

Show:

- disconnected;
- connecting;
- connected;
- reconnecting;
- failed.

Button:

- connect online;
- disconnect.

## Auth UI

For MVP:

- guest login;
- display current user profile.

## Lobby UI

Screens:

- list public rooms;
- create room;
- join room;
- private invite join later if UI ready.

Create room fields:

- title;
- visibility public/private;
- max players 2–6;
- allow spectators;
- allow bots.

## Room UI

Show:

- players;
- spectators;
- owner;
- max players;
- room phase;
- start game button for owner;
- add bot button if allowed.

## Online game UI

Reuse visual components from local mode where possible.

But do not reuse local store.

OnlineGameStore state comes from server snapshots/events.

User actions:

- play card;
- draw card;
- end turn;
- choose suit for queen.

## Friends UI

MVP:

- search users;
- send friend request;
- view friends;
- accept/reject incoming request.

## Error UX

Show server errors clearly:

- unauthorized;
- conflict/revision mismatch;
- room full;
- invalid command;
- reconnecting.

## Tests

If Angular tests exist:

- connection store handles events;
- room store applies snapshot;
- game store applies event batch;
- friend store calls API.

At minimum:

```bash
npm run build
```

## Done criteria

- user can connect;
- guest auth works;
- user can create/list/join room;
- user can start online game;
- user can play online game;
- local mode still works.
