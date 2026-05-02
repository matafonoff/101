# Stage 16 — Online MVP Acceptance Checklist

## Goal

Final checklist for online MVP readiness.

## Transport

- [ ] Zenoh is used as the online transport.
- [ ] No WebSocket transport exists.
- [ ] Protobuf envelopes are used.
- [ ] Query/reply works for CRUD-like calls.
- [ ] Pub/sub works for room events.
- [ ] Pub/sub works for user notifications.
- [ ] Reconnect events are surfaced to UI.

## Users and friends

- [ ] Guest auth works.
- [ ] User persists in PostgreSQL.
- [ ] Bot users exist in PostgreSQL.
- [ ] User search works.
- [ ] Friend request works.
- [ ] Friend accept/reject works.
- [ ] Friend list works.

## Rooms

- [ ] Public room can be created.
- [ ] Private room can be created.
- [ ] Public room appears in list.
- [ ] Private room does not appear in public list.
- [ ] Invite token allows private room join.
- [ ] Max players 2–6 enforced.
- [ ] Spectator mode works.

## Online game

- [ ] Server starts game.
- [ ] Server shuffles deck.
- [ ] Server owns all hidden state.
- [ ] Client can play card.
- [ ] Client can draw card.
- [ ] Client can end turn.
- [ ] Queen suit selection works.
- [ ] Special cards work online.
- [ ] Duel chain logic works online.
- [ ] Scoring works online.
- [ ] Elimination works online.
- [ ] Game finishes online.

## Bots

- [ ] Server can add bot to room.
- [ ] Server bot plays valid commands.
- [ ] Bot command goes through same validation.
- [ ] Local bot data is never uploaded.

## Redis / memory

- [ ] Server runs with Redis.
- [ ] Server runs without Redis in standalone memory mode.
- [ ] Room claim works with Redis.
- [ ] Room snapshot saved after command.
- [ ] Room can be restored from snapshot.
- [ ] Standalone limitations documented.

## Security

- [ ] Client never receives deck order.
- [ ] Client never receives other hands.
- [ ] Spectator cannot play.
- [ ] Out-of-turn command rejected.
- [ ] Invalid card rejected.
- [ ] Rate limits exist.

## Build/test commands

Run:

```bash
cargo check --workspace
cargo test --workspace
npm run build
```

Run server in two modes:

```text
PostgreSQL only -> standalone memory mode
PostgreSQL + Redis -> distributed Redis mode
```

## Acceptance definition

Online MVP is accepted when:

```text
Two mobile clients can authenticate through guest auth, connect via zenoh,
enter the same room, play a full server-authoritative game with optional server bots,
disconnect/reconnect, resume the room, and finish the game without hidden-state leaks.
```
