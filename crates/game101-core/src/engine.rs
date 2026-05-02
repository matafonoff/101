use rand::Rng;

use crate::card::{Card, CardId, Rank, Suit};
use crate::command::GameCommand;
use crate::deck::shuffle_deck;
use crate::error::GameError;
use crate::event::{GameEvent, SeatHandSnapshot};
use crate::player::{PlayerId, PlayerStatus};
use crate::rules::Rules;
use crate::scoring::{apply_total_score_rule, finish_bonus, hand_score, ScoreRuleResult};
use crate::state::{next_active_index, GameState, TurnPhase};

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Whether `candidate` is a legal cover for `top` given the engine's
/// `declared_suit` (set by a prior queen) and the active rule set.
///
/// Pure function — no state mutation, no I/O.
pub fn can_cover(
    candidate: &Card,
    top: &Card,
    declared_suit: Option<Suit>,
    _rules: &Rules,
) -> bool {
    if candidate.rank == Rank::Queen {
        return true;
    }
    let effective_suit = declared_suit.unwrap_or(top.suit);
    candidate.suit == effective_suit || candidate.rank == top.rank
}

/// Validate `command` against `state` and produce the events that describe
/// the resulting transition.
///
/// `state` is borrowed; this function clones it internally and never mutates
/// the caller's value. Apply the returned events to the real state via
/// [`apply_events`] to advance it.
pub fn handle_command<R: Rng + ?Sized>(
    state: &GameState,
    command: GameCommand,
    rules: &Rules,
    rng: &mut R,
) -> Result<Vec<GameEvent>, GameError> {
    let mut sim = state.clone();
    let mut events: Vec<GameEvent> = Vec::new();

    match command {
        GameCommand::PlayCard {
            player_id,
            card_id,
            declared_suit,
        } => {
            handle_play_card(&mut sim, &mut events, rules, rng, player_id, card_id, declared_suit)?;
        }
        GameCommand::DrawCard { player_id } => {
            handle_draw_card(&mut sim, &mut events, player_id, rng)?;
        }
        GameCommand::EndTurn { player_id } => {
            handle_end_turn(&mut sim, &mut events, player_id)?;
        }
        GameCommand::KickPlayerAfk { player_id } => {
            handle_kick_player_afk(&mut sim, &mut events, player_id, rng)?;
        }
        GameCommand::ForfeitDisconnectedSeat { player_id } => {
            handle_forfeit_disconnected_seat(&mut sim, &mut events, player_id, rng)?;
        }
    }

    Ok(events)
}

/// Apply a single event to `state`, mutating it in place.
///
/// Deterministic: never consumes randomness. Events emitted by
/// [`handle_command`] carry enough payload (drawn cards, shuffled deck order)
/// to drive the same transition without an RNG.
pub fn apply_event(state: &mut GameState, event: &GameEvent) -> Result<(), GameError> {
    match event {
        GameEvent::CardPlayed {
            player_id,
            card,
            declared_suit,
        } => {
            let player = state
                .player_mut(*player_id)
                .ok_or(GameError::PlayerNotFound(*player_id))?;
            let pos = player
                .hand
                .iter()
                .position(|c| c.id == card.id)
                .ok_or(GameError::CardNotFound(card.id))?;
            player.hand.remove(pos);
            state.discard_pile.push(*card);
            state.declared_suit = *declared_suit;
            state.phase = match (card.rank, &state.phase) {
                (Rank::Eight, _) => TurnPhase::MustCoverOwnEight {
                    player_id: *player_id,
                    eight_card_id: card.id,
                },
                (_, TurnPhase::MustCoverOwnEight { .. }) => TurnPhase::Normal,
                (_, p) => p.clone(),
            };
        }
        GameEvent::CardsDrawn { player_id, cards } => {
            for expected in cards {
                let popped = state
                    .deck
                    .pop()
                    .ok_or(GameError::DeckEmptyInvariantBroken)?;
                debug_assert_eq!(popped.id, expected.id, "deck top mismatch in apply_event");
                state
                    .player_mut(*player_id)
                    .ok_or(GameError::PlayerNotFound(*player_id))?
                    .hand
                    .push(popped);
            }
            state.drawn_cards_this_turn += cards.len() as u32;
        }
        GameEvent::DeckShuffled { new_deck } => {
            let top = state
                .discard_pile
                .last()
                .cloned()
                .ok_or(GameError::DeckEmptyInvariantBroken)?;
            state.discard_pile = vec![top];
            state.deck = new_deck.clone();
        }
        GameEvent::SuitDeclared { suit, .. } => {
            state.declared_suit = Some(*suit);
        }
        GameEvent::DirectionChanged { new_direction } => {
            state.direction = *new_direction;
        }
        GameEvent::TurnChanged { next_player_id } => {
            state.current_player_id = *next_player_id;
            state.drawn_cards_this_turn = 0;
        }
        GameEvent::TurnSkipped { .. } => {}
        GameEvent::RoundStarted { .. } => {
            // Informational: state was constructed eagerly during dealing.
        }
        GameEvent::RoundFinished { winner_id, .. } => {
            state.phase = TurnPhase::RoundFinished {
                winner_id: *winner_id,
            };
        }
        GameEvent::RoundHandsSnapshot { .. } => {}
        GameEvent::ScoreApplied { player_id, total, .. } => {
            let player = state
                .player_mut(*player_id)
                .ok_or(GameError::PlayerNotFound(*player_id))?;
            player.total_score = *total;
        }
        GameEvent::PlayerEliminated { player_id } => {
            let folded = {
                let player = state
                    .player_mut(*player_id)
                    .ok_or(GameError::PlayerNotFound(*player_id))?;
                player.status = PlayerStatus::Eliminated;
                std::mem::take(&mut player.hand)
            };
            // When a player leaves the game their remaining cards merge
            // into the discard pile so the 36-card multiset stays balanced
            // (and the cards remain available if a refill is ever needed
            // before `start_next_round` rebuilds the deck). Order doesn't
            // matter — no command runs between `PlayerEliminated` and
            // `start_next_round`, and the next round's deal replaces the
            // pile entirely.
            state.discard_pile.extend(folded);
        }
        GameEvent::PlayerKickedAfk {
            player_id,
            returned_cards,
            resume_as_current,
        } => {
            let mut sorted_hand: Vec<CardId> = state
                .player(*player_id)
                .ok_or(GameError::PlayerNotFound(*player_id))?
                .hand
                .iter()
                .map(|c| c.id)
                .collect();
            let mut sorted_ret: Vec<CardId> = returned_cards.iter().map(|c| c.id).collect();
            sorted_hand.sort_by_key(|id| id.0);
            sorted_ret.sort_by_key(|id| id.0);
            if sorted_hand != sorted_ret {
                return Err(GameError::InvariantViolation("afk_kick_cards"));
            }

            {
                let player = state
                    .player_mut(*player_id)
                    .ok_or(GameError::PlayerNotFound(*player_id))?;
                player.status = PlayerStatus::Eliminated;
                player.hand.clear();
            }

            state.discard_pile.extend(returned_cards.iter().cloned());

            state.phase = TurnPhase::Normal;
            state.current_player_id = *resume_as_current;
            state.drawn_cards_this_turn = 0;
            if let Some(top) = state.discard_pile.last() {
                if top.rank != Rank::Queen {
                    state.declared_suit = None;
                }
            }
        }
        GameEvent::GameFinished { winner_id, .. } => {
            state.phase = TurnPhase::GameFinished {
                winner_id: *winner_id,
            };
        }
    }
    Ok(())
}

