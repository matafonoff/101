# 101 Backoffice — Cursor Context

## 1. Purpose

This document defines the initial architecture, product scope, technical constraints, and implementation direction for the **101 Backoffice** application.

Backoffice is an administrative web application for monitoring, managing, and operating the 101 game platform.

It is not a part of the public game client. It must communicate only with the dedicated backend administrative service.

---

## 2. Core Decisions

```text
Frontend:
  Angular
  TailwindCSS
  Angular CDK
  Own component library

Component prefix:
  he3
  Origin: Helium-3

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

Bot control:
  Policy/schedule-based only
  No direct manual control of individual bots from Backoffice

Activity Area:
  Resolved from user geography through resolution rules

Ads:
  Ad Opportunity Window model
  No ads during active gameplay actions

Audit:
  Every admin action must be audited

Statistics:
  Served from backend read models
  Not calculated in UI from raw events
```

---

## 3. High-Level Architecture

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

Backoffice must not connect directly to the game server.

Correct:

```text
Backoffice SPA
  → Rust Admin Service
      → DB / internal services / read models
```

Incorrect:

```text
Backoffice SPA
  → Game Socket.IO server internals
```

---

## 4. Main Architecture Rules

```text
1. Backoffice is hosted on Firebase Hosting.
2. Firebase Auth is used for identity only.
3. Authorization is handled by Rust admin-service.
4. Phase 1 authorization uses internal RBAC/permissions tables.
5. Phase 2 may move to Permify if authorization rules become complex.
6. UI is Angular + TailwindCSS + Angular CDK + own he3 component library.
7. Charts are implemented with Apache ECharts.
8. World activity heatmap is implemented with ECharts geo/map.
9. Socket.IO is transport/session layer only.
10. Application protocol is encrypted protobuf.
11. Backoffice talks to Rust admin-service, not directly to game server.
12. Activity Area is resolved from user geography.
13. Bot control is policy/schedule-based, not direct manual control.
14. Ads use Ad Opportunity Window logic.
15. Ads are not shown in the middle of active gameplay actions.
16. Dangerous actions require owner role or owner approval.
17. Every admin action is written to audit log.
18. Statistics are served from backend read models, not calculated in UI.
```

---

## 5. Frontend Stack

### Required

- Angular
- TailwindCSS
- Angular CDK
- Apache ECharts
- Firebase Auth client SDK
- Socket.IO client
- Protobuf client runtime
- Own `he3-*` component library

### UI Library Strategy

Use:

```text
Angular CDK + TailwindCSS + own he3 component library
```

Do not use Angular Material as the primary UI library.

Do not build business features directly on top of a heavy third-party UI framework unless explicitly decided later.

Angular CDK should be used for:

- overlay;
- portal;
- dialog foundation;
- focus trap;
- accessibility primitives;
- virtual scroll;
- drag/drop if needed;
- keyboard interactions.

---

## 6. he3 Component Library

Component prefix:

```text
he3
```

Example selectors:

```ts
selector: 'he3-button'
selector: 'he3-data-grid'
selector: 'he3-world-heatmap'
```

Initial component list:

```text
he3-button
he3-icon-button
he3-input
he3-textarea
he3-select
he3-combobox
he3-checkbox
he3-radio
he3-switch
he3-dialog
he3-drawer
he3-popover
he3-tooltip
he3-table
he3-data-grid
he3-status-badge
he3-tabs
he3-card
he3-date-range-picker
he3-confirm-dialog
he3-permission-gate
he3-empty-state
he3-error-state
he3-loading-state
he3-chart
he3-world-heatmap
he3-audit-diff
he3-json-viewer
```

Component requirements:

- TailwindCSS-based styling.
- Minimal public API.
- Signal-based inputs where appropriate.
- ShadowDOM may be used for isolated reusable components where it makes sense.
- Accessibility must not be optional.
- All dangerous actions must use `he3-confirm-dialog` or a domain-specific confirmation component.
- Tables must support server-side pagination, sorting, and filtering.

---

## 7. Angular Project Structure

Suggested structure:

