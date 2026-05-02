# Game 101 — Project Context for Cursor

## Product

We are building a mobile card game named **101** based on Siberian/local rules. The game is similar to Uno / Mau-Mau / Crazy Eights, but uses a 36-card deck and specific scoring/effect rules.

The first target is a **local-only playable version**:
- local game against bots;
- optional pass-and-play later, but not in the first local playable stage unless explicitly requested;
- no online yet;
- no Bluetooth yet;
- architecture must be ready for future online authoritative server.

## Stack

Use:
- Rust for game logic.
- Angular for UI.
- Tauri 2 as the app shell.
- SCSS for styling.
- No backend in the first local-only version.

## Core architecture principle

The game rules must not live in Angular components.

The Rust game core must be independent from Angular, Tauri commands, storage, networking, and UI.

Expected structure:

```text
/apps
  /mobile-tauri
    /src
    /src/app
    /src-tauri

/crates
  /game101-core
  /game101-bots
```

## Rules summary

Deck:
- 36 cards.
- Suits: clubs, diamonds, hearts, spades.
- Ranks: 6, 7, 8, 9, 10, jack, queen, king, ace.

Initial deal:
- all regular players receive 4 cards;
- dealer receives 3 cards;
- dealer's last card becomes the first discard/top card;
- initial card effects are applied immediately.

Covering rule:
- a card can cover the current top card by suit;
- or by rank;
- or by queen;
- queen can cover anything and declares a suit.

Special cards:
- 6: next player draws 1 card and skips turn.
- 7: next player draws 2 cards and skips turn.
- king of spades: next player draws 4 cards and skips turn.
- ace: next player skips turn.
- queen: current player chooses suit.
- 8: current player must cover their own 8 before the turn may end.
- 10: optional reverse direction; support in rules, but can be disabled.

There is no transfer mechanic:
- if a player receives 6 / 7 / king of spades effect, they must draw and skip;
- if a player receives ace effect, they skip;
- they cannot answer with another special card.

1-on-1 rule:
- if a special card makes the opponent skip/draw+skip, the turn returns to the player who played the special card;
- if this was the player's last card, they must draw from the deck because they need to continue their own returned turn;
- chain play must be possible: 6, 6, 7, 7, ace, ace, 8, 8, 10, etc.;
- if a multiplayer game is reduced to 2 active players, the duel logic applies.

Eight rule:
- after playing 8, the same player must cover it by suit/rank/queen;
- while covering own 8, the player may draw from the deck;
- the player may intentionally avoid playing a valid covering card and draw more cards;
- the player cannot end the turn until the 8 is covered;
- the player cannot finish the round with 8 unless rules explicitly allow it. Default: not allowed.

Draw rule:
- when **not** in the must-cover-own-8 sub-phase, a player may take **at most one** card from the deck per turn (voluntary draw), even if they still have valid plays — after that single draw they must play a legal card or end the turn;
- in **must-cover-own-8**, repeated draws from the deck are allowed until a legal cover is played;
- after drawing in normal play, they may either play or end turn;
- after playing 8, they may draw but cannot end turn until the 8 is covered.

Round end:
- round ends when a player has no cards;
- exception: in 1-on-1, if the last played card causes the opponent to skip/draw+skip and the turn returns to the same player, the player must draw and continue;
- if the last card is 6/7/king of spades in multiplayer, effect applies before scoring;
- if the last card is ace, skip effect applies, then round ends;
- if the last card is queen, winner receives negative bonus score.

Scoring:
- 6 = 6
- 7 = 7
- 8 = 8
- 9 = 0
- 10 = 10
- jack = 2
- queen = 3
- king = 4
- ace = 11

Special scoring:
- if a player has exactly one card and it is a queen: regular queen = 20, queen of spades = 40;
- if winner finished with a queen: regular queen = -20, queen of spades = -40.

Total score:
- each round score is added to player's total score;
- if total score is exactly 101 or exactly -101, reset total score to 0;
- if total score is greater than 101, player is eliminated;
- game continues until one active player remains.

## Engineering requirements

Rust:
- compile cleanly;
- use meaningful domain types;
- avoid UI concerns;
- unit-test important rules;
- expose clean APIs for Angular/Tauri.

Angular:
- standalone APIs only;
- signals for state;
- no NgModules;
- minimal public interfaces;
- SCSS with BEM naming;
- all TypeScript control-flow blocks use braces;
- UI simple but playable;
- follow [docs/context/angular_conventions.md](context/angular_conventions.md) (DI **only** via `inject()`, no `@Injectable` when registered in app config, `#` private fields, template `protected` + `_`, `inject()` order, effects in constructor, tests);
- follow [docs/context/i18n_translations.md](context/i18n_translations.md): new user-visible strings need Transloco keys in **all** `apps/mobile-tauri/public/i18n/*.json` locales.

## Cursor behavior

Implement incrementally by stage.
Do not skip tests.
Do not hardcode UI-only state into the game core.
Do not introduce online/backend code before local-only version is complete.
