use rand::Rng;
use serde::{Deserialize, Serialize};

use crate::card::{Card, Rank, Suit};
use crate::deck::{create_deck_36, draw_cards, shuffle_deck};
use crate::error::GameError;
use crate::event::GameEvent;
use crate::player::{PlayerId, PlayerKind, PlayerState, PlayerStatus};
use crate::rules::Rules;
use crate::state::{next_active_index, Direction, GameId, GameState, RoundId, TurnPhase};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewPlayer {
    pub id: PlayerId,
    pub display_name: String,
    pub kind: PlayerKind,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewGameOptions {
    pub players: Vec<NewPlayer>,
    pub dealer_id: Option<PlayerId>,
    pub rules: Rules,
}

const MIN_PLAYERS: usize = 2;
const MAX_PLAYERS: usize = 6;

/// Bootstrap a brand new game from `options` and an `rng` for shuffling.
///
/// Returns the initial `GameState` and the event stream describing the deal,
/// the dealer's opening card, and any immediate effects of that card.
pub fn start_new_game<R: Rng + ?Sized>(
    options: NewGameOptions,
    rng: &mut R,
) -> Result<(GameState, Vec<GameEvent>), GameError> {
    let mut deck = create_deck_36();
    shuffle_deck(&mut deck, rng);
    deal_round(options, deck, rng)
}

/// Lower-level seam: deal a round from a caller-provided deck.
///
/// `deck` follows the crate-wide convention "last element = top of deck".
/// Used internally by [`start_new_game`] after shuffling, and from tests
/// to drive deterministic opening cards.
pub(crate) fn deal_round<R: Rng + ?Sized>(
    options: NewGameOptions,
    deck: Vec<Card>,
    rng: &mut R,
) -> Result<(GameState, Vec<GameEvent>), GameError> {
    let NewGameOptions {
        players: new_players,
        dealer_id,
        rules,
    } = options;

    let player_count = new_players.len();
    if player_count < MIN_PLAYERS {
        return Err(GameError::NotEnoughPlayers);
    }
    if player_count > MAX_PLAYERS {
        return Err(GameError::TooManyPlayers);
    }

    let dealer_idx = match dealer_id {
        Some(id) => new_players
            .iter()
            .position(|p| p.id == id)
            .ok_or(GameError::PlayerNotFound(id))?,
        None => 0,
    };

    let players: Vec<PlayerState> = new_players
        .into_iter()
        .map(|np| PlayerState {
            id: np.id,
            display_name: np.display_name,
            kind: np.kind,
            status: PlayerStatus::Active,
            hand: Vec::new(),
            total_score: 0,
        })
        .collect();

    finalize_deal(players, dealer_idx, GameId::new(), 1, deck, &rules, rng)
}

/// Common deal-and-open path shared by `deal_round` (new game) and
/// `start_next_round` (subsequent rounds).
///
/// Caller is responsible for providing fully-built `players` (with their
/// statuses and persistent fields already set) and a `dealer_idx` referring
/// to an `Active` player. Eliminated players are not dealt cards. Direction,
/// declared suit, and turn phase are reset for the round; opening-card
/// effects are applied immediately.
fn finalize_deal<R: Rng + ?Sized>(
    mut players: Vec<PlayerState>,
    dealer_idx: usize,
    game_id: GameId,
    round_number: u32,
    mut deck: Vec<Card>,
    rules: &Rules,
    rng: &mut R,
) -> Result<(GameState, Vec<GameEvent>), GameError> {
    if players[dealer_idx].status != PlayerStatus::Active {
        return Err(GameError::InvalidPhase);
    }
    let dealer_player_id = players[dealer_idx].id;

    for (idx, player) in players.iter_mut().enumerate() {
        if player.status != PlayerStatus::Active {
            continue;
        }
        let target_size = if idx == dealer_idx {
            rules.dealer_hand_size as usize
        } else {
            rules.regular_hand_size as usize
        };
        for _ in 0..target_size {
            let card = deck.pop().ok_or(GameError::DeckEmptyInvariantBroken)?;
            player.hand.push(card);
        }
    }

    let opening = deck.pop().ok_or(GameError::DeckEmptyInvariantBroken)?;

    let mut state = GameState {
        id: game_id,
        round_id: RoundId::new(),
        players,
        dealer_id: dealer_player_id,
        current_player_id: dealer_player_id,
        direction: Direction::Clockwise,
        deck,
        discard_pile: vec![opening],
        declared_suit: None,
        phase: TurnPhase::Normal,
        round_number,
        drawn_cards_this_turn: 0,
    };

    let mut events: Vec<GameEvent> = Vec::new();
    events.push(GameEvent::RoundStarted {
        round_id: state.round_id,
        dealer_id: dealer_player_id,
        opening,
    });

    apply_opening_effects(&mut state, &mut events, rules, &opening, dealer_idx, rng)?;

    if !matches!(state.phase, TurnPhase::MustCoverOwnEight { .. }) {
        events.push(GameEvent::TurnChanged {
            next_player_id: state.current_player_id,
        });
    }

    Ok((state, events))
}

/// Start the next round from a `RoundFinished` state.
///
/// - If only one active player remains, emits `GameFinished` and returns a
///   state with `phase == GameFinished { winner_id }`. No new round is
///   dealt.
/// - Otherwise, the previous round's winner becomes the new dealer (per
///   project rules); fresh deck is shuffled; `RoundId` is regenerated;
///   `round_number` is incremented; `GameId` is preserved. Eliminated
///   players are not dealt cards. Direction, declared suit, and phase are
///   reset.
pub fn start_next_round<R: Rng + ?Sized>(
    state: &GameState,
    rules: &Rules,
    rng: &mut R,
) -> Result<(GameState, Vec<GameEvent>), GameError> {
    let prev_winner = match &state.phase {
        TurnPhase::RoundFinished { winner_id } => *winner_id,
        _ => return Err(GameError::InvalidPhase),
    };

    if state.active_players_count() <= 1 {
        let winner_id = state
            .players
            .iter()
            .find(|p| p.status == PlayerStatus::Active)
            .map(|p| p.id)
            .unwrap_or(prev_winner);
        let mut next = state.clone();
        let event = GameEvent::GameFinished {
            winner_id,
            game_id: state.id,
        };
        crate::engine::apply_event(&mut next, &event)?;
        return Ok((next, vec![event]));
    }

    // Winner becomes dealer if still active. Fall back to next active player
    // after the current dealer (defensive; the winner just emptied their
    // hand so they were active at finalize time).
    let new_dealer_id = if state
        .player(prev_winner)
        .map(|p| p.status == PlayerStatus::Active)
        .unwrap_or(false)
    {
        prev_winner
    } else {
        let dealer_idx = state
            .players
            .iter()
            .position(|p| p.id == state.dealer_id)
            .ok_or(GameError::PlayerNotFound(state.dealer_id))?;
        let next_idx = next_active_index(&state.players, dealer_idx, Direction::Clockwise);
        state.players[next_idx].id
    };

    let players: Vec<PlayerState> = state
        .players
        .iter()
        .map(|p| {
            let mut np = p.clone();
            np.hand.clear();
            np
        })
        .collect();
    let dealer_idx = players
        .iter()
        .position(|p| p.id == new_dealer_id)
        .ok_or(GameError::PlayerNotFound(new_dealer_id))?;

    let mut deck = create_deck_36();
    shuffle_deck(&mut deck, rng);
    finalize_deal(
        players,
        dealer_idx,
        state.id,
        state.round_number + 1,
        deck,
        rules,
        rng,
    )
}

fn apply_opening_effects<R: Rng + ?Sized>(
    state: &mut GameState,
    events: &mut Vec<GameEvent>,
    rules: &Rules,
    opening: &Card,
    dealer_idx: usize,
    rng: &mut R,
) -> Result<(), GameError> {
    let is_king_of_spades = opening.rank == Rank::King && opening.suit == Suit::Spades;

    let penalty_draw = match opening.rank {
        Rank::Six => Some(rules.six_penalty_draw as usize),
        Rank::Seven => Some(rules.seven_penalty_draw as usize),
        Rank::King if is_king_of_spades => Some(rules.king_of_spades_penalty_draw as usize),
        _ => None,
    };

    if let Some(count) = penalty_draw {
        let next_idx = next_active_index(&state.players, dealer_idx, state.direction);
        let next_id = state.players[next_idx].id;
        let drawn = draw_cards(state, next_id, count, rng)?;
        events.push(GameEvent::CardsDrawn {
            player_id: next_id,
            cards: drawn,
        });
        events.push(GameEvent::TurnSkipped {
            player_id: next_id,
        });
        let after_skip_idx = next_active_index(&state.players, next_idx, state.direction);
        state.current_player_id = state.players[after_skip_idx].id;
        return Ok(());
    }

    match opening.rank {
        Rank::Ace => {
            let next_idx = next_active_index(&state.players, dealer_idx, state.direction);
            let next_id = state.players[next_idx].id;
            events.push(GameEvent::TurnSkipped {
                player_id: next_id,
            });
            let after_skip_idx = next_active_index(&state.players, next_idx, state.direction);
            state.current_player_id = state.players[after_skip_idx].id;
        }
        Rank::Eight => {
            state.phase = TurnPhase::MustCoverOwnEight {
                player_id: state.dealer_id,
                eight_card_id: opening.id,
            };
            state.current_player_id = state.dealer_id;
        }
        Rank::Queen => {
            // Opening queen: the first player gets to choose the suit by playing any card
            // that naturally matches (queen.suit is the implicit active suit via can_cover),
            // or by playing their own queen to declare a different suit.
            // We do NOT auto-declare to avoid a confusing UI experience.
            // The implicit effective suit (via can_cover: declared_suit.unwrap_or(top.suit))
            // is still the queen's own suit — no extra enforcement needed.
            let next_idx = next_active_index(&state.players, dealer_idx, state.direction);
            state.current_player_id = state.players[next_idx].id;
        }
        Rank::Ten => {
            if rules.ten_reverses_direction {
                state.direction = state.direction.reversed();
                events.push(GameEvent::DirectionChanged {
                    new_direction: state.direction,
                });
            }
            let next_idx = next_active_index(&state.players, dealer_idx, state.direction);
            state.current_player_id = state.players[next_idx].id;
        }
        _ => {
            let next_idx = next_active_index(&state.players, dealer_idx, state.direction);
            state.current_player_id = state.players[next_idx].id;
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{Card, CardId, Rank, Suit};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use uuid::Uuid;

    fn pid(byte: u8) -> PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        PlayerId::from_uuid(Uuid::from_bytes(bytes))
    }

    fn np(id: PlayerId, name: &str) -> NewPlayer {
        NewPlayer {
            id,
            display_name: name.to_string(),
            kind: PlayerKind::Bot,
        }
    }

    fn seeded_rng() -> StdRng {
        StdRng::seed_from_u64(0xC0FFEE)
    }

    fn card(suit: Suit, rank: Rank) -> Card {
        Card {
            id: CardId::new(),
            suit,
            rank,
        }
    }

    /// Build a deck where `opening` ends up as the dealer's opening card.
    ///
    /// The crate convention is "last element = top of deck (drawn via pop)".
    /// The deal pops `dealing_size` cards into hands first, then one more
    /// card as the opening; `leftover` cards remain in the deck afterwards
    /// (used by tests that need a non-empty deck for penalty draws).
    /// Layout: `[leftover fillers..., opening, dealing fillers...]`.
    fn ordered_deck(opening: Card, dealing_size: usize, leftover: usize) -> Vec<Card> {
        let mut deck = Vec::with_capacity(dealing_size + leftover + 1);
        for _ in 0..leftover {
            deck.push(card(Suit::Diamonds, Rank::Nine));
        }
        deck.push(opening);
        for _ in 0..dealing_size {
            deck.push(card(Suit::Diamonds, Rank::Nine));
        }
        deck
    }

    fn options(
        players: Vec<NewPlayer>,
        dealer_id: Option<PlayerId>,
        rules: Rules,
    ) -> NewGameOptions {
        NewGameOptions {
            players,
            dealer_id,
            rules,
        }
    }

    fn three_player_options(dealer_id: Option<PlayerId>) -> NewGameOptions {
        options(
            vec![np(pid(1), "P1"), np(pid(2), "P2"), np(pid(3), "P3")],
            dealer_id,
            Rules::default(),
        )
    }

    fn two_player_options(dealer_id: Option<PlayerId>) -> NewGameOptions {
        options(
            vec![np(pid(1), "P1"), np(pid(2), "P2")],
            dealer_id,
            Rules::default(),
        )
    }

    /// Number of cards consumed by player hands in a 3-player deal
    /// (4 + 4 for non-dealers + 3 for the dealer).
    fn three_player_deal_size() -> usize {
        4 + 4 + 3
    }

    fn two_player_deal_size() -> usize {
        4 + 3
    }

    /// Generous leftover deck size so penalty draws (up to 4 for K-spades)
    /// don't underflow into the discard pile during opening-effect tests.
    const OPENING_LEFTOVER: usize = 4;

    #[test]
    fn start_with_one_player_rejected() {
        let opts = options(
            vec![np(pid(1), "Solo")],
            None,
            Rules::default(),
        );
        let mut rng = seeded_rng();
        assert_eq!(
            start_new_game(opts, &mut rng).unwrap_err(),
            GameError::NotEnoughPlayers,
        );
    }

    #[test]
    fn start_with_seven_players_rejected() {
        let players: Vec<NewPlayer> = (1..=7).map(|i| np(pid(i), "P")).collect();
        let opts = options(players, None, Rules::default());
        let mut rng = seeded_rng();
        assert_eq!(
            start_new_game(opts, &mut rng).unwrap_err(),
            GameError::TooManyPlayers,
        );
    }

    #[test]
    fn start_with_unknown_dealer_rejected() {
        let opts = three_player_options(Some(pid(99)));
        let mut rng = seeded_rng();
        assert_eq!(
            start_new_game(opts, &mut rng).unwrap_err(),
            GameError::PlayerNotFound(pid(99)),
        );
    }

    #[test]
    fn start_default_dealer_is_first_player() {
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, _events) = start_new_game(opts, &mut rng).expect("ok");
        assert_eq!(state.dealer_id, pid(1));
    }

    #[test]
    fn start_explicit_dealer_used() {
        let opts = three_player_options(Some(pid(2)));
        let mut rng = seeded_rng();
        let (state, _events) = start_new_game(opts, &mut rng).expect("ok");
        assert_eq!(state.dealer_id, pid(2));
    }

    #[test]
    fn deal_counts_with_three_players_neutral_opening() {
        let opening = card(Suit::Clubs, Rank::Nine);
        let deck = ordered_deck(opening.clone(), three_player_deal_size(), 0);
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, _events) = deal_round(opts, deck, &mut rng).expect("ok");

        assert_eq!(state.player(pid(1)).unwrap().hand.len(), 3);
        assert_eq!(state.player(pid(2)).unwrap().hand.len(), 4);
        assert_eq!(state.player(pid(3)).unwrap().hand.len(), 4);
        assert_eq!(state.discard_pile, vec![opening]);
        assert_eq!(state.deck.len(), 0);

        let total_in_hand: usize = state.players.iter().map(|p| p.hand.len()).sum();
        assert_eq!(total_in_hand + state.deck.len() + state.discard_pile.len(), 12);
    }

    #[test]
    fn start_total_scores_are_zero_and_round_one() {
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, _events) = start_new_game(opts, &mut rng).expect("ok");
        assert_eq!(state.round_number, 1);
        assert!(state.players.iter().all(|p| p.total_score == 0));
        assert_eq!(state.drawn_cards_this_turn, 0);
        assert_eq!(state.direction, Direction::Clockwise);
    }

    #[test]
    fn start_emits_round_started_first() {
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (_state, events) = start_new_game(opts, &mut rng).expect("ok");
        assert!(matches!(events.first(), Some(GameEvent::RoundStarted { .. })));
    }

    #[test]
    fn opening_six_draws_one_and_skips() {
        let opening = card(Suit::Hearts, Rank::Six);
        let deck = ordered_deck(opening, three_player_deal_size(), OPENING_LEFTOVER);
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        assert_eq!(state.player(pid(2)).unwrap().hand.len(), 5, "p2 drew 1 penalty");
        assert_eq!(state.current_player_id, pid(3), "skip lands on p3");
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::CardsDrawn { player_id, cards } if *player_id == pid(2) && cards.len() == 1
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::TurnSkipped { player_id } if *player_id == pid(2)
        )));
    }

    #[test]
    fn opening_seven_draws_two_and_skips() {
        let opening = card(Suit::Diamonds, Rank::Seven);
        let deck = ordered_deck(opening, three_player_deal_size(), OPENING_LEFTOVER);
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        assert_eq!(state.player(pid(2)).unwrap().hand.len(), 6);
        assert_eq!(state.current_player_id, pid(3));
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::CardsDrawn { player_id, cards } if *player_id == pid(2) && cards.len() == 2
        )));
    }

    #[test]
    fn opening_king_of_spades_draws_four_and_skips() {
        let opening = card(Suit::Spades, Rank::King);
        let deck = ordered_deck(opening, three_player_deal_size(), OPENING_LEFTOVER);
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        assert_eq!(state.player(pid(2)).unwrap().hand.len(), 8);
        assert_eq!(state.current_player_id, pid(3));
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::CardsDrawn { player_id, cards } if *player_id == pid(2) && cards.len() == 4
        )));
    }

    #[test]
    fn opening_king_non_spades_no_penalty() {
        let opening = card(Suit::Hearts, Rank::King);
        let deck = ordered_deck(opening, three_player_deal_size(), 0);
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        assert_eq!(state.player(pid(2)).unwrap().hand.len(), 4, "no penalty");
        assert_eq!(state.current_player_id, pid(2), "ordinary turn change");
        assert!(!events.iter().any(|e| matches!(e, GameEvent::CardsDrawn { .. })));
        assert!(!events.iter().any(|e| matches!(e, GameEvent::TurnSkipped { .. })));
    }

    #[test]
    fn opening_ace_skips_next() {
        let opening = card(Suit::Clubs, Rank::Ace);
        let deck = ordered_deck(opening, three_player_deal_size(), 0);
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        assert_eq!(state.player(pid(2)).unwrap().hand.len(), 4, "ace draws nothing");
        assert_eq!(state.current_player_id, pid(3));
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::TurnSkipped { player_id } if *player_id == pid(2)
        )));
        assert!(!events.iter().any(|e| matches!(e, GameEvent::CardsDrawn { .. })));
    }

    #[test]
    fn opening_eight_sets_must_cover_phase() {
        let opening = card(Suit::Hearts, Rank::Eight);
        let deck = ordered_deck(opening.clone(), three_player_deal_size(), 0);
        let opening_id = opening.id;
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        let dealer = pid(1);
        assert_eq!(state.current_player_id, dealer);
        match state.phase {
            TurnPhase::MustCoverOwnEight {
                player_id,
                eight_card_id,
            } => {
                assert_eq!(player_id, dealer);
                assert_eq!(eight_card_id, opening_id);
            }
            other => panic!("expected MustCoverOwnEight, got {:?}", other),
        }
        assert!(!events.iter().any(|e| matches!(e, GameEvent::TurnChanged { .. })));
    }

    #[test]
    fn opening_queen_no_auto_declare() {
        // Opening queen no longer auto-declares its own suit; the effective suit
        // is still the queen's own suit via can_cover, but no SuitDeclared event
        // is emitted and declared_suit stays None so the client can show it correctly.
        let opening = card(Suit::Spades, Rank::Queen);
        let deck = ordered_deck(opening, three_player_deal_size(), 0);
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        assert_eq!(state.declared_suit, None);
        assert_eq!(state.current_player_id, pid(2));
        assert!(!events.iter().any(|e| matches!(e, GameEvent::SuitDeclared { .. })));
    }

    #[test]
    fn opening_ten_reverses_when_enabled() {
        let opening = card(Suit::Hearts, Rank::Ten);
        let deck = ordered_deck(opening, three_player_deal_size(), 0);
        let mut rules = Rules::default();
        rules.ten_reverses_direction = true;
        let opts = options(
            vec![np(pid(1), "P1"), np(pid(2), "P2"), np(pid(3), "P3")],
            None,
            rules,
        );
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        assert_eq!(state.direction, Direction::CounterClockwise);
        assert_eq!(state.current_player_id, pid(3));
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::DirectionChanged { new_direction } if *new_direction == Direction::CounterClockwise
        )));
    }

    #[test]
    fn opening_ten_does_nothing_when_disabled() {
        let opening = card(Suit::Hearts, Rank::Ten);
        let deck = ordered_deck(opening, three_player_deal_size(), 0);
        let opts = three_player_options(None);
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        assert_eq!(state.direction, Direction::Clockwise);
        assert_eq!(state.current_player_id, pid(2));
        assert!(!events.iter().any(|e| matches!(e, GameEvent::DirectionChanged { .. })));
    }

    #[test]
    fn duel_opening_king_of_spades_returns_to_dealer() {
        let opening = card(Suit::Spades, Rank::King);
        let deck = ordered_deck(opening, two_player_deal_size(), OPENING_LEFTOVER);
        let opts = two_player_options(None);
        let mut rng = seeded_rng();
        let (state, events) = deal_round(opts, deck, &mut rng).expect("ok");

        let dealer = pid(1);
        let opponent = pid(2);
        assert_eq!(state.player(opponent).unwrap().hand.len(), 8);
        assert_eq!(state.current_player_id, dealer, "skip in duel returns to dealer");
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::TurnSkipped { player_id } if *player_id == opponent
        )));
    }

    // -----------------------------------------------------------------------
    // Stage 05: start_next_round
    // -----------------------------------------------------------------------

    /// Build a deterministic `RoundFinished` state with arbitrary scores and
    /// statuses, so `start_next_round` tests don't depend on play sequences.
    fn round_finished_state(
        ids: &[(PlayerId, &str, i32, PlayerStatus)],
        winner: PlayerId,
        round_number: u32,
    ) -> GameState {
        let players: Vec<PlayerState> = ids
            .iter()
            .map(|(id, name, score, status)| PlayerState {
                id: *id,
                display_name: (*name).to_string(),
                kind: PlayerKind::Bot,
                status: *status,
                hand: Vec::new(),
                total_score: *score,
            })
            .collect();
        let dealer = players[0].id;
        GameState {
            id: GameId::from_uuid(uuid::Uuid::from_bytes([42u8; 16])),
            round_id: RoundId::from_uuid(uuid::Uuid::from_bytes([7u8; 16])),
            players,
            dealer_id: dealer,
            current_player_id: dealer,
            // Direction and declared_suit are intentionally non-defaults so we
            // can assert reset behavior.
            direction: Direction::CounterClockwise,
            deck: Vec::new(),
            discard_pile: vec![card(Suit::Spades, Rank::Nine)],
            declared_suit: Some(Suit::Hearts),
            phase: TurnPhase::RoundFinished { winner_id: winner },
            round_number,
            drawn_cards_this_turn: 3,
        }
    }

    #[test]
    fn start_next_round_invalid_phase_returns_error() {
        let state = round_finished_state(
            &[
                (pid(1), "P1", 0, PlayerStatus::Active),
                (pid(2), "P2", 0, PlayerStatus::Active),
            ],
            pid(1),
            1,
        );
        let mut state = state;
        state.phase = TurnPhase::Normal;
        let mut rng = seeded_rng();
        assert_eq!(
            start_next_round(&state, &Rules::default(), &mut rng).unwrap_err(),
            GameError::InvalidPhase,
        );
    }

    #[test]
    fn start_next_round_preserves_total_scores_and_status() {
        let state = round_finished_state(
            &[
                (pid(1), "P1", 10, PlayerStatus::Active),
                (pid(2), "P2", 25, PlayerStatus::Active),
                (pid(3), "P3", 50, PlayerStatus::Eliminated),
                (pid(4), "P4", 0, PlayerStatus::Active),
            ],
            pid(1),
            2,
        );
        let mut rng = seeded_rng();
        let (next, _events) = start_next_round(&state, &Rules::default(), &mut rng).expect("ok");

        assert_eq!(next.player(pid(1)).unwrap().total_score, 10);
        assert_eq!(next.player(pid(2)).unwrap().total_score, 25);
        assert_eq!(next.player(pid(3)).unwrap().total_score, 50);
        assert_eq!(next.player(pid(4)).unwrap().total_score, 0);
        assert_eq!(next.player(pid(3)).unwrap().status, PlayerStatus::Eliminated);
    }

    #[test]
    fn start_next_round_clears_hands_and_increments_round_number() {
        let mut state = round_finished_state(
            &[
                (pid(1), "P1", 0, PlayerStatus::Active),
                (pid(2), "P2", 0, PlayerStatus::Active),
                (pid(3), "P3", 0, PlayerStatus::Active),
            ],
            pid(1),
            3,
        );
        // Stale leftover hand from prior round on a non-winner.
        state.player_mut(pid(2)).unwrap().hand =
            vec![card(Suit::Hearts, Rank::Six), card(Suit::Clubs, Rank::Seven)];

        let mut rng = seeded_rng();
        let (next, _events) = start_next_round(&state, &Rules::default(), &mut rng).expect("ok");

        assert_eq!(next.round_number, 4);
        // P1 is dealer (winner) -> dealer_hand_size; P2/P3 -> regular_hand_size.
        let rules = Rules::default();
        assert_eq!(
            next.player(pid(1)).unwrap().hand.len(),
            rules.dealer_hand_size as usize
        );
        assert_eq!(
            next.player(pid(2)).unwrap().hand.len(),
            rules.regular_hand_size as usize
        );
        assert!(!next.deck.is_empty());
    }

    #[test]
    fn start_next_round_skips_dealing_to_eliminated() {
        let state = round_finished_state(
            &[
                (pid(1), "P1", 0, PlayerStatus::Active),
                (pid(2), "P2", 0, PlayerStatus::Active),
                (pid(3), "P3", 80, PlayerStatus::Eliminated),
            ],
            pid(1),
            2,
        );
        let mut rng = seeded_rng();
        let (next, _events) = start_next_round(&state, &Rules::default(), &mut rng).expect("ok");

        // Eliminated player gets no cards.
        assert!(next.player(pid(3)).unwrap().hand.is_empty());
        // Card conservation: deck + discard + all hands = 36.
        let hands_total: usize = next.players.iter().map(|p| p.hand.len()).sum();
        assert_eq!(next.deck.len() + next.discard_pile.len() + hands_total, 36);
        // Active hand sizes should match the rule book (opening-card penalty
        // draws may add to non-dealer hands; dealer always gets 3).
        let rules = Rules::default();
        assert_eq!(
            next.player(pid(1)).unwrap().hand.len(),
            rules.dealer_hand_size as usize,
        );
        assert!(next.player(pid(2)).unwrap().hand.len() >= rules.regular_hand_size as usize);
    }

    #[test]
    fn start_next_round_winner_becomes_dealer() {
        let state = round_finished_state(
            &[
                (pid(1), "P1", 0, PlayerStatus::Active),
                (pid(2), "P2", 0, PlayerStatus::Active),
                (pid(3), "P3", 0, PlayerStatus::Active),
            ],
            pid(2),
            1,
        );
        let mut rng = seeded_rng();
        let (next, _events) = start_next_round(&state, &Rules::default(), &mut rng).expect("ok");

        assert_eq!(next.dealer_id, pid(2));
        let rules = Rules::default();
        assert_eq!(
            next.player(pid(2)).unwrap().hand.len(),
            rules.dealer_hand_size as usize
        );
        assert_eq!(
            next.player(pid(1)).unwrap().hand.len(),
            rules.regular_hand_size as usize
        );
    }

    #[test]
    fn start_next_round_resets_direction_and_declared_suit() {
        let state = round_finished_state(
            &[
                (pid(1), "P1", 0, PlayerStatus::Active),
                (pid(2), "P2", 0, PlayerStatus::Active),
            ],
            pid(1),
            1,
        );
        // Confirm fixture seeds non-default values, so we know the reset is
        // doing real work and not coincidentally matching.
        assert_eq!(state.direction, Direction::CounterClockwise);
        assert_eq!(state.declared_suit, Some(Suit::Hearts));

        let mut rng = seeded_rng();
        let (next, _events) = start_next_round(&state, &Rules::default(), &mut rng).expect("ok");

        assert_eq!(next.direction, Direction::Clockwise);
        // Declared suit may be Some(...) if the new opening is a queen; in
        // that case it would have come from `apply_opening_effects`, not from
        // the pre-round state. Use a deterministic seed and assert based on
        // the actual opening rank.
        if let Some(top) = next.discard_pile.last()
            && top.rank != Rank::Queen
        {
            assert_eq!(next.declared_suit, None);
        }
        // Phase must not retain the previous round's RoundFinished.
        assert!(!matches!(next.phase, TurnPhase::RoundFinished { .. }));
        assert_eq!(next.drawn_cards_this_turn, 0);
    }

    #[test]
    fn start_next_round_emits_round_started_first() {
        let state = round_finished_state(
            &[
                (pid(1), "P1", 0, PlayerStatus::Active),
                (pid(2), "P2", 0, PlayerStatus::Active),
                (pid(3), "P3", 0, PlayerStatus::Active),
            ],
            pid(1),
            1,
        );
        let mut rng = seeded_rng();
        let (_next, events) = start_next_round(&state, &Rules::default(), &mut rng).expect("ok");
        assert!(matches!(events.first(), Some(GameEvent::RoundStarted { .. })));
    }

    #[test]
    fn start_next_round_emits_game_finished_when_one_active() {
        let state = round_finished_state(
            &[
                (pid(1), "P1", 0, PlayerStatus::Active),
                (pid(2), "P2", 110, PlayerStatus::Eliminated),
                (pid(3), "P3", 120, PlayerStatus::Eliminated),
                (pid(4), "P4", 130, PlayerStatus::Eliminated),
            ],
            pid(1),
            5,
        );
        let mut rng = seeded_rng();
        let (next, events) = start_next_round(&state, &Rules::default(), &mut rng).expect("ok");

        assert_eq!(events.len(), 1);
        assert!(matches!(
            events[0],
            GameEvent::GameFinished { winner_id, .. } if winner_id == pid(1)
        ));
        assert!(matches!(
            next.phase,
            TurnPhase::GameFinished { winner_id } if winner_id == pid(1)
        ));
        // No new round dealt.
        assert!(next.deck.is_empty());
        assert!(next.player(pid(1)).unwrap().hand.is_empty());
    }

    #[test]
    fn start_next_round_uses_fresh_round_id_same_game_id() {
        let state = round_finished_state(
            &[
                (pid(1), "P1", 0, PlayerStatus::Active),
                (pid(2), "P2", 0, PlayerStatus::Active),
            ],
            pid(1),
            1,
        );
        let prev_round_id = state.round_id;
        let prev_game_id = state.id;
        let mut rng = seeded_rng();
        let (next, _events) = start_next_round(&state, &Rules::default(), &mut rng).expect("ok");
        assert_eq!(next.id, prev_game_id);
        assert_ne!(next.round_id, prev_round_id);
    }
}
