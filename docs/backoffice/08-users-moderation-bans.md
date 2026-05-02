# Stage 08 — Users, Moderation, Bans

## Goal

Implement user management, report moderation, and ban/unban workflows.

## Navigation

```text
Users
  ├── Users List
  ├── User Profile
  ├── Bans
  └── Suspicious Users

Moderation
  ├── Reports Queue
  ├── In Review
  └── Resolved
```

## User Management Requirements

User list fields:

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

## UserBan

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

## Moderation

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

## Moderation Queues

```text
new
in review
overdue
resolved
rejected
```

## Moderation Actions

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

## UI Requirements

### Users List

```text
server-side pagination
server-side filtering
server-side sorting
quick search
status filter
area filter
source filter
risk filter
```

### User Profile

```text
identity summary
status
online state
area
registration source
game statistics
purchases summary
reports summary
ban history
internal notes
danger zone actions
```

### Report Card

```text
reporter
target user
game/room context
reason
comment
previous reports
previous punishments
moderation action panel
```

## Required Clients

```text
UsersAdminClient
ModerationAdminClient
BansAdminClient
UserNotesAdminClient
```

## Permissions

```text
users.read
users.ban
users.unban
moderation.read
moderation.resolve
```

## Approval Triggers

Owner approval may be required for:

```text
permanent ban of high-value/paying user
mass bans
unban after owner-approved ban
```

## Acceptance Criteria

```text
Users list works with server-side table.
User profile page works.
Reports queue works.
Moderator can take a report in review.
Moderator can resolve/reject report.
Temporary ban flow works.
Permanent ban flow works with confirmation and reason.
All mutations are audit-ready.
```

## Not In Scope

```text
Full anti-fraud
Automated moderation AI
Support ticket system
Complex risk scoring
```
