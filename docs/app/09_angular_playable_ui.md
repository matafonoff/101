# Stage 09 — Angular Playable UI

## Goal
Build a minimal local-only playable UI.

## Components
Create standalone components:
```text
game/components/start-local-game
game/components/game-table
game/components/player-strip
game/components/card
game/components/hand
game/components/action-bar
game/components/suit-picker-dialog
game/components/event-feed
game/components/round-result
```

## Start screen
- bot count selector: 1..5;
- start button;
- calls `LocalGameStore.createGame`.

## Table
Show:
- top discard;
- declared suit;
- current player;
- phase;
- direction if available;
- round number.

## Players
Show:
- name;
- human/bot;
- active/eliminated;
- total score;
- cards count;
- current turn marker.
Never show bot hands.

## Hand
Show human cards. On click:
- queen -> open suit picker;
- other -> play card.
Disable if not user's turn/loading/round finished.

## Actions
Buttons:
- draw card;
- end turn.
Disable according to store state.

## Suit picker
Options: clubs, diamonds, hearts, spades. Required for queen.

## Round result
When round finished:
- show winner;
- show score changes from event feed;
- button `Next round`.
When game finished:
- show game winner;
- button `New game`.

## Styling
Mobile-first SCSS. BEM classes. Basic readable cards. No final art.

## Done criteria
User can play a full local game against bots through UI.
