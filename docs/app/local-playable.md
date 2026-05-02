# Game 101 — Local Playable Build

This is the first stable, local-only version of Game 101. One human seat, up to
five bots, full Siberian rules, no network. Use it for internal play-testing
and as the foundation for upcoming online stages.

## How to run

All commands assume you are at the workspace root.

### Tests

```bash
cargo test
```

Runs every Rust unit test plus the 1000-seed all-bot simulation in
`crates/game101-bots/tests/full_game_sim.rs`. Each simulated game finishes with
a `validate_state` assertion, so any deck / phase invariant break shows up
deterministically on a specific seed.

### Type / build checks

```bash
cargo check
```

Type-checks every crate (core, bots, Tauri shell).

### Angular bundle

```bash
cd apps/mobile-tauri
npm install   # first time only
npm run build
```

Produces a production bundle that the Tauri shell loads.

### Angular unit tests

```bash
cd apps/mobile-tauri
npm test
```

Runs the vitest suite under jsdom (store, components, helpers).

### Desktop dev shell

```bash
cd apps/mobile-tauri
npx tauri dev
```

Opens the desktop window with hot-reload. The bot loop drives every seat that
isn't yours; tap a card to play it, "Draw" / "End turn" for the rest.

## What's implemented

- Full 36-card deck and Siberian rule set (6 / 7 / King♠ / Ace / Queen / 8 /
  optional 10 reverse).
- Multi-round flow: initial deal, opening-card effects, scoring at round end,
  elimination at 102, dealer rotation to the round winner, game end when only
  one player remains.
- Three bot tiers (Dummy, Intermediate, Pro) with external memory; difficulty
  is assigned per seat or via stake-tier presets (`low`, `medium`, `high`).
- Tauri 2 commands wrap the Rust core: `create_local_game`, `play_card`,
  `draw_card`, `end_turn`, `start_next_round`. Bots auto-play between human
  turns up to a hard `MAX_BOT_ACTIONS_PER_TICK` guard.
- Angular store with reactive signals, single-flight guard against double
  clicks, dismissible error banner, loading indicator, round / game result
  panel, suit picker for queens.
- Card / event payloads sent to the UI mask other seats' hidden information
  (drawn cards for bots, deck shuffles).
- `game101-core::validate_state` invariant audit available to higher layers
  and exercised by the simulation suite.
- Structured logging (`log::info!` / `debug!` / `warn!`) around game creation,
  every human command, the bot loop, and error paths. No hidden card payloads
  are ever logged.

## Limitations of this build

- Single device only; no networking, no save / resume across app restarts.
- No accessibility polish (screen-reader landmarks, high-contrast theme).
- No animations, no sound, no haptics.
- No localisation; UI strings are English-only.
- The local engine is authoritative; there is no replay, no protest mechanism,
  no anti-cheat. (None of those are needed locally.)

## Non-goals

The following are explicitly **out of scope** for this and the next few
stages. They will be re-evaluated only when an online server, an account
system, or a published build needs them:

- Online multiplayer.
- Accounts, login, authentication.
- Friends, lobbies, matchmaking.
- Wallet, payments, in-app purchases.
- Cosmetics, skins, customisation.
- Moderation, chat, reporting.
- Bluetooth / local-network play.
- Pass-and-play on the same device.

## Verification matrix

Before tagging a release of this stage, confirm:

```bash
cargo test
cargo check
cd apps/mobile-tauri && npm run build && npm test
```

All three must pass clean. The simulation test alone exercises every bot tier
through full multi-round games, so a green `cargo test` is strong evidence
that no engine / bot regression slipped in.