```text
apps/backoffice
  └── src/app
      ├── core
      │   ├── auth
      │   ├── transport
      │   ├── permissions
      │   ├── layout
      │   ├── errors
      │   └── config
      ├── features
      │   ├── dashboard
      │   ├── analytics
      │   ├── activity-areas
      │   ├── bot-schedules
      │   ├── bots
      │   ├── users
      │   ├── moderation
      │   ├── monetization
      │   ├── finance
      │   ├── admins
      │   ├── approval-requests
      │   ├── audit-log
      │   └── settings
      ├── shared
      │   ├── ui
      │   ├── forms
      │   ├── charts
      │   ├── tables
      │   └── utils
      └── app.routes.ts
```

Core services:

```text
AuthService
AdminSessionService
PermissionService
AdminSocketService
AdminTransportService
AdminRequestClient
RealtimeSubscriptionService
AuditClient
NotificationService
ErrorHandlerService
```

Feature clients:

```text
StatsAdminClient
UsersAdminClient
BotsAdminClient
ActivityAreasAdminClient
BotSchedulesAdminClient
ModerationAdminClient
MonetizationAdminClient
FinanceAdminClient
AdminsAdminClient
ApprovalRequestsAdminClient
AuditLogAdminClient
```

---

## 8. Navigation Structure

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

---

## 9. Dashboard

The Dashboard is the operational overview of the platform.

Required widgets:

```text
Online Users
Active Games
Real Users Online
Bots Online
Bots Currently Playing
Bot/Real Ratio
New Users Today
Purchases Today
Revenue Today
Reports Count
Active Areas
Ad Impressions Today
Ad Revenue Today
```

Dashboard should support live updates through realtime subscriptions.

---

## 10. Analytics

### User Analytics

Metrics:

```text
total users
real users
new users by period
DAU / WAU / MAU
retention D1 / D7 / D30
average session duration
games per user
active users by area
active users by country/region/city
active users by hour/day/week
user source attribution
```

### Game Analytics

Metrics:

```text
total games
active games now
finished games
average game duration
win/loss/draw distribution
win rate by user type
win rate by area
win rate by bot profile/group
suspicious win rate anomalies
abandoned games
disconnects
```

### Bot Analytics

Metrics:

```text
bots online now
bots currently playing
bots idle
bot win rate
bot activity by area
bot activity by schedule
bot response latency
bot failure rate
real/bot ratio per area
underfilled/overfilled activity areas
```

### Purchase Analytics

Metrics:

```text
revenue total
revenue by period
purchases count
ARPU
ARPPU
conversion to payer
purchases by product
purchases by product group
refunds
failed payments
source → revenue attribution
```

### Ads Analytics

Metrics:

```text
ad opportunities
ad impressions
fill rate
ad revenue
ads per user
ads per session
average time between ads
skipped ads
failed ads
provider errors
revenue by country
revenue by source
retention impact
```

---

## 11. Charts

Primary charts library:

```text
Apache ECharts
```

Required chart types:

```text
line chart
bar chart
stacked bar
area chart
heatmap
world map
scatter/effectScatter on map
gauge-like KPI cards where needed
```

Avoid unnecessary pie/donut charts unless they provide real operational value.

---

## 12. Activity Areas

Activity Area is an operational area of user activity. It is derived from user geography, but it must not be treated as a raw city/country record.

Activity Area is used for:

```text
grouping users
bot scheduling
bot activity policy
matchmaking balancing
world heatmap
activity analytics
```

### ActivityArea

```ts
export interface ActivityArea {
  readonly id: string;
  readonly name: string;

  readonly countryCode: string;
  readonly regionCode?: string;
  readonly city?: string;

  readonly timezone: string;

  readonly latitude?: number;
  readonly longitude?: number;

  readonly fallbackAreaIds: readonly string[];

  readonly status: 'active' | 'disabled';
}
```

### AreaResolutionRule

```ts
export interface AreaResolutionRule {
  readonly id: string;

  readonly countryCode: string;
  readonly regionCode?: string;
  readonly city?: string;

  readonly areaId: string;
  readonly priority: number;

  readonly status: 'active' | 'disabled';
}
```

Resolution flow:

```text
User geo
  → country
  → region
  → city
  → timezone
  → activity area
  → fallback area if needed
```

---

## 13. World Activity Heatmap

Add screen:

```text
Activity → World Heatmap
```

Purpose:

```text
show where users are concentrated
show real/bot ratio per region
show active games by region
show purchases/revenue by region
show ad revenue by region
show underfilled/overfilled areas
```

MVP implementation:

```text
ECharts geo/map + world GeoJSON
```

Possible later implementation:

```text
Leaflet with tiles, markers, clustering, and layers
```

