# Stage 14 — Reconnect, Resume, and Failover

## Goal

Implement resilient reconnect and session resume.

## Mobile reconnect

Transport adapter must:

- detect disconnection;
- emit `Disconnected`;
- reconnect with backoff;
- emit `Reconnecting` attempts;
- on connected, call `ResumeSessionRequest`;
- resubscribe to active room;
- request latest room snapshot.

## Session resume

Server handles:

```text
ResumeSessionRequest { session_id }
```

Response:

```text
ResumeSessionResponse {
  user_profile,
  active_room_snapshot?,
  subscriptions_to_restore
}
```

## Runtime session storage

Redis mode:

- sessions stored in Redis with TTL.

Standalone mode:

- sessions stored in memory.

## Room failover with Redis

Flow:

1. Node A owns room claim.
2. Node A dies.
3. Claim TTL expires.
4. Node B claims room.
5. Node B loads snapshot.
6. Client reconnects/resumes.
7. Client gets current snapshot.

## Snapshot policy

For MVP:

```text
Save room snapshot after every accepted command.
```

This avoids needing event replay for MVP.

## Revision conflict

Every room snapshot has `revision`.

Every game command includes `expected_revision`.

If mismatch:

- return `ERROR_CODE_CONFLICT`;
- include current snapshot if practical;
- client refreshes.

## Tests

- reconnect policy emits states;
- resume returns active room;
- stale revision command rejected;
- snapshot loaded by new actor;
- standalone mode documents no failover.

## Done criteria

- client survives temporary disconnect;
- client resumes session;
- Redis failover path exists;
- standalone limitations documented.
