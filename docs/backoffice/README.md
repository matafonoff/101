# 101 Backoffice — Implementation Plan

This folder contains staged Cursor context files for implementing the 101 Backoffice.

Each stage is intentionally isolated into a separate Markdown file. Use them sequentially with Cursor.

## Recommended order

```text
00-context.md
01-foundation.md
02-he3-ui-library.md
03-auth-rbac-permissions.md
04-transport-protobuf-socketio.md
05-dashboard-analytics.md
06-activity-areas-world-heatmap.md
07-bot-policies-schedules.md
08-users-moderation-bans.md
09-monetization-ads-purchases.md
10-admins-approval-audit.md
11-hardening-release.md
```

## Core decisions

```text
Frontend:
  Angular
  TailwindCSS
  Angular CDK
  Own he3 component library

Charts:
  Apache ECharts

Hosting:
  Firebase Hosting

Authentication:
  Firebase Auth

Authorization:
  Phase 1: internal RBAC/permissions in Rust admin-service
  Phase 2: Permify if rules become complex

Backend:
  Rust admin-service

Transport:
  Socket.IO as transport/session layer
  Encrypted protobuf as application protocol

Bot control:
  Policy/schedule-based only

Ads:
  Ad Opportunity Window model
```

## How to use with Cursor

For each stage:

1. Open the corresponding Markdown file.
2. Ask Cursor to implement only that stage.
3. Do not allow it to jump into later stages.
4. After implementation, run checks/tests.
5. Commit.
6. Move to the next stage.

## Commit strategy

Suggested commit prefix:

```text
backoffice(stage-N): ...
```

Example:

```text
backoffice(stage-1): add Angular shell and Firebase hosting config
```