### ActivityMapPoint

```ts
export interface ActivityMapPoint {
  readonly areaId: string;
  readonly countryCode: string;
  readonly region?: string;
  readonly city?: string;
  readonly latitude: number;
  readonly longitude: number;

  readonly realUsersOnline: number;
  readonly botsOnline: number;
  readonly activeGames: number;
  readonly newUsersToday: number;
  readonly purchasesToday: number;
  readonly revenueToday: number;

  readonly botRealRatio: number;
  readonly activityScore: number;
}
```

Filters:

```text
period
online now / today / week / month
real users
bots
purchases
revenue
bot/real ratio
source/campaign
country
area status
```

---

## 14. Bot Scheduling

Backoffice must not start/stop bots directly. It edits policies and schedules.

Flow:

```text
Admin edits schedule
  → saved as draft
  → validation
  → owner approval if risky
  → publish
  → Bot Orchestrator receives policy update
  → Bot Orchestrator adjusts bot activity
```

### BotActivitySchedule

```ts
export interface BotActivitySchedule {
  readonly id: string;
  readonly areaId: string;
  readonly name: string;
  readonly timezone: string;
  readonly status: 'draft' | 'active' | 'archived';
  readonly weeklyDistribution: readonly BotActivityHourSlot[];
  readonly createdAt: string;
  readonly updatedAt: string;
}
```

### BotActivityHourSlot

```ts
export interface BotActivityHourSlot {
  readonly dayOfWeek: number; // 0-6
  readonly hour: number; // 0-23

  readonly targetOnlineBots: number;
  readonly targetPlayingBots: number;

  readonly minBots: number;
  readonly maxBots: number;

  readonly realUserMultiplier?: number;
}
```

The weekly schedule consists of 168 hour slots per area.

UI requirements:

```text
weekly heatmap editor
graph by day
slot editing
copy schedule between areas
schedule templates
plan/fact comparison
manual lock for selected slots
draft/publish/archive lifecycle
```

---

## 15. Bot Management

### BotProfile

```ts
export interface BotProfile {
  readonly id: string;
  readonly displayName: string;
  readonly gender?: string;
  readonly age?: number;

  readonly primaryLanguage: string;
  readonly supportedLanguages: readonly BotLanguageLevel[];

  readonly activityAreaId: string;
  readonly behaviorProfileId: string;

  readonly status: 'active' | 'disabled' | 'shadow_banned';
}
```

### BotBehaviorProfile

```ts
export interface BotBehaviorProfile {
  readonly id: string;
  readonly name: string;

  readonly aggressionLevel: number;
  readonly friendliness: number;
  readonly skillLevel: number;
  readonly riskTolerance: number;

  readonly responseDelayProfile: string;
  readonly winRateTarget?: number;
}
```

MVP functions:

```text
list bots
filter by area
filter by status
filter by language
view bot statistics
enable/disable bot
assign area
assign behavior profile
view bot game sessions
```

Manual editing of every bot profile is not required for MVP.

---

## 16. User Management

User list and user profile must support operational work.

Required fields:

```text
user id
nickname
email/phone/social id if available
registration date
registration source
area
country/city
status
online status
games count
win rate
purchases
reports
bans
devices
IP history if stored
risk score
```

Actions:

```text
view profile
view game history
view purchases
view reports
temporary ban
permanent ban
unban
warning
mark as suspicious
internal note
```

### UserBan

```ts
export interface UserBan {
  readonly id: string;
  readonly userId: string;

  readonly reason: string;
  readonly type: 'temporary' | 'permanent';

  readonly startsAt: string;
  readonly endsAt?: string;

  readonly createdByAdminId: string;
  readonly createdAt: string;
}
```

---

## 17. Moderation

### PlayerReport

```ts
export interface PlayerReport {
  readonly id: string;

  readonly reporterUserId: string;
  readonly targetUserId: string;

  readonly gameId?: string;
  readonly roomId?: string;

  readonly reason: ReportReason;
  readonly comment?: string;

  readonly status: 'new' | 'in_review' | 'resolved' | 'rejected';

  readonly assignedToAdminId?: string;

  readonly createdAt: string;
  readonly resolvedAt?: string;
}
```

### ReportReason

```ts
export type ReportReason =
  | 'abuse'
  | 'cheating'
  | 'spam'
  | 'inappropriate_name'
  | 'inappropriate_avatar'
  | 'harassment'
  | 'other';
```

