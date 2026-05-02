# Stage 03 — Firebase Auth, Admin Session, RBAC

## Goal

Add authentication and initial authorization model.

Firebase Auth is used for identity. Rust admin-service owns authorization.

## Scope

### Frontend

Implement:

```text
Login page
Firebase Auth integration
Authenticated shell
Route guards
Current admin session loading
Permission service
Permission-gated menu items
Permission-gated UI blocks
```

### Backend Interface Placeholder

Define client-side contracts for admin session:

```ts
export interface AdminSession {
  readonly adminUser: AdminUser;
  readonly permissions: readonly Permission[];
  readonly roles: readonly string[];
}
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

## Permissions

Initial permission union:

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

## Roles

Recommended roles:

```text
owner
admin
moderator
analyst
support
```

## Rules

```text
Firebase custom claims are not the full authorization model.
UI permission checks are UX only.
Backend must check every command.
An admin cannot grant permissions they do not have.
An admin cannot assign a role with more permissions than their own effective permission set.
Critical actions require owner role or owner approval.
```

## Frontend Services

Create:

```text
AuthService
AdminSessionService
PermissionService
AuthGuard
PermissionGuard
```

## Permission Gate

Implement or connect:

```text
he3-permission-gate
```

Expected usage:

```html
<he3-permission-gate permission="users.ban">
  ...
</he3-permission-gate>
```

## Acceptance Criteria

```text
Unauthenticated user sees login page.
Authenticated user sees shell.
Current admin session is loaded from admin-service client abstraction.
Menu items are filtered by permissions.
Routes are protected by permission guards.
UI never assumes permission checks are security.
```

## Not In Scope

```text
Permify integration
Owner approval workflow
Admin management UI
Audit log UI
```
