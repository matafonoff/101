# Stage 01 — Workspace and Tauri Setup

## Goal

Create the base project structure for the Game 101 mobile/desktop application with Angular UI, Tauri 2 runtime, Rust game crates, and clean separation between UI and game logic.

## Expected result

At the end of this stage:
- Angular app starts in browser/dev mode;
- Tauri app starts and renders Angular UI;
- Angular can call a Tauri command;
- Rust workspace contains empty `game101-core` and `game101-bots` crates.

## Project layout

Create or adapt:

```text
/apps
  /mobile-tauri
    /src
    /src/app
    /src/styles.scss
    /src-tauri

/crates
  /game101-core
  /game101-bots
```

If an existing workspace convention is present, preserve it, but keep this logical separation.

## Tasks

### 1. Initialize Angular app

Requirements:
- standalone APIs;
- strict TypeScript;
- SCSS;
- no routing complexity yet;
- one root screen component;
- no NgModules.

### 2. Initialize Tauri 2

Inside `/apps/mobile-tauri`, initialize Tauri 2.

Requirements:
- Tauri uses Angular dev server in development;
- Tauri uses Angular production build output in production;
- setup works on desktop first;
- mobile targets are not required now, but configuration should not prevent mobile support.

### 3. Create Rust workspace

At repo root, create or update `Cargo.toml`:

```toml
[workspace]
members = [
  "crates/game101-core",
  "crates/game101-bots",
  "apps/mobile-tauri/src-tauri"
]
resolver = "2"
```

### 4. Create game crates

```bash
cargo new crates/game101-core --lib
cargo new crates/game101-bots --lib
```

`game101-bots` should depend on `game101-core`.

### 5. Add minimal Tauri command

```rust
#[tauri::command]
fn ping() -> String {
    "pong".to_string()
}
```

Register it in the Tauri invoke handler.

### 6. Add Angular bridge service

Create abstract bridge:

```ts
export abstract class NativeBridge {
  public abstract ping(): Promise<string>;
}
```

Provide a concrete implementation using Tauri `invoke`.
Do not call Tauri directly inside components.

### 7. Root UI

Root component should:
- show `Game 101`;
- show button `Ping Rust`;
- show returned `pong`.

## Coding requirements

Angular:
- signals;
- standalone components;
- `ChangeDetectionStrategy.OnPush`;
- keep root simple.

Rust:
- no game rules yet;
- keep command layer separate from future core.

## Verification

Run:

```bash
cargo check
npm run build
```

## Done criteria

- Angular app renders.
- Tauri app renders Angular app.
- Ping command works from UI.
- Rust workspace compiles.
- `game101-core` and `game101-bots` exist.
- No game rules are implemented in this stage.