Moderation queues:

```text
new
in review
overdue
resolved
rejected
```

Moderation actions:

```text
take in review
reject
resolve
warning
temporary ban
permanent ban
internal note
assign to another moderator
```

---

## 18. Monetization / Ads

Ads are shown only to free users according to Ad Opportunity Window logic.

Starting policy:

```text
show after game end
OR every 5 rounds in long game
OR once per 5 minutes if no ad was shown by other criteria
```

Ads must not be shown during active user actions.

Safe ad opportunity windows:

```text
after game end
between rounds
waiting for opponent
lobby / idle states
rewarded bonus flows
```

### AdPolicy

```ts
export interface AdPolicy {
  readonly id: string;
  readonly name: string;
  readonly status: 'draft' | 'active' | 'archived';

  readonly targetUserSegment: 'free' | 'all' | 'non_payer' | 'custom';

  readonly showAfterGameEnd: boolean;

  readonly longGameRoundInterval: number;
  readonly minSecondsBetweenAds: number;

  readonly allowDuringGame: boolean;
  readonly allowBetweenRounds: boolean;
  readonly allowOnGameEnd: boolean;
  readonly allowInLobby: boolean;

  readonly maxAdsPerSession?: number;
  readonly maxAdsPerDay?: number;

  readonly countries?: readonly string[];
  readonly excludedCountries?: readonly string[];

  readonly createdAt: string;
  readonly updatedAt: string;
}
```

### AdOpportunity

```ts
export interface AdOpportunity {
  readonly userId: string;
  readonly gameId?: string;
  readonly roundNumber?: number;

  readonly reason:
    | 'game_ended'
    | 'round_interval'
    | 'timer'
    | 'lobby_idle'
    | 'rewarded_bonus';

  readonly createdAt: string;
}
```

### AdDecision

```ts
export interface AdDecision {
  readonly shouldShow: boolean;
  readonly placement: 'interstitial' | 'rewarded' | 'banner' | 'none';
  readonly reason: string;
  readonly cooldownRemainingSec?: number;
}
```

Backoffice section:

```text
Monetization
  ├── Ad Policies
  ├── Ad Placements
  ├── Ad Statistics
  └── Revenue
```

---

## 19. Purchases / Finance

### Purchase

```ts
export interface Purchase {
  readonly id: string;
  readonly userId: string;

  readonly provider: 'apple' | 'google' | 'stripe' | 'other';

  readonly productId: string;
  readonly productGroup: string;

  readonly amount: number;
  readonly currency: string;

  readonly status: 'pending' | 'paid' | 'failed' | 'refunded';

  readonly source?: string;
  readonly campaign?: string;

  readonly createdAt: string;
}
```

Finance metrics:

```text
revenue by day
revenue by product
revenue by group
revenue by source
refunds
failed payments
conversion funnel
```

Access to finance data must be permission-protected.

---

## 20. Admin Users

### AdminUser

```ts
export interface AdminUser {
  readonly id: string;
  readonly firebaseUid: string;
  readonly email: string;
  readonly displayName?: string;

  readonly status: 'active' | 'disabled';

  readonly roles: readonly AdminRole[];

  readonly createdAt: string;
  readonly updatedAt: string;
  readonly lastLoginAt?: string;
}
```

Rules:

```text
An admin cannot grant permissions that they do not have.
An admin cannot assign a role with more permissions than their own effective permission set.
Critical operations require owner role or owner approval.
```

---

## 21. RBAC / Permissions

Phase 1:

```text
Use internal roles/permissions tables in Rust admin-service.
```

Phase 2:

```text
Move or extend authorization to Permify if rules become complex.
```

### Permission Examples

```ts
export type Permission =
  | 'dashboard.read'
  | 'stats.read'
  | 'finance.read'
  | 'users.read'
  | 'users.ban'
  | 'users.unban'
  | 'bots.read'
  | 'bots.policy.read'
  | 'bots.policy.write'
  | 'bots.schedule.read'
  | 'bots.schedule.write'
  | 'moderation.read'
  | 'moderation.resolve'
  | 'admins.read'
  | 'admins.write'
  | 'approval.read'
  | 'approval.request'
  | 'approval.approve'
  | 'settings.read'
  | 'settings.write'
  | 'audit.read'
  | 'ads.read'
  | 'ads.policy.write';
```

