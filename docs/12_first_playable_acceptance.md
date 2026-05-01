# Stage 12 — First Playable Version Acceptance Checklist

## Goal
Final checklist for the local-only playable version.

## Functional checklist

### Setup
- [ ] User can start local game.
- [ ] User can choose bot count.
- [ ] Game supports 2–6 players.
- [ ] Deck has 36 cards.
- [ ] Dealer receives 3 cards.
- [ ] Other players receive 4 cards.
- [ ] Opening card effects apply immediately.

### Rules
- [ ] Same suit covers.
- [ ] Same rank covers.
- [ ] Queen covers anything.
- [ ] Queen declares suit.
- [ ] 6 draws 1 + skip.
- [ ] 7 draws 2 + skip.
- [ ] K♠ draws 4 + skip.
- [ ] Ace skips.
- [ ] 8 forces own cover.
- [ ] Player can draw while covering 8.
- [ ] Player cannot end while covering 8.
- [ ] 8+8 chain works.
- [ ] 10 reverse works if enabled.

### Duel
- [ ] In 1v1, 6/7/K♠/Ace return turn to same player.
- [ ] Last special card in 1v1 forces draw and continue.
- [ ] Chain play works.

### Draw/refill
- [ ] Voluntary draw works.
- [ ] Play after draw works.
- [ ] End after draw works.
- [ ] Deck refills from discard and keeps top card.

### Scoring
- [ ] Card scores are correct.
- [ ] Single queen = 20.
- [ ] Single spade queen = 40.
- [ ] Finish queen = -20.
- [ ] Finish spade queen = -40.
- [ ] Exact 101 resets.
- [ ] Exact -101 resets.
- [ ] More than 101 eliminates.
- [ ] Game ends with one active player.

### Bots
- [ ] Bots play valid cards.
- [ ] Bots draw.
- [ ] Bots handle queen.
- [ ] Bots handle 8.
- [ ] Bot simulation passes.

### UI
- [ ] User sees own hand.
- [ ] Bot hands hidden.
- [ ] Bot card counts shown.
- [ ] Top discard visible.
- [ ] Declared suit visible.
- [ ] Current player visible.
- [ ] Play/draw/end turn works.
- [ ] Queen suit picker works.
- [ ] Next round works.
- [ ] New game works after finish.

## Non-goals
Do not implement online, auth, friends, wallet, stakes, cosmetics shop, moderation, Bluetooth, pass-and-play, rating.

## Technical checklist
- [ ] Rust core has unit tests.
- [ ] Rust core has simulation tests.
- [ ] Rust bots have tests.
- [ ] Tauri commands return DTOs.
- [ ] Angular uses facade/store.
- [ ] Components do not call Tauri directly.
- [ ] No game rules inside Angular components.
- [ ] App builds.

## Final commands
```bash
cargo test
cargo check
npm run build
```

## Acceptance
Accepted when a user can run the app, start a local game against bots, play multiple rounds, see scoring and eliminations, and finish a full game without crashes or manual state fixes.
