# Stage 09 — Monetization, Ads, Purchases

## Goal

Implement monetization administration: ad policies, ad stats, product/purchase visibility.

Ads must use Ad Opportunity Window logic.

## Core Ad Rule

Ads must not be shown during active gameplay actions.

Safe opportunity windows:

```text
after game end
between rounds
waiting for opponent
lobby / idle states
rewarded bonus flows
```

Starting policy:

```text
show after game end
OR every 5 rounds in long game
OR once per 5 minutes if no ad was shown by other criteria
```

## Navigation

```text
Monetization
  ├── Products
  ├── Purchases
  ├── Ad Policies
  ├── Ad Placements
  └── Ad Statistics
```

## AdPolicy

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

Important default:

```text
allowDuringGame = false
```

## AdOpportunity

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

## AdDecision

```ts
export interface AdDecision {
  readonly shouldShow: boolean;
  readonly placement: 'interstitial' | 'rewarded' | 'banner' | 'none';
  readonly reason: string;
  readonly cooldownRemainingSec?: number;
}
```

## Purchase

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

## Ads Metrics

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

## Purchases Metrics

```text
revenue by day
revenue by product
revenue by group
revenue by source
refunds
failed payments
conversion funnel
```

## UI Requirements

### Ad Policies

```text
list policies
create draft policy
edit draft policy
validate policy
publish policy
archive policy
show risky settings
approval-required marker
```

### Purchases

```text
server-side table
filter by provider
filter by product
filter by status
filter by period
filter by source/campaign
open user profile
```

### Ad Statistics

```text
charts by day
charts by country
charts by source
provider error table
fill-rate chart
```

## Required Clients

```text
MonetizationAdminClient
AdPoliciesAdminClient
AdStatsAdminClient
ProductsAdminClient
PurchasesAdminClient
```

## Permissions

```text
ads.read
ads.policy.write
finance.read
```

## Approval Triggers

Owner approval should be required for:

```text
publishing global ad policy
enabling ads during sensitive flows
reducing minSecondsBetweenAds below safe threshold
increasing maxAdsPerSession above safe threshold
manual finance operation
```

## Acceptance Criteria

```text
Ad policies list works.
Draft ad policy can be created/edited.
Risky policy publish requires approval.
Purchases list works.
Ad statistics charts render.
Finance data is permission-protected.
Ads are modeled through opportunity windows only.
```

## Not In Scope

```text
Ad provider SDK integration inside Backoffice
Manual refund implementation unless explicitly required
Advanced revenue attribution
Advertising spend import
```
