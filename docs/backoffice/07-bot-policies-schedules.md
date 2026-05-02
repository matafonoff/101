# Stage 07 — Bot Policies and Schedules

## Goal

Implement policy-based bot management and weekly schedule editor.

Backoffice must not directly start or stop individual bots.

## Core Rule

```text
Backoffice changes policy/schedule.
Bot Orchestrator applies the policy.
```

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

## Navigation

```text
Bots
  ├── Bot Profiles
  ├── Behavior Profiles
  ├── Policies
  └── Bot Sessions

Activity
  └── Schedules
```

## BotActivitySchedule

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

## BotActivityHourSlot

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

A weekly schedule has 168 slots per area.

## BotProfile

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

## BotBehaviorProfile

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

## Schedule UI Requirements

```text
weekly heatmap editor
day/hour grid
slot edit panel
copy schedule between areas
schedule templates
plan/fact comparison
manual lock for selected slots
draft/publish/archive lifecycle
validation warnings
approval-required marker
```

## Bot Profiles MVP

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

Manual editing of every bot personality is not required for MVP.

## Required Clients

```text
BotSchedulesAdminClient
BotsAdminClient
BotPoliciesAdminClient
BotBehaviorProfilesAdminClient
```

## Approval Triggers

Owner approval should be required for:

```text
global bot policy changes
large area policy changes
mass schedule updates
disabling many bots
high-risk win-rate target changes
```

## Acceptance Criteria

```text
Schedules can be listed by area.
Schedule heatmap renders 168 slots.
Draft schedule can be edited.
Schedule can be submitted for publish.
Risky publish creates approval request or marks approval required.
Bot profiles can be listed and filtered.
Bot behavior profiles can be listed.
No direct start/stop bot command exists in UI.
```

## Not In Scope

```text
AI auto-tuning
Mass bot generation
Full bot personality editor
Direct individual bot control
```
