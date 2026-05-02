# Stage 02 — he3 UI Component Library

## Goal

Create the initial reusable `he3` component foundation.

The goal is not to create a complete design system, but to prevent feature code from becoming a pile of one-off Tailwind markup.

## Scope

Create reusable components under:

```text
shared/ui
```

or a separate library if the workspace structure already supports it.

## Component Prefix

```text
he3
```

Examples:

```ts
selector: 'he3-button'
selector: 'he3-card'
selector: 'he3-dialog'
```

## Required Components

### Layout / Structure

```text
he3-card
he3-page-header
he3-section
he3-toolbar
```

### Actions

```text
he3-button
he3-icon-button
he3-confirm-dialog
```

### Forms

```text
he3-input
he3-textarea
he3-select
he3-checkbox
he3-switch
he3-date-range-picker
```

### Feedback

```text
he3-status-badge
he3-empty-state
he3-error-state
he3-loading-state
```

### Data Display

```text
he3-table
he3-data-grid
he3-json-viewer
he3-audit-diff
```

### Charts

```text
he3-chart
```

### Access Control

```text
he3-permission-gate
```

## Requirements

### General

```text
Use TailwindCSS.
Use Angular CDK where appropriate.
Keep public APIs minimal.
Use strict types.
Use readonly where possible.
Use signal inputs where practical.
No business logic inside UI components.
```

### Accessibility

Components must support:

```text
keyboard interaction
focus state
disabled state
aria labels where needed
screen-reader compatible structure where practical
```

### Dialogs

`he3-confirm-dialog` must support:

```text
title
message
confirm label
cancel label
danger mode
optional reason/comment input
loading state
```

Dangerous business actions must use this component or a domain-specific wrapper.

### Tables

`he3-data-grid` must be designed for server-side data:

```text
pagination
sorting
filtering
loading state
empty state
error state
row action slots
```

Do not implement client-only large-data assumptions.

### Charts

`he3-chart` wraps Apache ECharts.

It must support:

```text
options input
loading input
empty state
error state
resize handling
```

## Acceptance Criteria

```text
Reusable he3 components exist.
App shell uses he3 components where reasonable.
No feature-specific business logic is inside he3 components.
he3-chart can render a simple ECharts chart.
he3-data-grid can render mock server-side rows.
he3-confirm-dialog can be opened from a demo route or temporary playground.
```

## Not In Scope

```text
Full design system documentation
Storybook unless already used
Advanced table virtualization
Advanced chart builder
Theme editor
```
