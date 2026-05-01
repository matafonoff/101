//! Cross-cutting `GameState` invariant checks.
//!
//! Used heavily by simulation tests and available for `debug_assert!`
//! sprinkles in higher layers. The contract is intentionally narrow:
//! every check failure maps to [`GameError::InvariantViolation`] with a
//! short stable token, so tests can pin behaviour without coupling to
//! prose.
//!
//! The 36-card deck is the source of truth for the multiset check.
//! `CardId`s are minted at deck creation time (so a fresh `create_deck_36()`
//! call would not match by id), therefore the multiset is checked by
//! `(suit, rank)` while id uniqueness is checked separately.

use std::collections::{HashMap, HashSet};

use crate::card::{CardId, Rank, Suit};
use crate::error::GameError;
use crate::player::PlayerStatus;
use crate::state::{GameState, TurnPhase};

/// Deterministic invariant audit of `state`.
///
/// Returns `Ok(())` when every invariant holds. On failure, returns a
/// [`GameError::InvariantViolation`] tagged with one of the tokens listed
/// below. The tokens are part of the public contract of this module:
///
/// - `"card_count"` — total cards across deck/discard/hands is not 36.
/// - `"card_id_duplicate"` — the same `CardId` appears more than once.
/// - `"card_multiset"` — the `(suit, rank)` multiset is not exactly the
///   canonical 36 (each suit/rank pair once).
/// - `"discard_empty_in_play"` — discard pile empty during an active phase.
/// - `"current_player_unknown"` — `current_player_id` is not in `players`.
/// - `"current_player_eliminated"` — current player is `Eliminated` while
///   the round is still in play.
/// - `"eliminated_has_cards"` — an eliminated player still holds cards.
///   The engine clears the hand into the discard pile on
///   `PlayerEliminated`, so this is enforced in every phase.
/// - `"dealer_unknown"` — `dealer_id` is not in `players`.
/// - `"phase_player_unknown"` — a phase-bound id refers to no player.
/// - `"phase_player_mismatch"` — must-cover / choose-suit phase points at a
///   player different from `current_player_id`.
pub fn validate_state(state: &GameState) -> Result<(), GameError> {
    let mut seen_ids: HashSet<CardId> = HashSet::with_capacity(36);
    let mut suit_rank_counts: HashMap<(Suit, Rank), u8> = HashMap::with_capacity(36);
    let mut total = 0usize;

    let mut visit = |id: CardId, suit: Suit, rank: Rank| -> Result<(), GameError> {
        if !seen_ids.insert(id) {
            return Err(GameError::InvariantViolation("card_id_duplicate"));
        }
        *suit_rank_counts.entry((suit, rank)).or_insert(0) += 1;
        total += 1;
        Ok(())
    };

    for c in &state.deck {
        visit(c.id, c.suit, c.rank)?;
    }
    for c in &state.discard_pile {
        visit(c.id, c.suit, c.rank)?;
    }
    for p in &state.players {
        for c in &p.hand {
            visit(c.id, c.suit, c.rank)?;
        }
    }
    if total != 36 {
        return Err(GameError::InvariantViolation("card_count"));
    }
    if suit_rank_counts.len() != 36 || suit_rank_counts.values().any(|n| *n != 1) {
        return Err(GameError::InvariantViolation("card_multiset"));
    }

    let in_play = !matches!(
        state.phase,
        TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. },
    );
    if in_play && state.discard_pile.is_empty() {
        return Err(GameError::InvariantViolation("discard_empty_in_play"));
    }

    let current = state
        .player(state.current_player_id)
        .ok_or(GameError::InvariantViolation("current_player_unknown"))?;
    if in_play && current.status != PlayerStatus::Active {
        return Err(GameError::InvariantViolation("current_player_eliminated"));
    }

    // Eliminated players never hold cards: the engine moves their hand
    // into the discard pile when emitting `PlayerEliminated`, so this
    // invariant is unconditional regardless of the current phase.
    for p in &state.players {
        if p.status == PlayerStatus::Eliminated && !p.hand.is_empty() {
            return Err(GameError::InvariantViolation("eliminated_has_cards"));
        }
    }

    if state.player(state.dealer_id).is_none() {
        return Err(GameError::InvariantViolation("dealer_unknown"));
    }

    match &state.phase {
        TurnPhase::Normal => {}
        TurnPhase::MustCoverOwnEight { player_id, .. } => {
            if state.player(*player_id).is_none() {
                return Err(GameError::InvariantViolation("phase_player_unknown"));
            }
            if *player_id != state.current_player_id {
                return Err(GameError::InvariantViolation("phase_player_mismatch"));
            }
        }
        TurnPhase::ChooseSuit { player_id, .. } => {
            if state.player(*player_id).is_none() {
                return Err(GameError::InvariantViolation("phase_player_unknown"));
            }
            if *player_id != state.current_player_id {
                return Err(GameError::InvariantViolation("phase_player_mismatch"));
            }
        }
        TurnPhase::RoundFinished { winner_id } | TurnPhase::GameFinished { winner_id } => {
            if state.player(*winner_id).is_none() {
                return Err(GameError::InvariantViolation("phase_player_unknown"));
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::{Card, Rank};
    use crate::deck::create_deck_36;
    use crate::player::{PlayerKind, PlayerState};
    use crate::state::{Direction, GameId, RoundId};
    use uuid::Uuid;

    fn pid(byte: u8) -> crate::PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        crate::PlayerId::from_uuid(Uuid::from_bytes(bytes))
    }

    fn player(id: crate::PlayerId, status: PlayerStatus, hand: Vec<Card>) -> PlayerState {
        PlayerState {
            id,
            display_name: "P".into(),
            kind: PlayerKind::Bot,
            status,
            hand,
            total_score: 0,
        }
    }

    /// Build a minimal valid in-play state by partitioning the canonical 36
    /// deck into player hands + a top discard + a remaining deck. The exact
    /// shape doesn't matter as long as the multiset is preserved.
    fn valid_state() -> GameState {
        let mut deck = create_deck_36();
        let p1_hand = vec![deck.pop().unwrap(), deck.pop().unwrap()];
        let p2_hand = vec![deck.pop().unwrap(), deck.pop().unwrap()];
        let top = deck.pop().unwrap();
        GameState {
            id: GameId::from_uuid(Uuid::nil()),
            round_id: RoundId::from_uuid(Uuid::nil()),
            players: vec![
                player(pid(1), PlayerStatus::Active, p1_hand),
                player(pid(2), PlayerStatus::Active, p2_hand),
            ],
            dealer_id: pid(1),
            current_player_id: pid(1),
            direction: Direction::Clockwise,
            deck,
            discard_pile: vec![top],
            declared_suit: None,
            phase: TurnPhase::Normal,
            round_number: 1,
            drawn_cards_this_turn: 0,
        }
    }

    fn assert_token(err: GameError, token: &'static str) {
        match err {
            GameError::InvariantViolation(t) => assert_eq!(t, token, "wrong token"),
            other => panic!("expected InvariantViolation({token:?}), got {other:?}"),
        }
    }

    #[test]
    fn valid_state_passes() {
        let s = valid_state();
        validate_state(&s).expect("baseline state must be valid");
    }

    #[test]
    fn missing_card_violates_count() {
        let mut s = valid_state();
        s.deck.pop();
        assert_token(validate_state(&s).unwrap_err(), "card_count");
    }

    #[test]
    fn duplicated_card_id_violates() {
        let mut s = valid_state();
        let dup = s.discard_pile[0];
        s.deck.push(dup);
        assert_token(validate_state(&s).unwrap_err(), "card_id_duplicate");
    }

    #[test]
    fn missing_suit_rank_pair_violates_multiset() {
        let mut s = valid_state();
        let removed = s.deck.pop().unwrap();
        s.deck.push(Card {
            id: crate::CardId::new(),
            suit: removed.suit,
            rank: match removed.rank {
                Rank::Ace => Rank::King,
                _ => Rank::Ace,
            },
        });
        assert_token(validate_state(&s).unwrap_err(), "card_multiset");
    }

    #[test]
    fn discard_empty_in_play_violates() {
        let mut s = valid_state();
        let removed = s.discard_pile.pop().unwrap();
        s.deck.push(removed);
        assert_token(validate_state(&s).unwrap_err(), "discard_empty_in_play");
    }

    #[test]
    fn discard_empty_after_round_finished_is_ok() {
        let mut s = valid_state();
        let removed = s.discard_pile.pop().unwrap();
        s.deck.push(removed);
        s.phase = TurnPhase::RoundFinished { winner_id: pid(1) };
        validate_state(&s).expect("round-finished snapshot tolerates empty discard");
    }

    #[test]
    fn current_player_must_exist() {
        let mut s = valid_state();
        s.current_player_id = pid(99);
        assert_token(validate_state(&s).unwrap_err(), "current_player_unknown");
    }

    #[test]
    fn current_player_must_be_active_in_play() {
        let mut s = valid_state();
        let salvaged = std::mem::take(&mut s.players[0].hand);
        s.players[0].status = PlayerStatus::Eliminated;
        s.deck.extend(salvaged);
        assert_token(validate_state(&s).unwrap_err(), "current_player_eliminated");
    }

    #[test]
    fn eliminated_holding_cards_violates_in_play() {
        let mut s = valid_state();
        s.players[1].status = PlayerStatus::Eliminated;
        assert_token(validate_state(&s).unwrap_err(), "eliminated_has_cards");
    }

    #[test]
    fn eliminated_holding_cards_violates_after_round_end() {
        // Even at RoundFinished the rule holds: the engine is expected to
        // have moved the hand into the discard pile already.
        let mut s = valid_state();
        s.players[1].status = PlayerStatus::Eliminated;
        s.phase = TurnPhase::RoundFinished { winner_id: pid(1) };
        assert_token(validate_state(&s).unwrap_err(), "eliminated_has_cards");
    }

    #[test]
    fn dealer_must_exist() {
        let mut s = valid_state();
        s.dealer_id = pid(99);
        assert_token(validate_state(&s).unwrap_err(), "dealer_unknown");
    }

    #[test]
    fn phase_player_must_match_current() {
        let mut s = valid_state();
        let eight_id = s.deck[0].id;
        s.phase = TurnPhase::MustCoverOwnEight {
            player_id: pid(2),
            eight_card_id: eight_id,
        };
        assert_token(validate_state(&s).unwrap_err(), "phase_player_mismatch");
    }

    #[test]
    fn round_finished_winner_must_exist() {
        let mut s = valid_state();
        s.phase = TurnPhase::RoundFinished { winner_id: pid(99) };
        assert_token(validate_state(&s).unwrap_err(), "phase_player_unknown");
    }
}
