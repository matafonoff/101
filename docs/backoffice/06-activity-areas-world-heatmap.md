# Stage 06 — Activity Areas and World Heatmap

## Goal

Implement Activity Area management and visual world heatmap.

Activity Area is derived from user geography through resolution rules.

## Navigation

```text
Activity
  ├── Areas
  ├── Area Resolution Rules
  ├── World Heatmap
  ├── Schedules
  └── Live Activity
```

This stage covers:

```text
Areas
Area Resolution Rules
World Heatmap
Live Activity basic view
```

Bot schedules are implemented in a later stage.

## ActivityArea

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

## AreaResolutionRule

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

## Resolution Flow

```text
User geo
  → country
  → region
  → city
  → timezone
  → activity area
  → fallback area if needed
```

## World Heatmap

MVP implementation:

```text
ECharts geo/map + world GeoJSON
```

Later, if needed:

```text
Leaflet
```

## ActivityMapPoint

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

## Filters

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

## UI Requirements

### Areas page

```text
server-side table
filter by country
filter by status
create/edit area
disable area
show fallback areas
show timezone
show coordinates
```

### Area Resolution Rules page

```text
server-side table
filter by country/region/city
priority ordering
create/edit rule
disable rule
conflict warning
```

### World Heatmap page

```text
ECharts map
metric selector
period selector
tooltip with area stats
click area/country to filter
legend
loading/empty/error states
```

## Required Clients

```text
ActivityAreasAdminClient
AreaResolutionRulesAdminClient
ActivityMapAdminClient
```

## Acceptance Criteria

```text
Areas can be listed.
Area resolution rules can be listed.
World heatmap renders with backend-provided points.
Filters trigger backend requests.
No frontend raw geo resolution logic beyond display.
Dangerous changes use confirm dialog.
Mutations are prepared for audit/approval.
```

## Not In Scope

```text
Bot schedules
Advanced GIS
Leaflet migration
Auto area generation
```
