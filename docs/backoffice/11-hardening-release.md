# Stage 11 — Hardening, QA, Release

## Goal

Prepare Backoffice for controlled production use.

This stage focuses on safety, reliability, observability, and deployment discipline.

## Security Checklist

```text
Firebase Auth enabled
MFA recommended for owner/admin users
Admin-service verifies Firebase ID Token
Admin-service checks admin status
Admin-service checks permissions for every command
Dangerous actions require confirmation
Dangerous actions require owner approval where configured
All mutations are audited
Sensitive data routes are permission-protected
Finance data is permission-protected
Exports are permission-protected
No direct game server access from Backoffice
No secrets in frontend bundle
```

## Transport Checklist

```text
Socket.IO reconnect works
Token refresh works
Expired session handling works
Structured errors work
Request timeout works
Subscription cleanup works
Page destroy unsubscribes correctly
Encrypted protobuf abstraction is isolated
Feature code does not use raw socket.io
```

## UI Checklist

```text
All tables use server-side pagination
All long-running actions show loading state
All empty states are explicit
All error states are explicit
Dangerous actions require confirmation
Permission-gated menu works
Permission-gated routes work
World heatmap handles empty data
Charts resize correctly
```

## Audit Checklist

Audit these:

```text
admin changes
role changes
permission changes
approval requests
approval decisions
ban/unban
moderation decisions
schedule changes
bot policy changes
activity area changes
ad policy changes
finance-sensitive operations
exports
```

## Testing

Recommended test layers:

```text
unit tests for services
unit tests for permission logic
component tests for he3 components
integration tests for transport client
route guard tests
smoke e2e tests for critical flows
```

Critical flows:

```text
login
dashboard load
permission denied route
user ban flow
report resolve flow
schedule edit flow
approval request flow
owner approval flow
audit log search
ad policy draft edit
```

## Deployment

Firebase Hosting:

```text
SPA fallback configured
production build configured
environment config validated
cache headers reviewed
rollback procedure known
```

Admin-service:

```text
health endpoint
version endpoint
structured logs
request correlation ids
audit persistence
DB migrations
backup strategy
rate limits
```

## Observability

Minimum:

```text
frontend error reporting
admin-service structured logs
transport connection metrics
command duration metrics
failed command metrics
auth failure metrics
permission denial metrics
approval queue metrics
audit write failure alerts
```

## Release Gate

Before production:

```text
Owner can log in.
Non-admin cannot access.
Moderator sees only moderation/user functions.
Analyst sees dashboard/analytics only.
Dangerous action creates approval request.
Owner can approve/reject.
Audit log records the operation.
Dashboard loads.
World heatmap loads.
User ban works.
Report resolve works.
Ad policy draft works.
No frontend route can bypass backend permission checks.
```

## Not In Scope

```text
Full SOC2/ISO compliance package
Advanced SIEM integration
Advanced anomaly detection
Complex multi-region deployment
```
