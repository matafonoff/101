# Stage 00 — Global Context

## Purpose

Build the Backoffice for the 101 game platform.

Backoffice is an administrative web application for monitoring, managing, moderating, and operating the game.

It is not a public client and must not connect directly to the game server.

## Fixed Decisions

```text
Frontend:
  Angular
  TailwindCSS
  Angular CDK
  Own component library

Component prefix:
  he3

Charts:
  Apache ECharts

Maps:
  MVP: ECharts geo/map world heatmap
  Later if needed: Leaflet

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

Activity Area:
  Resolved from user geography through area resolution rules

Bot control:
  Policy/schedule-based only
  No direct manual bot control

Ads:
  Ad Opportunity Window model
  No ads during active gameplay actions

Audit:
  Every admin action must be audited

Statistics:
  Served from backend read models
  Not calculated in UI from raw events
```

## High-Level Architecture

```text
Firebase Hosting
  └── Backoffice Angular SPA
        └── Firebase Auth
              └── Firebase ID Token
                    └── Rust Admin Service
                          ├── Socket.IO server
                          ├── encrypted protobuf protocol
                          ├── Firebase token verification
                          ├── admin session management
                          ├── RBAC/permissions
                          ├── approval workflow
                          ├── audit log
                          ├── stats read models
                          ├── bot policy API
                          ├── moderation API
                          ├── monetization API
                          └── database access
```

## Non-Negotiable Rules

```text
1. Backoffice talks only to Rust admin-service.
2. Backoffice must not call game server internals directly.
3. Firebase Auth is identity provider only.
4. Authorization is backend-owned.
5. UI permissions are only UX, not security.
6. Socket.IO is transport/session only.
7. Encrypted protobuf is the application protocol.
8. Dangerous actions require owner role or owner approval.
9. Every mutation is audited.
10. Statistics come from read models.
```

## Target Navigation

```text
Backoffice
├── Dashboard
├── Analytics
│   ├── Users
│   ├── Games
│   ├── Bots
│   ├── Purchases
│   ├── Ads
│   └── Sources
├── Activity
│   ├── Areas
│   ├── Area Resolution Rules
│   ├── World Heatmap
│   ├── Schedules
│   └── Live Activity
├── Bots
│   ├── Bot Profiles
│   ├── Behavior Profiles
│   ├── Policies
│   └── Bot Sessions
├── Monetization
│   ├── Products
│   ├── Purchases
│   ├── Ad Policies
│   ├── Ad Placements
│   └── Ad Statistics
├── Users
│   ├── Users List
│   ├── User Profile
│   ├── Bans
│   └── Suspicious Users
├── Moderation
│   ├── Reports Queue
│   ├── In Review
│   └── Resolved
├── Admins & Access
│   ├── Admin Users
│   ├── Roles
│   ├── Permissions
│   └── Approval Requests
├── Audit Log
└── Settings
```
