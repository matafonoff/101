# Stage 04 — Socket.IO + Encrypted Protobuf Transport

## Goal

Create the client-side transport foundation and matching backend protocol contracts.

Socket.IO is only the transport/session layer.

The application protocol is encrypted protobuf.

## Layering

```text
Socket.IO
  └── encrypted binary payload
        └── protobuf envelope
              └── admin command / admin event
```

## Frontend Services

Create:

```text
AdminSocketService
AdminTransportService
AdminRequestClient
RealtimeSubscriptionService
TransportCryptoService
TransportCodecService
```

## Protocol Rules

```text
Every request has message_id.
Every response has correlation_id.
Every command has structured error handling.
Every subscription can be cancelled.
Reconnect must be handled explicitly.
Auth token refresh must be handled.
Transport errors must not crash feature components.
```

## Protobuf Structure

Suggested structure:

```text
proto/
  admin/
    admin_common.proto
    admin_auth.proto
    admin_stats.proto
    admin_users.proto
    admin_bots.proto
    admin_activity.proto
    admin_schedules.proto
    admin_moderation.proto
    admin_monetization.proto
    admin_finance.proto
    admin_approvals.proto
    admin_audit.proto
```

## Envelope

```proto
message AdminEnvelope {
  string message_id = 1;
  string correlation_id = 2;
  int64 timestamp_ms = 3;
  AdminMessageKind kind = 4;
  bytes encrypted_payload = 5;
}
```

After decrypting:

```proto
message AdminPayload {
  AdminMessageType type = 1;
  bytes body = 2;
}
```

## Message Kinds

```text
request
response
event
subscription_start
subscription_stop
error
ack
```

## Error Codes

```text
UNAUTHORIZED
FORBIDDEN
VALIDATION_ERROR
NOT_FOUND
CONFLICT
RATE_LIMITED
INTERNAL_ERROR
```

## Realtime Subscriptions

Initial subscription names:

```text
dashboard_live_stats
online_users
active_games
active_bots
moderation_queue
approval_requests
bot_scheduler_status
ad_statistics
```

## Crypto

This stage should create abstraction boundaries even if final crypto implementation is not completed.

Create interfaces/classes for:

```text
handshake
session key state
encrypt payload
decrypt payload
key rotation placeholder
transport-level failure handling
```

Do not leak crypto details into feature clients.

## Acceptance Criteria

```text
Socket connects to configured admin-service URL.
Firebase ID token is passed during connection/auth.
Request/response abstraction exists.
Subscription abstraction exists.
Structured errors are returned to callers.
Reconnect logic exists.
Feature code does not use raw socket.io directly.
```

## Not In Scope

```text
All domain commands
All protobuf schemas
Production cryptography audit
Dashboard real data
```
