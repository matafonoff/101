# Stage 05 — Dashboard and Basic Analytics

## Goal

Implement operational Dashboard and initial analytics read-model clients.

Statistics must come from backend read models.

Do not calculate heavy statistics in frontend from raw events.

## Dashboard Widgets

Required:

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

## Dashboard Behavior

```text
Initial load via request/response.
Live updates via realtime subscription.
Graceful loading state.
Graceful error state.
Permission-aware widgets.
```

## Analytics Sections

Create initial placeholder pages with real client contracts:

```text
Analytics → Users
Analytics → Games
Analytics → Bots
Analytics → Purchases
Analytics → Ads
Analytics → Sources
```

## Charts

Use:

```text
Apache ECharts through he3-chart
```

Required chart types in this stage:

```text
line chart
bar chart
stacked bar
basic heatmap if needed
```

Avoid pie/donut charts unless there is a strong reason.

## Read Models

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

## Required Clients

```text
StatsAdminClient
DashboardAdminClient
AnalyticsAdminClient
```

## Acceptance Criteria

```text
Dashboard route shows real or mocked backend-driven widgets.
Dashboard supports live update abstraction.
Analytics pages exist.
Charts render through he3-chart.
No analytics are calculated from raw game events in frontend.
Stats clients are typed.
```

## Not In Scope

```text
World map
Bot schedule editor
Moderation
Finance deep reports
Advanced BI
```