pub fn apply_events(state: &mut GameState, events: &[GameEvent]) -> Result<(), GameError> {
    for ev in events {
        apply_event(state, ev)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

fn emit_and_apply(
    sim: &mut GameState,
    events: &mut Vec<GameEvent>,
    event: GameEvent,
) -> Result<(), GameError> {
    apply_event(sim, &event)?;
    events.push(event);
    Ok(())
}

fn player_index(state: &GameState, player_id: PlayerId) -> Result<usize, GameError> {
    state
        .players
        .iter()
        .position(|p| p.id == player_id)
        .ok_or(GameError::PlayerNotFound(player_id))
}

fn ensure_in_play_phase(state: &GameState) -> Result<(), GameError> {
    match state.phase {
        TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. } => {
            Err(GameError::InvalidPhase)
        }
        _ => Ok(()),
    }
}

fn draw_with_refill<R: Rng + ?Sized>(
    sim: &mut GameState,
    events: &mut Vec<GameEvent>,
    player_id: PlayerId,
    count: usize,
    rng: &mut R,
) -> Result<(), GameError> {
    if count == 0 {
        return Ok(());
    }
    if sim.deck.len() < count {
        if sim.discard_pile.len() < 2 {
            return Err(GameError::DeckEmptyInvariantBroken);
        }
        let mut to_recycle: Vec<Card> =
            sim.discard_pile[..sim.discard_pile.len() - 1].to_vec();
        shuffle_deck(&mut to_recycle, rng);

        let mut new_deck = to_recycle;
        new_deck.extend(sim.deck.iter().cloned());
        shuffle_deck(&mut new_deck, rng);

        emit_and_apply(sim, events, GameEvent::DeckShuffled { new_deck })?;
    }

    if sim.deck.len() < count {
        return Err(GameError::DeckEmptyInvariantBroken);
    }

    let len = sim.deck.len();
    let cards: Vec<Card> = sim.deck[len - count..].iter().rev().cloned().collect();
    emit_and_apply(
        sim,
        events,
        GameEvent::CardsDrawn { player_id, cards },
    )?;
    Ok(())
}

fn handle_play_card<R: Rng + ?Sized>(
    sim: &mut GameState,
    events: &mut Vec<GameEvent>,
    rules: &Rules,
    rng: &mut R,
    player_id: PlayerId,
    card_id: CardId,
    command_declared_suit: Option<Suit>,
) -> Result<(), GameError> {
    if sim.current_player_id != player_id {
        return Err(GameError::NotPlayerTurn);
    }
    ensure_in_play_phase(sim)?;

    let player_idx = player_index(sim, player_id)?;
    let card = sim.players[player_idx]
        .hand
        .iter()
        .find(|c| c.id == card_id)
        .cloned()
        .ok_or(GameError::CardNotFound(card_id))?;

    let top_discard = sim
        .discard_pile
        .last()
        .cloned()
        .ok_or(GameError::DeckEmptyInvariantBroken)?;

    if !can_cover(&card, &top_discard, sim.declared_suit, rules) {
        return Err(GameError::InvalidMove);
    }

    let is_queen = card.rank == Rank::Queen;
    // Queen as the only remaining card ends the round — no next player needs a declared suit.
    let queen_finishes_round = is_queen && sim.players[player_idx].hand.len() == 1;

    if is_queen && command_declared_suit.is_none() && !queen_finishes_round {
        return Err(GameError::MustChooseSuit);
    }
    if !is_queen && command_declared_suit.is_some() {
        return Err(GameError::InvalidMove);
    }

    let event_declared_suit = if is_queen { command_declared_suit } else { None };

    emit_and_apply(
        sim,
        events,
        GameEvent::CardPlayed {
            player_id,
            card,
            declared_suit: event_declared_suit,
        },
    )?;

    let is_king_of_spades = card.rank == Rank::King && card.suit == Suit::Spades;
    let penalty_draw = match card.rank {
        Rank::Six => Some(rules.six_penalty_draw as usize),
        Rank::Seven => Some(rules.seven_penalty_draw as usize),
        Rank::King if is_king_of_spades => Some(rules.king_of_spades_penalty_draw as usize),
        _ => None,
    };
    let is_skip_special =
        penalty_draw.is_some() || card.rank == Rank::Ace;

    if let Some(count) = penalty_draw {
        let next_idx = next_active_index(&sim.players, player_idx, sim.direction);
        let next_id = sim.players[next_idx].id;
        draw_with_refill(sim, events, next_id, count, rng)?;
        emit_and_apply(
            sim,
            events,
            GameEvent::TurnSkipped { player_id: next_id },
        )?;
    } else if card.rank == Rank::Ace {
        let next_idx = next_active_index(&sim.players, player_idx, sim.direction);
        let next_id = sim.players[next_idx].id;
        emit_and_apply(
            sim,
            events,
            GameEvent::TurnSkipped { player_id: next_id },
        )?;
    } else if is_queen && !queen_finishes_round {
        let suit = command_declared_suit.expect("queen w/o declared_suit was rejected above");
        emit_and_apply(
            sim,
            events,
            GameEvent::SuitDeclared { player_id, suit },
        )?;
    } else if card.rank == Rank::Ten && rules.ten_reverses_direction {
        let new_direction = sim.direction.reversed();
        emit_and_apply(
            sim,
            events,
            GameEvent::DirectionChanged { new_direction },
        )?;
    }

    if matches!(sim.phase, TurnPhase::MustCoverOwnEight { .. }) {
        // Cannot finish on an 8: phase keeps the same player on their turn
        // until they cover. No round-end check here.
        return Ok(());
    }

    let duel_return = is_skip_special && sim.is_duel();
    let player_hand_empty = sim.players[player_idx].hand.is_empty();

    // Duel last special: turn returns to the playing player, who must draw
    // and continue. Stage 04 contract preserved.
    if duel_return && player_hand_empty {
        emit_and_apply(
            sim,
            events,
            GameEvent::TurnChanged { next_player_id: player_id },
        )?;
        draw_with_refill(sim, events, player_id, 1, rng)?;
        return Ok(());
    }

    // Otherwise, an empty hand means the round ends. All special-card side
    // effects (penalty draw to opponent, skip, suit declaration, direction
    // change) have already been emitted above, so scoring sees their result.
    if player_hand_empty {
        finalize_round(sim, events, player_id, &card)?;
        return Ok(());
    }

    let next_player_id = if is_skip_special {
        if duel_return {
            player_id
        } else {
            let next_idx = next_active_index(&sim.players, player_idx, sim.direction);
            let after_skip_idx = next_active_index(&sim.players, next_idx, sim.direction);
            sim.players[after_skip_idx].id
        }
    } else {
        let next_idx = next_active_index(&sim.players, player_idx, sim.direction);
        sim.players[next_idx].id
    };

    emit_and_apply(
        sim,
        events,
        GameEvent::TurnChanged { next_player_id },
    )?;

    Ok(())
}

/// Finalize a round after the winning play's side effects are emitted.
///
/// Emits `RoundFinished` first (so the simulated phase becomes
/// `RoundFinished` for the rest of the apply chain), then a `ScoreApplied`
/// per active player, then `PlayerEliminated` for any newly-eliminated
/// player. Game-end detection is deferred to `start_next_round`.
fn finalize_round(
    sim: &mut GameState,
    events: &mut Vec<GameEvent>,
    winner_id: PlayerId,
    last_card: &Card,
) -> Result<(), GameError> {
    let round_id = sim.round_id;
    emit_and_apply(
        sim,
        events,
        GameEvent::RoundFinished { winner_id, round_id },
    )?;

    let seat_snapshots: Vec<SeatHandSnapshot> = sim
        .players
        .iter()
        .filter(|p| p.status == PlayerStatus::Active)
        .map(|p| SeatHandSnapshot {
            player_id: p.id,
            cards: p.hand.clone(),
        })
        .collect();
    emit_and_apply(
        sim,
        events,
        GameEvent::RoundHandsSnapshot {
            seats: seat_snapshots,
        },
    )?;

    let active_ids: Vec<PlayerId> = sim
        .players
        .iter()
        .filter(|p| p.status == PlayerStatus::Active)
        .map(|p| p.id)
        .collect();

    for pid in active_ids {
        let player = sim.player(pid).expect("active player still present");
        let prev_total = player.total_score;
        let delta = if pid == winner_id {
            finish_bonus(last_card)
        } else {
            hand_score(&player.hand)
        };
        let provisional = prev_total + delta;
        let (new_total, eliminate) = match apply_total_score_rule(provisional) {
            ScoreRuleResult::Reset => (0, false),
            ScoreRuleResult::Continue => (provisional, false),
            ScoreRuleResult::Eliminate => (provisional, true),
        };
        emit_and_apply(
            sim,
            events,
            GameEvent::ScoreApplied {
                player_id: pid,
                delta,
                total: new_total,
            },
        )?;
        if eliminate {
            emit_and_apply(
                sim,
                events,
                GameEvent::PlayerEliminated { player_id: pid },
            )?;
        }
    }

    Ok(())
}

fn handle_draw_card<R: Rng + ?Sized>(
    sim: &mut GameState,
    events: &mut Vec<GameEvent>,
    player_id: PlayerId,
    rng: &mut R,
) -> Result<(), GameError> {
    if sim.current_player_id != player_id {
        return Err(GameError::NotPlayerTurn);
    }
    ensure_in_play_phase(sim)?;

    // Outside `MustCoverOwnEight`, a covering turn allows **one** voluntary
    // draw from the deck; then the player must play a legal card or end the
    // turn (pass). Repeated draws while covering an own eight stay unlimited
    // until a legal cover is found — same as before.
    if !matches!(sim.phase, TurnPhase::MustCoverOwnEight { .. })
        && sim.drawn_cards_this_turn >= 1
    {
        return Err(GameError::AlreadyDrewThisTurn);
    }

    draw_with_refill(sim, events, player_id, 1, rng)?;
    Ok(())
}

fn handle_end_turn(
    sim: &mut GameState,
    events: &mut Vec<GameEvent>,
    player_id: PlayerId,
) -> Result<(), GameError> {
    if sim.current_player_id != player_id {
        return Err(GameError::NotPlayerTurn);
    }
    ensure_in_play_phase(sim)?;

    if matches!(sim.phase, TurnPhase::MustCoverOwnEight { .. }) {
        return Err(GameError::CannotEndTurn);
    }
    if sim.drawn_cards_this_turn == 0 {
        return Err(GameError::CannotEndTurn);
    }

    let player_idx = player_index(sim, player_id)?;
    let next_idx = next_active_index(&sim.players, player_idx, sim.direction);
    let next_player_id = sim.players[next_idx].id;
    emit_and_apply(
        sim,
        events,
        GameEvent::TurnChanged { next_player_id },
    )?;
    Ok(())
}

fn handle_forfeit_disconnected_seat<R: Rng + ?Sized>(
    sim: &mut GameState,
    events: &mut Vec<GameEvent>,
    player_id: PlayerId,
    rng: &mut R,
) -> Result<(), GameError> {
    ensure_in_play_phase(sim)?;

    let player_idx = player_index(sim, player_id)?;
    if sim.players[player_idx].status != PlayerStatus::Active {
        return Err(GameError::InvalidMove);
    }

    if sim.current_player_id == player_id {
        return handle_kick_player_afk(sim, events, player_id, rng);
    }

    emit_and_apply(sim, events, GameEvent::PlayerEliminated { player_id })?;

    if sim.active_players_count() <= 1 {
        let winner_id = sim
            .players
            .iter()
            .filter(|p| p.status == PlayerStatus::Active)
            .map(|p| p.id)
            .next()
            .ok_or(GameError::InvariantViolation("forfeit_no_winner"))?;
        let last_card = *sim
            .discard_pile
            .last()
            .ok_or(GameError::DeckEmptyInvariantBroken)?;
        finalize_round(sim, events, winner_id, &last_card)?;
    }

    Ok(())
}

fn handle_kick_player_afk<R: Rng + ?Sized>(
    sim: &mut GameState,
    events: &mut Vec<GameEvent>,
    player_id: PlayerId,
    rng: &mut R,
) -> Result<(), GameError> {
    if sim.current_player_id != player_id {
        return Err(GameError::NotPlayerTurn);
    }
    ensure_in_play_phase(sim)?;

    let player_idx = player_index(sim, player_id)?;
    if sim.players[player_idx].status != PlayerStatus::Active {
        return Err(GameError::InvalidMove);
    }

    let mut returned_cards: Vec<Card> = sim.players[player_idx].hand.clone();
    shuffle_deck(&mut returned_cards, rng);

    let resume_as_current =
        sim.players[next_active_index(&sim.players, player_idx, sim.direction)].id;

    emit_and_apply(
        sim,
        events,
        GameEvent::PlayerKickedAfk {
            player_id,
            returned_cards,
            resume_as_current,
        },
    )?;

    if sim.active_players_count() <= 1 {
        let winner_id = sim
            .players
            .iter()
            .filter(|p| p.status == PlayerStatus::Active)
            .map(|p| p.id)
            .next()
            .ok_or(GameError::InvariantViolation("afk_no_winner"))?;
        let last_card = *sim
            .discard_pile
            .last()
            .ok_or(GameError::DeckEmptyInvariantBroken)?;
        finalize_round(sim, events, winner_id, &last_card)?;
    }

    Ok(())
}

#[cfg(test)]
#[allow(clippy::clone_on_copy, clippy::field_reassign_with_default, dead_code)]
mod tests {
    use super::*;
    use crate::card::{Card, CardId, Rank, Suit};
    use crate::player::{PlayerKind, PlayerState, PlayerStatus};
    use crate::state::{Direction, GameId, RoundId};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use uuid::Uuid;

    fn pid(byte: u8) -> PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        PlayerId::from_uuid(Uuid::from_bytes(bytes))
    }

    fn card(suit: Suit, rank: Rank) -> Card {
        Card {
            id: CardId::new(),
            suit,
            rank,
        }
    }

    /// Generic non-special filler card used to keep a player's hand
    /// non-empty after they play a card-under-test, so round-end logic
    /// doesn't kick in during turn-engine tests.
    fn filler() -> Card {
        card(Suit::Spades, Rank::Jack)
    }

    fn seeded_rng() -> StdRng {
        StdRng::seed_from_u64(0xBADCAFE)
    }

    fn make_player(id: PlayerId, hand: Vec<Card>) -> PlayerState {
        PlayerState {
            id,
            display_name: format!("P{:?}", id),
            kind: PlayerKind::Bot,
            status: PlayerStatus::Active,
            hand,
            total_score: 0,
        }
    }

    /// Build a controlled `GameState` for engine tests without going through
    /// `start_new_game`. Defaults are minimal; tests override what they need.
    struct Fixture {
        players: Vec<PlayerState>,
        current_idx: usize,
        direction: Direction,
        deck: Vec<Card>,
        discard_pile: Vec<Card>,
        declared_suit: Option<Suit>,
        phase: TurnPhase,
        drawn_cards_this_turn: u32,
    }

    impl Fixture {
        fn new(players: Vec<PlayerState>, top_discard: Card) -> Self {
            Self {
                players,
                current_idx: 0,
                direction: Direction::Clockwise,
                deck: Vec::new(),
                discard_pile: vec![top_discard],
                declared_suit: None,
                phase: TurnPhase::Normal,
                drawn_cards_this_turn: 0,
            }
        }

        fn current(mut self, idx: usize) -> Self {
            self.current_idx = idx;
            self
        }

        fn direction(mut self, dir: Direction) -> Self {
            self.direction = dir;
            self
        }

        fn deck(mut self, deck: Vec<Card>) -> Self {
            self.deck = deck;
            self
        }

        fn declared_suit(mut self, suit: Suit) -> Self {
            self.declared_suit = Some(suit);
            self
        }

        fn phase(mut self, phase: TurnPhase) -> Self {
            self.phase = phase;
            self
        }

        fn drawn(mut self, n: u32) -> Self {
            self.drawn_cards_this_turn = n;
            self
        }

        fn build(self) -> GameState {
            let dealer = self.players.first().expect("players").id;
            let current = self.players[self.current_idx].id;
            GameState {
                id: GameId::from_uuid(Uuid::nil()),
                round_id: RoundId::from_uuid(Uuid::nil()),
                players: self.players,
                dealer_id: dealer,
                current_player_id: current,
                direction: self.direction,
                deck: self.deck,
                discard_pile: self.discard_pile,
                declared_suit: self.declared_suit,
                phase: self.phase,
                round_number: 1,
                drawn_cards_this_turn: self.drawn_cards_this_turn,
            }
        }
    }

    fn three_player_fixture(
        hands: [Vec<Card>; 3],
        top_discard: Card,
    ) -> Fixture {
        let [h1, h2, h3] = hands;
        Fixture::new(
            vec![
                make_player(pid(1), h1),
                make_player(pid(2), h2),
                make_player(pid(3), h3),
            ],
            top_discard,
        )
    }

    fn duel_fixture(
        hand_a: Vec<Card>,
        hand_b: Vec<Card>,
        top_discard: Card,
    ) -> Fixture {
        Fixture::new(
            vec![make_player(pid(1), hand_a), make_player(pid(2), hand_b)],
            top_discard,
        )
    }

    fn round_trip_apply(state: &GameState, events: &[GameEvent]) -> GameState {
        let mut copy = state.clone();
        apply_events(&mut copy, events).expect("apply_events ok");
        copy
    }

    // -----------------------------------------------------------------------
    // can_cover units
    // -----------------------------------------------------------------------

    #[test]
    fn can_cover_queen_covers_anything() {
        let rules = Rules::default();
        let top = card(Suit::Spades, Rank::Eight);
        let q_clubs = card(Suit::Clubs, Rank::Queen);
        assert!(can_cover(&q_clubs, &top, None, &rules));
        let declared = Some(Suit::Hearts);
        assert!(can_cover(&q_clubs, &top, declared, &rules));
    }

    #[test]
    fn can_cover_same_suit_or_rank() {
        let rules = Rules::default();
        let top = card(Suit::Hearts, Rank::Seven);
        assert!(can_cover(&card(Suit::Hearts, Rank::Six), &top, None, &rules));
        assert!(can_cover(&card(Suit::Spades, Rank::Seven), &top, None, &rules));
    }

    #[test]
    fn can_cover_declared_suit_overrides_top_suit() {
        let rules = Rules::default();
        let top = card(Suit::Spades, Rank::Eight);
        let declared = Some(Suit::Hearts);
        assert!(can_cover(&card(Suit::Hearts, Rank::Six), &top, declared, &rules));
        assert!(!can_cover(&card(Suit::Spades, Rank::Six), &top, declared, &rules));
    }

    #[test]
    fn can_cover_mismatch_rejected() {
        let rules = Rules::default();
        let top = card(Suit::Hearts, Rank::Seven);
        assert!(!can_cover(&card(Suit::Spades, Rank::Six), &top, None, &rules));
    }

    // -----------------------------------------------------------------------
    // PlayCard validation
    // -----------------------------------------------------------------------

    #[test]
    fn out_of_turn_rejected() {
        let c = card(Suit::Hearts, Rank::Six);
        let state = three_player_fixture(
            [vec![], vec![c.clone()], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let cmd = GameCommand::PlayCard {
            player_id: pid(2),
            card_id: c.id,
            declared_suit: None,
        };
        assert_eq!(
            handle_command(&state, cmd, &Rules::default(), &mut rng).unwrap_err(),
            GameError::NotPlayerTurn,
        );
    }

    #[test]
    fn unknown_card_rejected() {
        let state = three_player_fixture(
            [vec![card(Suit::Hearts, Rank::Six)], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let bogus = CardId::new();
        let mut rng = seeded_rng();
        let cmd = GameCommand::PlayCard {
            player_id: pid(1),
            card_id: bogus,
            declared_suit: None,
        };
        assert_eq!(
            handle_command(&state, cmd, &Rules::default(), &mut rng).unwrap_err(),
            GameError::CardNotFound(bogus),
        );
    }

    #[test]
    fn non_covering_card_rejected() {
        let bad = card(Suit::Spades, Rank::Six);
        let state = three_player_fixture(
            [vec![bad.clone()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let cmd = GameCommand::PlayCard {
            player_id: pid(1),
            card_id: bad.id,
            declared_suit: None,
        };
        assert_eq!(
            handle_command(&state, cmd, &Rules::default(), &mut rng).unwrap_err(),
            GameError::InvalidMove,
        );
    }

    #[test]
    fn queen_without_declared_suit_rejected_when_not_finishing() {
        let q = card(Suit::Hearts, Rank::Queen);
        let state = three_player_fixture(
            [vec![q.clone(), filler()], vec![], vec![]],
            card(Suit::Spades, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let cmd = GameCommand::PlayCard {
            player_id: pid(1),
            card_id: q.id,
            declared_suit: None,
        };
        assert_eq!(
            handle_command(&state, cmd, &Rules::default(), &mut rng).unwrap_err(),
            GameError::MustChooseSuit,
        );
    }

    #[test]
    fn queen_last_card_without_declared_suit_finishes_round() {
        let q = card(Suit::Hearts, Rank::Queen);
        let state = three_player_fixture(
            [vec![q.clone()], vec![card(Suit::Clubs, Rank::Six)], vec![]],
            card(Suit::Spades, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: q.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(
            events
                .iter()
                .any(|e| matches!(e, GameEvent::RoundFinished { winner_id, .. } if *winner_id == pid(1))),
            "expected round to finish without suit choice"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, GameEvent::SuitDeclared { .. })),
            "no SuitDeclared when queen ends the round"
        );
    }

    #[test]
    fn non_queen_with_declared_suit_rejected() {
        let six = card(Suit::Hearts, Rank::Six);
        let state = three_player_fixture(
            [vec![six.clone()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(vec![card(Suit::Clubs, Rank::Nine)])
        .build();
        let mut rng = seeded_rng();
        let cmd = GameCommand::PlayCard {
            player_id: pid(1),
            card_id: six.id,
            declared_suit: Some(Suit::Spades),
        };
        assert_eq!(
            handle_command(&state, cmd, &Rules::default(), &mut rng).unwrap_err(),
            GameError::InvalidMove,
        );
    }

    #[test]
    fn queen_play_sets_declared_suit_event() {
        let q = card(Suit::Hearts, Rank::Queen);
        let state = three_player_fixture(
            [vec![q.clone(), filler()], vec![], vec![]],
            card(Suit::Spades, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: q.id,
                declared_suit: Some(Suit::Clubs),
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(matches!(events[0], GameEvent::CardPlayed { ref card, declared_suit: Some(Suit::Clubs), .. } if card.id == q.id));
        assert!(events.iter().any(|e| matches!(e, GameEvent::SuitDeclared { suit: Suit::Clubs, .. })));
        assert!(matches!(events.last(), Some(GameEvent::TurnChanged { next_player_id }) if *next_player_id == pid(2)));

        let after = round_trip_apply(&state, &events);
        assert_eq!(after.declared_suit, Some(Suit::Clubs));
        assert_eq!(after.current_player_id, pid(2));
    }

    // -----------------------------------------------------------------------
    // Special-card effects (3-player)
    // -----------------------------------------------------------------------

    fn deck_with_top_cards(top_to_bottom: Vec<Card>) -> Vec<Card> {
        // Convention: last element of Vec = top of deck.
        top_to_bottom.into_iter().rev().collect()
    }

    #[test]
    fn play_six_makes_next_draw_one_and_skips() {
        let six = card(Suit::Hearts, Rank::Six);
        let drawn = card(Suit::Diamonds, Rank::Nine);
        let state = three_player_fixture(
            [vec![six.clone(), filler()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![drawn.clone()]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: six.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::CardsDrawn { player_id, cards } if *player_id == pid(2) && cards.len() == 1
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::TurnSkipped { player_id } if *player_id == pid(2)
        )));
        assert!(matches!(
            events.last(),
            Some(GameEvent::TurnChanged { next_player_id }) if *next_player_id == pid(3)
        ));

        let after = round_trip_apply(&state, &events);
        assert_eq!(after.current_player_id, pid(3));
        assert_eq!(after.player(pid(2)).unwrap().hand.len(), 1);
        assert_eq!(after.player(pid(2)).unwrap().hand[0].id, drawn.id);
    }

    #[test]
    fn play_seven_makes_next_draw_two_and_skips() {
        let seven = card(Suit::Hearts, Rank::Seven);
        let state = three_player_fixture(
            [vec![seven.clone(), filler()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![
            card(Suit::Clubs, Rank::Nine),
            card(Suit::Diamonds, Rank::Nine),
        ]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: seven.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::CardsDrawn { player_id, cards } if *player_id == pid(2) && cards.len() == 2
        )));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.current_player_id, pid(3));
        assert_eq!(after.player(pid(2)).unwrap().hand.len(), 2);
    }

    #[test]
    fn play_king_of_spades_makes_next_draw_four_and_skips() {
        let kings = card(Suit::Spades, Rank::King);
        let state = three_player_fixture(
            [vec![kings.clone(), filler()], vec![], vec![]],
            card(Suit::Spades, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![
            card(Suit::Clubs, Rank::Nine),
            card(Suit::Diamonds, Rank::Nine),
            card(Suit::Hearts, Rank::Nine),
            card(Suit::Clubs, Rank::Six),
        ]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: kings.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::CardsDrawn { player_id, cards } if *player_id == pid(2) && cards.len() == 4
        )));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.player(pid(2)).unwrap().hand.len(), 4);
        assert_eq!(after.current_player_id, pid(3));
    }

    #[test]
    fn play_king_non_spades_no_penalty() {
        let kh = card(Suit::Hearts, Rank::King);
        let state = three_player_fixture(
            [vec![kh.clone(), filler()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: kh.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(!events.iter().any(|e| matches!(e, GameEvent::CardsDrawn { .. })));
        assert!(!events.iter().any(|e| matches!(e, GameEvent::TurnSkipped { .. })));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.current_player_id, pid(2));
    }

    #[test]
    fn play_ace_skips_next_no_draw() {
        let ace = card(Suit::Hearts, Rank::Ace);
        let state = three_player_fixture(
            [vec![ace.clone(), filler()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: ace.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::TurnSkipped { player_id } if *player_id == pid(2)
        )));
        assert!(!events.iter().any(|e| matches!(e, GameEvent::CardsDrawn { .. })));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.current_player_id, pid(3));
    }

    #[test]
    fn play_ten_reverses_direction_when_enabled() {
        let ten = card(Suit::Hearts, Rank::Ten);
        let state = three_player_fixture(
            [vec![ten.clone(), filler()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let mut rules = Rules::default();
        rules.ten_reverses_direction = true;
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: ten.id,
                declared_suit: None,
            },
            &rules,
            &mut rng,
        )
        .expect("ok");

        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::DirectionChanged { new_direction: Direction::CounterClockwise }
        )));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.direction, Direction::CounterClockwise);
        assert_eq!(after.current_player_id, pid(3));
    }

    #[test]
    fn play_ten_does_not_reverse_when_disabled() {
        let ten = card(Suit::Hearts, Rank::Ten);
        let state = three_player_fixture(
            [vec![ten.clone(), filler()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: ten.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(!events.iter().any(|e| matches!(e, GameEvent::DirectionChanged { .. })));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.direction, Direction::Clockwise);
        assert_eq!(after.current_player_id, pid(2));
    }

    // -----------------------------------------------------------------------
    // Eight phase
    // -----------------------------------------------------------------------

    #[test]
    fn play_eight_enters_must_cover() {
        let eight = card(Suit::Hearts, Rank::Eight);
        let state = three_player_fixture(
            [vec![eight.clone()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: eight.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(!events.iter().any(|e| matches!(e, GameEvent::TurnChanged { .. })));
        let after = round_trip_apply(&state, &events);
        match after.phase {
            TurnPhase::MustCoverOwnEight {
                player_id,
                eight_card_id,
            } => {
                assert_eq!(player_id, pid(1));
                assert_eq!(eight_card_id, eight.id);
            }
            other => panic!("expected MustCoverOwnEight, got {:?}", other),
        }
        assert_eq!(after.current_player_id, pid(1));
    }

    #[test]
    fn end_turn_in_must_cover_phase_rejected() {
        let eight = card(Suit::Hearts, Rank::Eight);
        let state = three_player_fixture(
            [vec![card(Suit::Hearts, Rank::Six)], vec![], vec![]],
            eight.clone(),
        )
        .phase(TurnPhase::MustCoverOwnEight {
            player_id: pid(1),
            eight_card_id: eight.id,
        })
        .drawn(1)
        .build();
        let mut rng = seeded_rng();
        let err = handle_command(
            &state,
            GameCommand::EndTurn { player_id: pid(1) },
            &Rules::default(),
            &mut rng,
        )
        .unwrap_err();
        assert_eq!(err, GameError::CannotEndTurn);
    }

    #[test]
    fn draw_card_in_must_cover_phase_allowed() {
        let eight = card(Suit::Hearts, Rank::Eight);
        let drawn = card(Suit::Diamonds, Rank::Six);
        let state = three_player_fixture([vec![], vec![], vec![]], eight.clone())
            .phase(TurnPhase::MustCoverOwnEight {
                player_id: pid(1),
                eight_card_id: eight.id,
            })
            .deck(deck_with_top_cards(vec![drawn.clone()]))
            .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::DrawCard { player_id: pid(1) },
            &Rules::default(),
            &mut rng,
        )
        .expect("draw allowed in must-cover");
        let after = round_trip_apply(&state, &events);
        // phase preserved
        assert!(matches!(after.phase, TurnPhase::MustCoverOwnEight { .. }));
        assert_eq!(after.player(pid(1)).unwrap().hand.last().unwrap().id, drawn.id);
        assert_eq!(after.drawn_cards_this_turn, 1);
    }

    #[test]
    fn cover_eight_with_non_eight_returns_to_normal_phase() {
        let eight = card(Suit::Hearts, Rank::Eight);
        let cover = card(Suit::Hearts, Rank::Nine);
        let state = three_player_fixture(
            [vec![cover.clone(), filler()], vec![], vec![]],
            eight.clone(),
        )
        .phase(TurnPhase::MustCoverOwnEight {
            player_id: pid(1),
            eight_card_id: eight.id,
        })
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: cover.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.phase, TurnPhase::Normal);
        assert_eq!(after.current_player_id, pid(2));
    }

    #[test]
    fn cover_eight_with_eight_keeps_must_cover_phase() {
        let first_eight = card(Suit::Hearts, Rank::Eight);
        let second_eight = card(Suit::Hearts, Rank::Eight);
        let state = three_player_fixture(
            [vec![second_eight.clone()], vec![], vec![]],
            first_eight.clone(),
        )
        .phase(TurnPhase::MustCoverOwnEight {
            player_id: pid(1),
            eight_card_id: first_eight.id,
        })
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: second_eight.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");
        let after = round_trip_apply(&state, &events);
        match after.phase {
            TurnPhase::MustCoverOwnEight {
                player_id,
                eight_card_id,
            } => {
                assert_eq!(player_id, pid(1));
                assert_eq!(eight_card_id, second_eight.id);
            }
            other => panic!("expected MustCoverOwnEight, got {:?}", other),
        }
        assert_eq!(after.current_player_id, pid(1));
    }

    // -----------------------------------------------------------------------
    // Draw / EndTurn
    // -----------------------------------------------------------------------

    #[test]
    fn draw_card_keeps_turn_and_increments_counter() {
        let drawn = card(Suit::Diamonds, Rank::Nine);
        let state = three_player_fixture(
            [vec![], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![drawn.clone()]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::DrawCard { player_id: pid(1) },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");
        assert!(!events.iter().any(|e| matches!(e, GameEvent::TurnChanged { .. })));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.current_player_id, pid(1));
        assert_eq!(after.drawn_cards_this_turn, 1);
        assert_eq!(after.player(pid(1)).unwrap().hand[0].id, drawn.id);
    }

    #[test]
    fn second_draw_in_normal_phase_rejected() {
        let first = card(Suit::Diamonds, Rank::Nine);
        let second = card(Suit::Clubs, Rank::Six);
        let state = three_player_fixture(
            [vec![], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![second.clone(), first.clone()]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::DrawCard { player_id: pid(1) },
            &Rules::default(),
            &mut rng,
        )
        .expect("first draw ok");
        let mid = round_trip_apply(&state, &events);
        assert_eq!(mid.drawn_cards_this_turn, 1);
        assert_eq!(
            handle_command(
                &mid,
                GameCommand::DrawCard { player_id: pid(1) },
                &Rules::default(),
                &mut rng,
            )
            .unwrap_err(),
            GameError::AlreadyDrewThisTurn,
        );
    }

    #[test]
    fn second_draw_in_must_cover_phase_allowed() {
        let eight = card(Suit::Hearts, Rank::Eight);
        let drawn1 = card(Suit::Diamonds, Rank::Nine);
        let drawn2 = card(Suit::Clubs, Rank::Six);
        let state = three_player_fixture([vec![], vec![], vec![]], eight.clone())
            .phase(TurnPhase::MustCoverOwnEight {
                player_id: pid(1),
                eight_card_id: eight.id,
            })
            .deck(deck_with_top_cards(vec![drawn2.clone(), drawn1.clone()]))
            .build();
        let mut rng = seeded_rng();
        let ev1 = handle_command(
            &state,
            GameCommand::DrawCard { player_id: pid(1) },
            &Rules::default(),
            &mut rng,
        )
        .expect("first draw in must-cover");
        let mid = round_trip_apply(&state, &ev1);
        assert_eq!(mid.drawn_cards_this_turn, 1);
        let ev2 = handle_command(
            &mid,
            GameCommand::DrawCard { player_id: pid(1) },
            &Rules::default(),
            &mut rng,
        )
        .expect("second draw in must-cover still ok");
        let after = round_trip_apply(&mid, &ev2);
        assert_eq!(after.drawn_cards_this_turn, 2);
        assert_eq!(after.player(pid(1)).unwrap().hand.len(), 2);
    }

    #[test]
    fn end_turn_before_drawing_rejected() {
        let state = three_player_fixture(
            [vec![card(Suit::Hearts, Rank::Six)], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        assert_eq!(
            handle_command(
                &state,
                GameCommand::EndTurn { player_id: pid(1) },
                &Rules::default(),
                &mut rng,
            )
            .unwrap_err(),
            GameError::CannotEndTurn,
        );
    }

    #[test]
    fn end_turn_after_draw_advances() {
        let state = three_player_fixture(
            [vec![card(Suit::Hearts, Rank::Six)], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .drawn(1)
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::EndTurn { player_id: pid(1) },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");
        assert!(matches!(
            events.last(),
            Some(GameEvent::TurnChanged { next_player_id }) if *next_player_id == pid(2)
        ));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.current_player_id, pid(2));
        assert_eq!(after.drawn_cards_this_turn, 0);
    }

    // -----------------------------------------------------------------------
    // Refill during draw
    // -----------------------------------------------------------------------

    #[test]
    fn deck_refill_during_draw_works() {
        let bottom = card(Suit::Diamonds, Rank::Six);
        let middle = card(Suit::Clubs, Rank::Nine);
        let top_discard = card(Suit::Hearts, Rank::Nine);
        let state = three_player_fixture(
            [vec![], vec![], vec![]],
            top_discard.clone(),
        )
        // Empty deck, but discard pile has bottom + middle + top so refill can
        // reclaim 2 cards.
        .build();
        let state = {
            let mut s = state;
            s.discard_pile = vec![bottom.clone(), middle.clone(), top_discard.clone()];
            s.deck.clear();
            s
        };

        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::DrawCard { player_id: pid(1) },
            &Rules::default(),
            &mut rng,
        )
        .expect("refill+draw ok");

        assert!(events.iter().any(|e| matches!(e, GameEvent::DeckShuffled { .. })));
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::CardsDrawn { player_id, cards } if *player_id == pid(1) && cards.len() == 1
        )));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.discard_pile, vec![top_discard]);
        assert_eq!(after.player(pid(1)).unwrap().hand.len(), 1);
        // Combined deck (post-draw) + new card in hand reconstruct the recycled set.
        let mut all_card_ids: Vec<CardId> =
            after.deck.iter().map(|c| c.id).collect();
        all_card_ids.extend(after.player(pid(1)).unwrap().hand.iter().map(|c| c.id));
        all_card_ids.sort_by_key(|id| id.0.as_u128());
        let mut expected = vec![bottom.id, middle.id];
        expected.sort_by_key(|id| id.0.as_u128());
        assert_eq!(all_card_ids, expected);
    }

    // -----------------------------------------------------------------------
    // Duel logic
    // -----------------------------------------------------------------------

    fn duel_after(events: &[GameEvent], state: &GameState) -> GameState {
        round_trip_apply(state, events)
    }

    #[test]
    fn duel_six_returns_turn_to_player() {
        let six = card(Suit::Hearts, Rank::Six);
        let drawn = card(Suit::Diamonds, Rank::Nine);
        let state = duel_fixture(
            vec![six.clone(), card(Suit::Hearts, Rank::Nine)],
            vec![],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![drawn.clone()]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: six.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");
        let after = duel_after(&events, &state);
        assert_eq!(after.current_player_id, pid(1), "turn returns to playing player");
        assert_eq!(after.player(pid(2)).unwrap().hand.len(), 1);
        assert_eq!(after.player(pid(1)).unwrap().hand.len(), 1);
    }

    #[test]
    fn duel_seven_returns_turn_to_player() {
        let seven = card(Suit::Hearts, Rank::Seven);
        let state = duel_fixture(
            vec![seven.clone(), card(Suit::Hearts, Rank::Nine)],
            vec![],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![
            card(Suit::Clubs, Rank::Nine),
            card(Suit::Diamonds, Rank::Nine),
        ]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: seven.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");
        let after = duel_after(&events, &state);
        assert_eq!(after.current_player_id, pid(1));
        assert_eq!(after.player(pid(2)).unwrap().hand.len(), 2);
    }

    #[test]
    fn duel_king_of_spades_returns_turn_to_player() {
        let kings = card(Suit::Spades, Rank::King);
        let state = duel_fixture(
            vec![kings.clone(), card(Suit::Spades, Rank::Nine)],
            vec![],
            card(Suit::Spades, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![
            card(Suit::Clubs, Rank::Nine),
            card(Suit::Diamonds, Rank::Nine),
            card(Suit::Hearts, Rank::Nine),
            card(Suit::Clubs, Rank::Six),
        ]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: kings.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");
        let after = duel_after(&events, &state);
        assert_eq!(after.current_player_id, pid(1));
        assert_eq!(after.player(pid(2)).unwrap().hand.len(), 4);
    }

    #[test]
    fn duel_ace_returns_turn_to_player() {
        let ace = card(Suit::Hearts, Rank::Ace);
        let state = duel_fixture(
            vec![ace.clone(), card(Suit::Hearts, Rank::Nine)],
            vec![],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: ace.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");
        let after = duel_after(&events, &state);
        assert_eq!(after.current_player_id, pid(1));
        assert_eq!(after.player(pid(2)).unwrap().hand.len(), 0);
    }

    #[test]
    fn duel_last_special_card_forces_draw() {
        let ace = card(Suit::Hearts, Rank::Ace);
        let forced = card(Suit::Diamonds, Rank::Nine);
        let state = duel_fixture(
            vec![ace.clone()], // playing player's only card
            vec![],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![forced.clone()]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: ace.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        // expect: CardPlayed, TurnSkipped(opponent), CardsDrawn(self, [forced]), TurnChanged(self)
        let drawn_for_self = events.iter().any(|e| matches!(
            e,
            GameEvent::CardsDrawn { player_id, cards } if *player_id == pid(1) && cards.len() == 1
        ));
        assert!(drawn_for_self, "duel last-special must force a draw for the playing player");

        let after = duel_after(&events, &state);
        assert_eq!(after.current_player_id, pid(1));
        assert_eq!(after.player(pid(1)).unwrap().hand.len(), 1);
        assert_eq!(after.player(pid(1)).unwrap().hand[0].id, forced.id);
        assert_eq!(after.drawn_cards_this_turn, 1);
    }

    // -----------------------------------------------------------------------
    // Chain test + handle/apply round-trip
    // -----------------------------------------------------------------------

    #[test]
    fn chain_six_seven_ace_eight_ten_in_duel() {
        let six = card(Suit::Hearts, Rank::Six);
        let seven = card(Suit::Hearts, Rank::Seven);
        let ace = card(Suit::Hearts, Rank::Ace);
        let eight = card(Suit::Hearts, Rank::Eight);
        let ten = card(Suit::Hearts, Rank::Ten);

        let state = duel_fixture(
            vec![
                six.clone(),
                seven.clone(),
                ace.clone(),
                eight.clone(),
                ten.clone(),
                filler(),
            ],
            vec![],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![
            card(Suit::Clubs, Rank::Nine),
            card(Suit::Diamonds, Rank::Nine),
            card(Suit::Spades, Rank::Nine),
        ]))
        .build();

        let rules = Rules::default();
        let mut rng = seeded_rng();
        let mut current = state.clone();

        let plays = [
            (six.id, "six"),
            (seven.id, "seven"),
            (ace.id, "ace"),
            (eight.id, "eight"),
            (ten.id, "ten"),
        ];

        for (card_id, label) in plays {
            let events = handle_command(
                &current,
                GameCommand::PlayCard {
                    player_id: pid(1),
                    card_id,
                    declared_suit: None,
                },
                &rules,
                &mut rng,
            )
            .unwrap_or_else(|err| panic!("chain step {} failed: {:?}", label, err));

            let mut next = current.clone();
            apply_events(&mut next, &events).expect("apply_events ok");
            current = next;
        }

        // After 10 (covers 8 by suit), phase resets to Normal; by default ten does
        // not reverse direction — advance to the opponent clockwise.
        assert_eq!(current.phase, TurnPhase::Normal);
        assert_eq!(current.direction, Direction::Clockwise);
        assert_eq!(current.current_player_id, pid(2));
        // Filler keeps P1's hand from emptying so the round doesn't end here.
        assert_eq!(current.player(pid(1)).unwrap().hand.len(), 1);
        // Opponent drew 1 (six) + 2 (seven) = 3 cards.
        assert_eq!(current.player(pid(2)).unwrap().hand.len(), 3);
    }

    // -----------------------------------------------------------------------
    // Stage 05: round end, scoring, elimination
    // -----------------------------------------------------------------------

    fn round_finished_in(events: &[GameEvent]) -> Option<PlayerId> {
        events.iter().find_map(|e| match e {
            GameEvent::RoundFinished { winner_id, .. } => Some(*winner_id),
            _ => None,
        })
    }

    fn score_for(events: &[GameEvent], player_id: PlayerId) -> Option<(i32, i32)> {
        events.iter().find_map(|e| match e {
            GameEvent::ScoreApplied { player_id: pid, delta, total } if *pid == player_id => {
                Some((*delta, *total))
            }
            _ => None,
        })
    }

    #[test]
    fn last_card_simple_finishes_round_normal_phase() {
        let nine = card(Suit::Hearts, Rank::Nine);
        let state = three_player_fixture(
            [vec![nine.clone()], vec![card(Suit::Clubs, Rank::Six)], vec![card(Suit::Diamonds, Rank::Seven)]],
            card(Suit::Hearts, Rank::Six),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: nine.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert_eq!(round_finished_in(&events), Some(pid(1)));
        assert!(!events.iter().any(|e| matches!(e, GameEvent::TurnChanged { .. })));

        let after = round_trip_apply(&state, &events);
        assert!(matches!(
            after.phase,
            TurnPhase::RoundFinished { winner_id } if winner_id == pid(1)
        ));
        // Winner: 9 finish bonus = 0.
        assert_eq!(score_for(&events, pid(1)), Some((0, 0)));
        // P2 hand = [Six] -> 6.
        assert_eq!(score_for(&events, pid(2)), Some((6, 6)));
        // P3 hand = [Seven] -> 7.
        assert_eq!(score_for(&events, pid(3)), Some((7, 7)));
        assert_eq!(after.player(pid(2)).unwrap().total_score, 6);
        assert_eq!(after.player(pid(3)).unwrap().total_score, 7);
    }

    #[test]
    fn last_card_queen_yields_negative_finish_bonus() {
        let queen = card(Suit::Hearts, Rank::Queen);
        let state = three_player_fixture(
            [vec![queen.clone()], vec![card(Suit::Clubs, Rank::Six)], vec![]],
            card(Suit::Spades, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: queen.id,
                declared_suit: Some(Suit::Hearts),
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert_eq!(round_finished_in(&events), Some(pid(1)));
        assert_eq!(score_for(&events, pid(1)), Some((-20, -20)));
    }

    #[test]
    fn last_card_queen_of_spades_yields_minus_forty() {
        let queen = card(Suit::Spades, Rank::Queen);
        let state = three_player_fixture(
            [vec![queen.clone()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: queen.id,
                declared_suit: Some(Suit::Spades),
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert_eq!(round_finished_in(&events), Some(pid(1)));
        assert_eq!(score_for(&events, pid(1)), Some((-40, -40)));
    }

    #[test]
    fn last_card_six_in_multiplayer_charges_opponent_before_scoring() {
        let six = card(Suit::Hearts, Rank::Six);
        let drawn = card(Suit::Diamonds, Rank::Ten); // worth 10
        let state = three_player_fixture(
            [vec![six.clone()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![drawn.clone()]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: six.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert_eq!(round_finished_in(&events), Some(pid(1)));
        // P2 drew the 10 before scoring -> hand_score 10.
        assert_eq!(score_for(&events, pid(2)), Some((10, 10)));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.player(pid(2)).unwrap().total_score, 10);
    }

    #[test]
    fn last_card_ace_in_multiplayer_skips_then_finishes() {
        let ace = card(Suit::Hearts, Rank::Ace);
        let state = three_player_fixture(
            [vec![ace.clone()], vec![card(Suit::Clubs, Rank::Six)], vec![card(Suit::Clubs, Rank::Seven)]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: ace.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::TurnSkipped { player_id } if *player_id == pid(2)
        )));
        assert_eq!(round_finished_in(&events), Some(pid(1)));
        assert!(!events.iter().any(|e| matches!(e, GameEvent::TurnChanged { .. })));
        // Skipped opponent is still scored.
        assert_eq!(score_for(&events, pid(2)), Some((6, 6)));
    }

    #[test]
    fn cannot_finish_with_eight_keeps_must_cover() {
        let eight = card(Suit::Hearts, Rank::Eight);
        let state = three_player_fixture(
            [vec![eight.clone()], vec![], vec![]],
            card(Suit::Hearts, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: eight.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(round_finished_in(&events).is_none());
        let after = round_trip_apply(&state, &events);
        assert!(matches!(after.phase, TurnPhase::MustCoverOwnEight { .. }));
        assert_eq!(after.current_player_id, pid(1));
    }

    #[test]
    fn duel_last_ace_returns_turn_does_not_finish() {
        let ace = card(Suit::Hearts, Rank::Ace);
        let forced = card(Suit::Diamonds, Rank::Nine);
        let state = duel_fixture(
            vec![ace.clone()],
            vec![],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![forced.clone()]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: ace.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(round_finished_in(&events).is_none());
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.current_player_id, pid(1));
        assert_eq!(after.player(pid(1)).unwrap().hand.len(), 1);
    }

    #[test]
    fn duel_last_six_returns_turn_does_not_finish() {
        let six = card(Suit::Hearts, Rank::Six);
        let drawn = card(Suit::Diamonds, Rank::Nine);
        let forced = card(Suit::Diamonds, Rank::Seven);
        let state = duel_fixture(
            vec![six.clone()],
            vec![],
            card(Suit::Hearts, Rank::Nine),
        )
        .deck(deck_with_top_cards(vec![forced, drawn]))
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: six.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert!(round_finished_in(&events).is_none());
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.current_player_id, pid(1));
        assert_eq!(after.player(pid(1)).unwrap().hand.len(), 1);
        // Opponent drew 1 from the six effect.
        assert_eq!(after.player(pid(2)).unwrap().hand.len(), 1);
    }

    #[test]
    fn duel_last_queen_finishes_round() {
        let queen = card(Suit::Hearts, Rank::Queen);
        let state = duel_fixture(
            vec![queen.clone()],
            vec![card(Suit::Clubs, Rank::Six)],
            card(Suit::Spades, Rank::Nine),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: queen.id,
                declared_suit: Some(Suit::Hearts),
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert_eq!(round_finished_in(&events), Some(pid(1)));
        assert_eq!(score_for(&events, pid(1)), Some((-20, -20)));
        assert_eq!(score_for(&events, pid(2)), Some((6, 6)));
    }

    #[test]
    fn score_application_resets_on_exact_101() {
        let nine = card(Suit::Hearts, Rank::Nine);
        let mut state = three_player_fixture(
            [vec![nine.clone()], vec![card(Suit::Clubs, Rank::Six)], vec![]],
            card(Suit::Hearts, Rank::Six),
        )
        .build();
        // Pre-load P2 to 95; +6 from hand_score = 101 -> Reset.
        state.player_mut(pid(2)).unwrap().total_score = 95;

        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: nine.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert_eq!(score_for(&events, pid(2)), Some((6, 0)));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.player(pid(2)).unwrap().total_score, 0);
        assert_eq!(after.player(pid(2)).unwrap().status, PlayerStatus::Active);
    }

    #[test]
    fn score_application_resets_on_negative_101() {
        let queen = card(Suit::Hearts, Rank::Queen);
        let mut state = three_player_fixture(
            [vec![queen.clone()], vec![], vec![]],
            card(Suit::Spades, Rank::Nine),
        )
        .build();
        // P1 wins with queen (-20). Pre-set them to -81 -> -101 -> Reset.
        state.player_mut(pid(1)).unwrap().total_score = -81;

        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: queen.id,
                declared_suit: Some(Suit::Hearts),
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert_eq!(score_for(&events, pid(1)), Some((-20, 0)));
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.player(pid(1)).unwrap().total_score, 0);
    }

    #[test]
    fn score_application_eliminates_at_102() {
        let nine = card(Suit::Hearts, Rank::Nine);
        let mut state = three_player_fixture(
            [vec![nine.clone()], vec![card(Suit::Clubs, Rank::Seven)], vec![]],
            card(Suit::Hearts, Rank::Six),
        )
        .build();
        // 95 + 7 = 102 -> Eliminate.
        state.player_mut(pid(2)).unwrap().total_score = 95;

        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: nine.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert_eq!(score_for(&events, pid(2)), Some((7, 102)));
        assert!(events.iter().any(|e| matches!(
            e,
            GameEvent::PlayerEliminated { player_id } if *player_id == pid(2)
        )));
        let pre_eliminated_hand = state.player(pid(2)).unwrap().hand.clone();
        let after = round_trip_apply(&state, &events);
        assert_eq!(after.player(pid(2)).unwrap().total_score, 102);
        assert_eq!(after.player(pid(2)).unwrap().status, PlayerStatus::Eliminated);
        // Eliminated player's hand is folded into the discard pile so the
        // 36-card multiset stays balanced (the all-bot simulation in
        // game101-bots/tests asserts validate_state across full games).
        assert!(after.player(pid(2)).unwrap().hand.is_empty());
        for c in pre_eliminated_hand {
            assert!(
                after.discard_pile.iter().any(|d| d.id == c.id),
                "eliminated card {:?} should have moved into the discard pile",
                c.id,
            );
        }
    }

    #[test]
    fn winner_with_zero_delta_still_emits_score_applied() {
        let nine = card(Suit::Hearts, Rank::Nine);
        let state = three_player_fixture(
            [vec![nine.clone()], vec![], vec![]],
            card(Suit::Hearts, Rank::Six),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: nine.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        assert_eq!(score_for(&events, pid(1)), Some((0, 0)));
    }

    #[test]
    fn handle_apply_round_trip_at_round_end() {
        let nine = card(Suit::Hearts, Rank::Nine);
        let state = three_player_fixture(
            [vec![nine.clone()], vec![card(Suit::Clubs, Rank::Six)], vec![card(Suit::Diamonds, Rank::Seven)]],
            card(Suit::Hearts, Rank::Six),
        )
        .build();
        let mut rng = seeded_rng();
        let events = handle_command(
            &state,
            GameCommand::PlayCard {
                player_id: pid(1),
                card_id: nine.id,
                declared_suit: None,
            },
            &Rules::default(),
            &mut rng,
        )
        .expect("ok");

        let mut applied = state.clone();
        apply_events(&mut applied, &events).expect("apply ok");

        assert!(matches!(
            applied.phase,
            TurnPhase::RoundFinished { winner_id } if winner_id == pid(1)
        ));
        assert_eq!(applied.player(pid(1)).unwrap().total_score, 0);
        assert_eq!(applied.player(pid(2)).unwrap().total_score, 6);
        assert_eq!(applied.player(pid(3)).unwrap().total_score, 7);
        assert!(applied.player(pid(1)).unwrap().hand.is_empty());
    }
}

