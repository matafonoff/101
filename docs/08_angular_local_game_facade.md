# Stage 08 — Angular Local Game Facade

## Goal
Implement Angular-side typed data access and state management for local games.

## Location
`/apps/mobile-tauri/src/app`

## Models
Create typed models:
```ts
export type Suit = 'clubs' | 'diamonds' | 'hearts' | 'spades';
export type Rank = 'six' | 'seven' | 'eight' | 'nine' | 'ten' | 'jack' | 'queen' | 'king' | 'ace';
export interface CardModel { readonly id: string; readonly suit: Suit; readonly rank: Rank; }
export interface PlayerViewModel { readonly id: string; readonly displayName: string; readonly kind: 'human' | 'bot'; readonly status: 'active' | 'eliminated'; readonly cardsCount: number; readonly totalScore: number; }
export interface LocalGameViewModel { readonly players: readonly PlayerViewModel[]; readonly currentPlayerId: string; readonly yourPlayerId: string; readonly topDiscard: CardModel; readonly declaredSuit: Suit | null; readonly phase: string; readonly yourHand: readonly CardModel[]; readonly canEndTurn: boolean; readonly roundNumber: number; readonly lastEvents: readonly GameEventModel[]; readonly roundWinnerId: string | null; readonly gameWinnerId: string | null; }
```

## API abstraction
```ts
export abstract class LocalGameApi {
  public abstract createLocalGame(request: CreateLocalGameRequest): Promise<LocalGameViewModel>;
  public abstract playCard(cardId: string, declaredSuit: Suit | null): Promise<LocalGameViewModel>;
  public abstract drawCard(): Promise<LocalGameViewModel>;
  public abstract endTurn(): Promise<LocalGameViewModel>;
  public abstract startNextRound(): Promise<LocalGameViewModel>;
}
```
Implement `TauriLocalGameApi` using `invoke`.

## Store
```ts
export class LocalGameStore {
  readonly game = signal<LocalGameViewModel | null>(null);
  readonly isLoading = signal(false);
  readonly error = signal<string | null>(null);
  readonly currentPlayer = computed(...);
  readonly isYourTurn = computed(...);
  readonly mustCoverEight = computed(...);
  readonly canStartNextRound = computed(...);
  public async createGame(botCount: number): Promise<void>;
  public async playCard(card: CardModel, declaredSuit?: Suit): Promise<void>;
  public async drawCard(): Promise<void>;
  public async endTurn(): Promise<void>;
  public async startNextRound(): Promise<void>;
}
```

## Requirements
- no component calls Tauri directly;
- all async calls set loading;
- errors are stored and visible to UI;
- queen helper: `requiresSuitChoice(card)`.

## Done criteria
Angular builds, store works, and components can consume signals.
