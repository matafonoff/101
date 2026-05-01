# Game 101

A mobile/desktop card game based on Siberian "101" rules — a Crazy-Eights /
Mau-Mau / Uno cousin played with a 36-card deck, with point scoring, queen
suit-declarations, and player elimination at 102 points.

This repository contains the **first local-only playable build**: one human
seat against 1–5 bots, no networking. The architecture is split between a
pure Rust game engine, a Rust bot crate, a Tauri 2 shell, and an Angular UI,
so the core stays independent and ready for a future authoritative server.

If you just want to run it, jump to [Run the app](#run-the-app). Detailed
play-tester notes live in [`docs/local-playable.md`](docs/local-playable.md).

## What's in this repo

```text
.
├── Cargo.toml                       # Rust workspace root
├── apps/
│   └── mobile-tauri/                # Angular UI + Tauri 2 shell
│       ├── src/                     # Angular app (standalone components, signals)
│       └── src-tauri/               # Tauri Rust shell (game101-tauri crate)
├── crates/
│   ├── game101-core/                # Pure game engine (no UI, no Tauri)
│   └── game101-bots/                # Bot strategies + 1000-seed simulation suite
└── docs/                            # Stage specs and live design notes
```

| Layer | Crate / package | Role |
|-------|-----------------|------|
| Engine | [`crates/game101-core`](crates/game101-core) | Cards, rules, command/event sourcing, scoring, `validate_state` |
| Bots | [`crates/game101-bots`](crates/game101-bots) | `Dummy` / `Intermediate` / `Pro` strategies + external memory |
| Shell | [`apps/mobile-tauri/src-tauri`](apps/mobile-tauri/src-tauri) | Tauri 2 commands, runtime, DTO mapping, logging |
| UI | [`apps/mobile-tauri/src/app`](apps/mobile-tauri/src/app) | Angular store and components (signals, OnPush, BEM SCSS) |

The Rust core is the source of truth for every rule. Angular and the Tauri
layer never duplicate game logic; they only translate to/from DTOs.

## Tech stack

- **Rust 2021/2024 edition**, MSRV 1.77.2 (verified with rustc ≥ 1.91).
- **Tauri 2** (`tauri-plugin-log`, `serde`, `rand`, `uuid`).
- **Angular 21** (standalone APIs, signals, `ChangeDetectionStrategy.OnPush`).
- **TypeScript 5.9 strict**, **SCSS** with **BEM**.
- **Vitest 4** + **jsdom** for Angular unit tests.

## Prerequisites

You need each of these locally before running anything:

1. **Rust toolchain** — install via [rustup](https://rustup.rs):

   ```bash
   curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
   rustup default stable
   ```

   Confirm: `rustc --version` (≥ 1.77.2 required, latest stable recommended).

2. **Node.js 20 LTS or newer + npm**. The repo is tested with Node 24
   and npm 11 (`packageManager` in `package.json` pins npm 11.6.2).

3. **Tauri 2 system prerequisites** — see the official guide:  
   <https://tauri.app/start/prerequisites/>

   - **macOS**: Xcode Command Line Tools (`xcode-select --install`).
   - **Linux**: `webkit2gtk-4.1`, `libssl-dev`, `libayatana-appindicator3-dev`,
     `librsvg2-dev`, `build-essential`, `curl`, `wget`, `file`. Distro-specific
     package names are listed in the link above.
   - **Windows**: WebView2 (preinstalled on Win 11), MSVC C++ build tools.

4. **(Mobile only, optional)** Android Studio / Xcode if you want to target
   `tauri android dev` or `tauri ios dev`. Desktop is fully supported without
   them.

## Getting started

```bash
# Clone
git clone <repo-url> game101 && cd game101

# Install npm dependencies for the UI / Tauri CLI
cd apps/mobile-tauri
npm install
cd ../..
```

Cargo will fetch Rust dependencies on first build (`cargo build`,
`cargo test`, etc.).

## Run the app

### Desktop dev shell (recommended)

Hot-reload Angular, embedded in a Tauri window:

```bash
cd apps/mobile-tauri
npx tauri dev
```

The first run takes longer (Rust deps + first compile). Subsequent runs reuse
the build cache.

### Angular only (no native shell)

Useful for quick UI iteration. The browser fallback for `LocalGameApi` is a
stub that throws on every call, so the gameplay path still requires Tauri —
but components, layout, and styles render fine in the browser.

```bash
cd apps/mobile-tauri
npm start              # ng serve on http://localhost:4200
```

### Production build

```bash
cd apps/mobile-tauri
npx tauri build        # bundles a desktop installer for the host OS
```

## Tests and quality gates

The project uses three suites that all must stay green:

```bash
# Rust: every crate, including the 1000-seed all-bot simulation
cargo test

# Rust: type-check the whole workspace
cargo check

# Angular bundle
cd apps/mobile-tauri
npm run build

# Angular unit tests (vitest under jsdom)
npm test
```

Numbers from the current build:

| Suite | Count |
|-------|-------|
| `game101-core` unit tests | 125 |
| `game101-bots` unit tests | 82 |
| `game101-bots` integration (`full_game_sim.rs`, 1000 seeded games) | 1 |
| `game101-tauri` unit tests | 48 |
| Angular vitest cases | 62 (across 11 files) |

The simulation harness (`crates/game101-bots/tests/full_game_sim.rs`) plays
1000 seeded all-bot games to completion and asserts
`game101_core::validate_state` after every transition. Any engine, bot, or
deck-multiset regression surfaces as a deterministic failure with the seed
and command index.

## Architecture overview

```mermaid
flowchart LR
  ui[Angular UI] -->|invoke| tauri[Tauri commands]
  tauri --> runtime[LocalGameRuntime]
  runtime --> core[game101-core engine]
  runtime --> bots[game101-bots strategies]
  bots --> core
  core --> events[GameEvent stream]
  events --> runtime
  runtime --> dto[LocalGameViewDto]
  dto --> ui
```

- **`game101-core`** owns the deck, rules, command handler (`handle_command`),
  event applier (`apply_event`), scoring, and the cross-cutting
  `validate_state` invariant audit.
- **`game101-bots`** implements three difficulty tiers (`Dummy`,
  `Intermediate`, `Pro`) as stateless `BotStrategy` impls plus external
  `BotMemory` for dislikes, queen-save heuristics, and (Pro only) discard
  tracking.
- **`game101-tauri`** holds the runtime in `Arc<Mutex<LocalGameRuntime>>`,
  wraps each Rust API as a Tauri command, masks hidden information for bots
  in DTOs, and logs structured `info!` / `debug!` / `warn!` lines without
  ever including hidden card payloads.
- **Angular UI** consumes a single `LocalGameStore` (signals + computeds:
  `currentPlayer`, `roundWinner`, `gameWinner`, `direction`, …). Components
  are standalone, OnPush, BEM-styled. Conventions are documented in
  [`docs/context/angular_conventions.md`](docs/context/angular_conventions.md).

## Game rules at a glance

- 36-card deck, suits: clubs / diamonds / hearts / spades; ranks 6–10, J, Q,
  K, A.
- Initial deal: 4 cards per player, dealer keeps 3 and flips the next as the
  opening card. Opening-card effects fire immediately.
- Cover by **suit**, **rank**, or **queen** (queens declare a suit).
- Specials: **6** = +1 draw and skip, **7** = +2 draw and skip, **K♠** =
  +4 draw and skip, **A** = skip, **Q** = wild + declare suit, **8** =
  must cover own 8 before ending the turn, **10** = optional reverse
  direction (rule-toggleable).
- Round ends when a player empties their hand. Round-end queens grant the
  winner a negative bonus (Q = −20, Q♠ = −40); other players score the
  point value of their remaining cards.
- Total score reset on exact ±101; eliminated at >101. When a player is
  eliminated, **their hand merges into the discard pile** so the 36-card
  multiset stays balanced.
- Game ends when only one player remains active.

Full rule text lives at the top of
[`docs/00_project_context.md`](docs/00_project_context.md).

## Repository conventions

- **Stage docs** in `docs/NN_*.md` describe each implemented feature stage.
  `docs/local-playable.md` is the player-facing summary of the current build.
- **Angular code style** — see
  [`docs/context/angular_conventions.md`](docs/context/angular_conventions.md):
  `inject()` only, ECMAScript private fields (`#`), `protected _` for
  template-only members, `effect()` calls in constructors, every component /
  directive / service has a co-located `*.spec.ts`.
- **Rust** — engines and bots are unit-tested heavily; UI/runtime concerns
  stay out of `game101-core`; `validate_state` is the canonical invariant
  contract for higher layers and CI-level simulations.

## Non-goals

These are explicitly **out of scope** for the current build (revisit when an
online server, accounts, or a published build needs them):

- Online multiplayer
- Accounts / login / authentication
- Friends, lobbies, matchmaking
- Wallet, payments, in-app purchases
- Cosmetics / customisation
- Moderation, chat, reporting
- Bluetooth / local-network play
- Pass-and-play on the same device

## License

TBD (no SPDX header is set in `apps/mobile-tauri/src-tauri/Cargo.toml` yet).
Pick a license before any external distribution.