Recommended roles:

```text
owner
admin
moderator
analyst
support
```

Firebase custom claims may be used only for coarse identity hints, not as the full authorization model.

---

## 22. Approval Workflow

Dangerous operations should create pending approval requests.

Flow:

```text
Admin tries dangerous action
  → system checks whether admin can request this action
  → system creates ApprovalRequest
  → owner receives notification
  → owner approves/rejects
  → action is executed or cancelled
  → audit log is written
```

Owner approval does not replace permission checks.

Example:

```text
moderator cannot request global bot policy change
admin can request global bot policy change
owner must approve
```

### ApprovalRequest

```ts
export interface ApprovalRequest {
  readonly id: string;

  readonly requestedByAdminId: string;
  readonly requiredRole: 'owner';

  readonly status:
    | 'pending'
    | 'approved'
    | 'rejected'
    | 'expired'
    | 'cancelled';

  readonly action: string;
  readonly entityType: string;
  readonly entityId?: string;

  readonly payload: unknown;

  readonly riskLevel: 'medium' | 'high' | 'critical';
  readonly reason: string;

  readonly approvedByAdminId?: string;
  readonly rejectedByAdminId?: string;
  readonly decisionComment?: string;

  readonly createdAt: string;
  readonly expiresAt: string;
  readonly decidedAt?: string;
}
```

Critical examples:

```text
assign owner role
add/delete admin
change permissions
mass ban
permanent ban for high-value/paying user
change global bot policy
change bot policy on large area
change ad policy
disable activity area
mass schedule update
manual financial operation
export sensitive data
```

---

## 23. Audit Log

Audit log is mandatory.

### AuditLogEntry

```ts
export interface AuditLogEntry {
  readonly id: string;

  readonly adminUserId: string;

  readonly action: string;
  readonly entityType: string;
  readonly entityId?: string;

  readonly before?: unknown;
  readonly after?: unknown;

  readonly ip?: string;
  readonly userAgent?: string;

  readonly createdAt: string;
}
```

Must audit:

```text
admin creation
admin disabling
role changes
permission changes
ban/unban
moderation decisions
schedule changes
bot policy changes
activity area changes
ad policy changes
financial manual operations
approval requests
approval decisions
exports of sensitive data
```

Prefer also auditing reads of sensitive data.

---

## 24. Transport Protocol

Socket.IO is used only as transport/session layer.

Application protocol:

```text
encrypted protobuf
```

Layering:

```text
Socket.IO
  └── encrypted binary payload
        └── protobuf envelope
              └── admin command / admin event
```

### AdminEnvelope

```proto
message AdminEnvelope {
  string message_id = 1;
  string correlation_id = 2;
  int64 timestamp_ms = 3;
  AdminMessageKind kind = 4;
  bytes encrypted_payload = 5;
}
```

After decrypting `encrypted_payload`:

```proto
message AdminPayload {
  AdminMessageType type = 1;
  bytes body = 2;
}
```

Message kinds:

```text
request
response
event
subscription_start
subscription_stop
error
ack
```

Error codes:

```text
UNAUTHORIZED
FORBIDDEN
VALIDATION_ERROR
NOT_FOUND
CONFLICT
RATE_LIMITED
INTERNAL_ERROR
```

Realtime subscriptions:

```text
dashboard live stats
online users
active games
active bots
moderation queue
approval requests
bot scheduler status
ad statistics
```

---

## 25. Protobuf Structure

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

Do not mix public game protobuf messages and admin protobuf messages unless there is a deliberate shared `common` schema.

---

## 26. Backend Structure

Suggested Rust service structure:

```text
admin-service
├── auth
├── permissions
├── approvals
├── audit
├── transport
├── protobuf
├── stats
├── users
├── bots
├── activity
├── schedules
├── moderation
├── monetization
├── finance
├── admins
└── config
```

Main responsibilities:

```text
verify Firebase ID Token
resolve AdminUser
check permissions
manage admin sessions
handle encrypted protobuf over Socket.IO
serve stats read models
handle moderation actions
handle user bans
manage bot policies/schedules
manage ad policies
write audit logs
manage approval workflow
```

---

## 27. Statistics Read Models

Do not calculate analytics in UI from raw events.

Correct flow:

```text
game events / purchases / sessions / ads
  → aggregation workers
    → stats read models
      → Backoffice API
```

### UserStatsDaily

