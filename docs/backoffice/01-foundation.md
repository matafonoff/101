# Stage 01 — Project Foundation

## Goal

Create the initial Backoffice application foundation.

This stage must produce a working Angular application shell deployable to Firebase Hosting.

Do not implement business features in this stage.

## Scope

### Frontend

Create Angular app:

```text
apps/backoffice
```

Use:

```text
Angular standalone APIs
Angular routing
TailwindCSS
Angular CDK
Firebase Auth dependency
Socket.IO client dependency
ECharts dependency
Protobuf runtime dependency
```

### Suggested structure

```text
apps/backoffice
  └── src/app
      ├── core
      │   ├── auth
      │   ├── config
      │   ├── errors
      │   ├── layout
      │   ├── permissions
      │   └── transport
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
      │   ├── charts
      │   ├── forms
      │   ├── tables
      │   ├── ui
      │   └── utils
      └── app.routes.ts
```

## Required Deliverables

### 1. App shell

Create a minimal shell:

```text
Header
Sidebar
Main content outlet
User menu placeholder
Environment badge placeholder
```

### 2. Routes

Create placeholder lazy routes:

```text
/dashboard
/analytics
/activity
/bots
/monetization
/users
/moderation
/admins
/approval-requests
/audit-log
/settings
```

Default route:

```text
/dashboard
```

Unknown route:

```text
/not-found
```

### 3. Firebase Hosting config

Add Firebase Hosting configuration for Backoffice.

Expected behavior:

```text
SPA fallback to /index.html
Production build output is deployable to Firebase Hosting
```

### 4. Environment config

Create typed runtime config model:

```ts
export interface BackofficeRuntimeConfig {
  readonly production: boolean;
  readonly firebase: FirebaseConfig;
  readonly adminServiceUrl: string;
  readonly appVersion: string;
}
```

Use a config service instead of hardcoding URLs in feature code.

### 5. Basic error handling

Create:

```text
GlobalErrorHandler
ErrorState model
NotificationService placeholder
```

Do not implement complex toast UI yet.

## Acceptance Criteria

```text
App builds successfully.
App starts locally.
TailwindCSS works.
Routes work.
Sidebar navigation works.
Firebase Hosting config exists.
No business API calls are implemented yet.
No direct game server dependency exists.
```

## Not In Scope

```text
Authentication flow
RBAC
Socket.IO protocol
Dashboard data
Real charts
Real tables
Business features
```

## Implementation Notes

Use modern Angular:

```text
standalone components
signal inputs where appropriate
@if / @for template syntax
strict TypeScript
readonly fields where possible
```

All UI selectors created in this stage must use the `he3` prefix if they are reusable components.
