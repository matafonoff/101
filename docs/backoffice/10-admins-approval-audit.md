# Stage 10 — Admins, Approval Workflow, Audit Log

## Goal

Implement admin management, dangerous action approvals, and audit log UI.

## Navigation

```text
Admins & Access
  ├── Admin Users
  ├── Roles
  ├── Permissions
  └── Approval Requests

Audit Log
```

## Admin Rules

```text
An admin cannot grant permissions they do not have.
An admin cannot assign a role with more permissions than their own effective permission set.
Critical actions require owner role or owner approval.
Owner approval does not replace permission checks.
```

## AdminUser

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

## Approval Workflow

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

Example:

```text
moderator cannot request global bot policy change
admin can request global bot policy change
owner must approve
```

## ApprovalRequest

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

## Critical Actions

Approval should be required for:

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

## AuditLogEntry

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

## Must Audit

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

## UI Requirements

### Admin Users

```text
list admins
invite/add admin
disable admin
change roles
view last activity
view audit activity
```

### Roles / Permissions

```text
list roles
view permissions per role
edit roles if allowed
prevent assigning higher permissions than current admin has
```

### Approval Requests

```text
pending queue
my requests
resolved requests
risk level badges
payload diff
approve
reject with comment
expire handling
```

### Audit Log

```text
server-side table
filter by admin
filter by action
filter by entity type
filter by entity id
filter by date range
view before/after diff
```

## Required Clients

```text
AdminsAdminClient
RolesAdminClient
PermissionsAdminClient
ApprovalRequestsAdminClient
AuditLogAdminClient
```

## Acceptance Criteria

```text
Admins can be listed.
Roles and permissions can be viewed.
Admin changes respect effective permission rules.
Approval queue works.
Owner can approve/reject requests.
Audit log can be searched.
Audit diff can be viewed.
All mutation flows are audit-ready.
```

## Not In Scope

```text
Permify migration
Complex multi-owner quorum
External notifications unless already available
SIEM export
```