```ts
export interface UserStatsDaily {
  readonly date: string;
  readonly areaId?: string;
  readonly source?: string;

  readonly newUsers: number;
  readonly activeUsers: number;
  readonly returningUsers: number;
  readonly payingUsers: number;
}
```

### GameStatsDaily

```ts
export interface GameStatsDaily {
  readonly date: string;
  readonly areaId?: string;

  readonly gamesTotal: number;
  readonly gamesFinished: number;
  readonly gamesAbandoned: number;

  readonly averageDurationSec: number;

  readonly realUserWinRate: number;
  readonly botWinRate: number;
}
```

### BotStatsHourly

```ts
export interface BotStatsHourly {
  readonly datetimeHour: string;
  readonly areaId: string;

  readonly botsOnline: number;
  readonly botsPlaying: number;
  readonly botsIdle: number;

  readonly targetBotsOnline: number;
  readonly targetBotsPlaying: number;
}
```

### PurchaseStatsDaily

```ts
export interface PurchaseStatsDaily {
  readonly date: string;

  readonly productId?: string;
  readonly productGroup?: string;
  readonly source?: string;

  readonly purchasesCount: number;
  readonly revenueAmount: number;
  readonly currency: string;
}
```

---

## 28. MVP Scope

```text
MVP Backoffice
├── Angular + Tailwind shell
├── he3 component foundation
├── Firebase Auth login
├── Rust admin-service
├── Socket.IO encrypted protobuf transport
├── Admin roles/permissions
├── Approval requests for dangerous actions
├── Audit log
├── Dashboard
├── Basic analytics
├── Activity areas
├── Area resolution rules
├── World activity heatmap
├── Bot weekly schedules
├── Bot policies
├── User list/profile
├── Reports moderation
├── Ban/unban
├── Ad policy configuration
├── Basic ad statistics
└── Basic purchases/revenue stats
```

---

## 29. Later Scope

```text
advanced BI
predictive analytics
auto-tuning bot schedules
advanced revenue attribution
advertising spend import
risk scoring
anti-fraud
mass bot generation UI
advanced personality editing
A/B testing
custom report builder
advanced map layers
export center
support ticket system
```

---

## 30. Non-Goals for MVP

Do not implement in MVP unless explicitly requested:

```text
full BI system
complex GIS engine
direct manual bot control
heavy third-party UI kit lock-in
raw-event analytics in frontend
advanced ABAC/ReBAC authorization
advanced anti-fraud
manual financial corrections
custom report builder
```

---

## 31. Open Questions

```text
1. Which database is used by admin-service?
2. Are stats read models stored in the same DB as game data?
3. What exact geo provider is used to resolve user location?
4. How precise can user geography be?
5. What ad provider will be used?
6. Are purchases Apple/Google only, or also Stripe/other?
7. Should admin-service have HTTP endpoints for exports, or only Socket.IO?
8. Should owner approval require one owner or multiple owners?
9. Should sensitive reads be audited from MVP?
10. Should finance be in MVP-1 or MVP-2?
11. Should world heatmap use country-level aggregation first or city/area-level points?
12. Should ad policy be global first, or area/country-specific from the start?
```

---

## 32. Implementation Notes for Cursor

When generating code:

```text
Use Angular standalone APIs.
Use Angular signal APIs where practical.
Use @if/@for syntax in templates.
Use TailwindCSS utilities.
Use Angular CDK for low-level UI behavior.
Use he3 component prefix.
Keep public API minimal.
Use readonly where possible.
Do not bypass permission checks in UI.
Do not trust UI permissions on backend.
All dangerous actions require confirmation.
All dangerous backend actions must be audited.
All backend admin commands must check permissions.
Use server-side pagination/sorting/filtering for tables.
Do not calculate heavy statistics in frontend.
```

TypeScript style:

```text
Prefer readonly fields.
Prefer strict types.
Avoid any.
Use discriminated unions where practical.
Use explicit error states.
Use typed API clients.
Use small focused services.
Use feature-level clients over global god-services.
```

Rust backend style:

```text
Validate every incoming command.
Authenticate before decrypting domain payload if protocol allows.
Authorize after resolving admin identity and before executing command.
Return structured errors.
Never expose internal DB details to UI.
Write audit log for every mutation.
For approval-required actions, do not execute immediately.
Use idempotency/correlation IDs for commands where appropriate.
```
