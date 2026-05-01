use game101_core::{Card, GameCommand, Rank, Rules, Suit, TurnPhase, card_score};

use crate::error::BotError;
use crate::helpers::{
    choose_declared_suit_smart, find_playable_cards, score_smart,
};
use crate::memory::BotMemory;
use crate::strategy::BotStrategy;
use crate::view::BotPlayerView;

/// Score-aware bot that dumps high-value cards, saves the queen for last,
/// and uses short-term dislike memory to steer suit declarations.
///
/// Picks playable cards by composite weight (`score_smart` with
/// `pro_mode = false`):
/// 1. `card_tactical_weight` (high-value + special bonus).
/// 2. -100 for queen when the hand still has multiple cards.
/// 3. +5 per penalty/Ace card with three or more active opponents.
/// 4. +8 when the next opponent is recorded as suit-out on the candidate's suit.
///
/// In `MustCoverOwnEight` we always pick the *cheapest* legal cover (lowest
/// `card_score`) so we don't burn anything valuable on a forced response.
#[derive(Default, Debug, Clone, Copy)]
pub struct IntermediateBot;

impl BotStrategy for IntermediateBot {
    fn choose_command(
        &self,
        view: &BotPlayerView,
        memory: &mut BotMemory,
        rules: &Rules,
    ) -> Result<GameCommand, BotError> {
        if view.current_player_id != view.player_id {
            return Err(BotError::NotBotTurn);
        }
        match view.phase {
            TurnPhase::RoundFinished { .. } | TurnPhase::GameFinished { .. } => {
                return Err(BotError::NotBotTurn);
            }
            _ => {}
        }

        let must_cover_self = matches!(
            view.phase,
            TurnPhase::MustCoverOwnEight { player_id, .. } if player_id == view.player_id
        );

        let playable = find_playable_cards(view, rules);

        if must_cover_self {
            if let Some(idx) = pick_cheapest(view, &playable) {
                return Ok(play_command(view, idx, memory, false));
            }
            return Ok(GameCommand::DrawCard { player_id: view.player_id });
        }

        if let Some(idx) = pick_play(view, memory, rules, &playable, false) {
            return Ok(play_command(view, idx, memory, false));
        }

        if view.drawn_cards_this_turn > 0 {
            Ok(GameCommand::EndTurn { player_id: view.player_id })
        } else {
            Ok(GameCommand::DrawCard { player_id: view.player_id })
        }
    }
}

// ---------------------------------------------------------------------------
// Shared with ProBot: pick_play / pick_cheapest / play_command
// ---------------------------------------------------------------------------

/// Choose the playable card index for the play branch, applying queen-save
/// before falling back to the smart scoring pipeline. Returns `None` if no
/// playable cards exist.
pub(crate) fn pick_play(
    view: &BotPlayerView,
    memory: &BotMemory,
    rules: &Rules,
    playable: &[usize],
    pro_mode: bool,
) -> Option<usize> {
    if playable.is_empty() {
        return None;
    }

    if let Some(idx) = queen_save_pick(view, playable) {
        return Some(idx);
    }

    let mut best = playable[0];
    let mut best_score = i32::MIN;
    for &idx in playable {
        let score = score_smart(&view.hand[idx], view, memory, rules, pro_mode);
        if score > best_score {
            best_score = score;
            best = idx;
        }
    }
    Some(best)
}

/// Cheapest playable by `card_score`. Tie-break: lower hand index.
pub(crate) fn pick_cheapest(view: &BotPlayerView, playable: &[usize]) -> Option<usize> {
    let mut best = *playable.first()?;
    let mut best_cost = card_score(&view.hand[best]);
    for &idx in playable.iter().skip(1) {
        let cost = card_score(&view.hand[idx]);
        if cost < best_cost {
            best_cost = cost;
            best = idx;
        }
    }
    Some(best)
}

/// Queen-save heuristic: if our hand is exactly two cards, one of them is a
/// queen, and the *other* is playable, return the non-queen index. Used by
/// both Intermediate and Pro to set up a queen finish.
fn queen_save_pick(view: &BotPlayerView, playable: &[usize]) -> Option<usize> {
    if view.hand.len() != 2 {
        return None;
    }
    let queen_idx = view.hand.iter().position(|c| c.rank == Rank::Queen)?;
    let other_idx = 1 - queen_idx;
    if playable.contains(&other_idx) {
        Some(other_idx)
    } else {
        None
    }
}

/// Build a `PlayCard` command, computing the queen's declared suit via
/// [`choose_declared_suit_smart`] when needed.
pub(crate) fn play_command(
    view: &BotPlayerView,
    idx: usize,
    memory: &BotMemory,
    pro_mode: bool,
) -> GameCommand {
    let card = view.hand[idx];
    let declared_suit = if card.rank == Rank::Queen {
        Some(declared_suit_for_queen(view, idx, memory, pro_mode))
    } else {
        None
    };
    GameCommand::PlayCard {
        player_id: view.player_id,
        card_id: card.id,
        declared_suit,
    }
}

fn declared_suit_for_queen(
    view: &BotPlayerView,
    queen_idx: usize,
    memory: &BotMemory,
    pro_mode: bool,
) -> Suit {
    let remaining_hand: Vec<Card> = view
        .hand
        .iter()
        .enumerate()
        .filter_map(|(i, c)| if i == queen_idx { None } else { Some(*c) })
        .collect();
    let mut shadow = view.clone();
    shadow.hand = remaining_hand;
    choose_declared_suit_smart(&shadow, memory, pro_mode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{Card, CardId, Direction, PlayerId, PlayerStatus, Rank};
    use uuid::Uuid;

    use crate::memory::{MemoryPolicy, OpponentDislike};
    use crate::view::PublicPlayer;

    fn pid(byte: u8) -> PlayerId {
        let mut bytes = [0u8; 16];
        bytes[0] = byte;
        PlayerId::from_uuid(Uuid::from_bytes(bytes))
    }

    fn card(suit: Suit, rank: Rank) -> Card {
        Card { id: CardId::new(), suit, rank }
    }

    fn pub_player(id: PlayerId, hand_size: usize) -> PublicPlayer {
        PublicPlayer { id, hand_size, status: PlayerStatus::Active, total_score: 0 }
    }

    fn three_player_view(
        my_id: PlayerId,
        current: PlayerId,
        hand: Vec<Card>,
        top: Card,
    ) -> BotPlayerView {
        BotPlayerView {
            player_id: my_id,
            hand,
            players: vec![pub_player(pid(1), 3), pub_player(pid(2), 4), pub_player(pid(3), 4)],
            direction: Direction::Clockwise,
            top_discard: top,
            discard_pile: vec![top],
            declared_suit: None,
            phase: TurnPhase::Normal,
            current_player_id: current,
            drawn_cards_this_turn: 0,
        }
    }

    fn duel_view(
        my_id: PlayerId,
        hand: Vec<Card>,
        top: Card,
    ) -> BotPlayerView {
        BotPlayerView {
            player_id: my_id,
            hand,
            players: vec![pub_player(pid(1), 4), pub_player(pid(2), 4)],
            direction: Direction::Clockwise,
            top_discard: top,
            discard_pile: vec![top],
            declared_suit: None,
            phase: TurnPhase::Normal,
            current_player_id: my_id,
            drawn_cards_this_turn: 0,
        }
    }

    fn fresh_memory() -> BotMemory {
        BotMemory::new(MemoryPolicy::intermediate())
    }

    #[test]
    fn intermediate_not_bot_turn_rejected() {
        let v = three_player_view(
            pid(1),
            pid(2),
            vec![card(Suit::Hearts, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
        );
        let mut mem = fresh_memory();
        let err = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).unwrap_err();
        assert_eq!(err, BotError::NotBotTurn);
    }

    #[test]
    fn intermediate_dumps_high_value_card_first() {
        // [9♥, A♥] both playable on 9♥ top: nine has weight 0, ace has weight 11+3=14.
        // Hand size 2 with no queen avoids queen-save. With 3 active players, ace
        // also gets +5 penalty bonus -> 19. 9 stays at 0. Pick ace.
        let nine = card(Suit::Hearts, Rank::Nine);
        let ace = card(Suit::Hearts, Rank::Ace);
        let v = three_player_view(
            pid(1),
            pid(1),
            vec![nine, ace],
            card(Suit::Hearts, Rank::Nine),
        );
        let mut mem = fresh_memory();
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, ace.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn intermediate_saves_queen_with_two_card_hand_alternative() {
        // Hand: queen + nine_hearts (playable on hearts top). Save queen.
        let queen = card(Suit::Spades, Rank::Queen);
        let nine = card(Suit::Hearts, Rank::Nine);
        let v = three_player_view(pid(1), pid(1), vec![queen, nine], card(Suit::Hearts, Rank::Six));
        let mut mem = fresh_memory();
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, nine.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn intermediate_plays_queen_when_only_option() {
        let queen = card(Suit::Spades, Rank::Queen);
        let unplayable = card(Suit::Diamonds, Rank::Six);
        let v = three_player_view(
            pid(1),
            pid(1),
            vec![queen, unplayable],
            card(Suit::Hearts, Rank::Nine),
        );
        let mut mem = fresh_memory();
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, declared_suit, .. } => {
                assert_eq!(card_id, queen.id);
                assert!(declared_suit.is_some());
            }
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn intermediate_must_cover_eight_picks_cheapest() {
        let nine = card(Suit::Hearts, Rank::Nine); // score 0
        let ace = card(Suit::Hearts, Rank::Ace); // score 11
        let mut v = three_player_view(
            pid(1),
            pid(1),
            vec![nine, ace],
            card(Suit::Hearts, Rank::Eight),
        );
        v.phase = TurnPhase::MustCoverOwnEight {
            player_id: pid(1),
            eight_card_id: v.top_discard.id,
        };
        let mut mem = fresh_memory();
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, nine.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn intermediate_three_player_prefers_penalty_card() {
        // 3 active players: penalty cards get +5 bonus.
        // Hand: 6♥ (weight 6+3 = 9, +5 = 14) vs 9♥ (weight 0).
        let six = card(Suit::Hearts, Rank::Six);
        let nine = card(Suit::Hearts, Rank::Nine);
        let v = three_player_view(pid(1), pid(1), vec![nine, six], card(Suit::Hearts, Rank::Nine));
        let mut mem = fresh_memory();
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, six.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn intermediate_uses_dislike_to_pick_card() {
        // Two playable: 9♥ vs 9♣ (both rank-match the top 9♦).
        // 9♥ weight 0; 9♣ weight 0. Without dislike, tie-break by index -> 9♥ (index 0).
        // With dislike P2-Clubs (next opponent), 9♣ gets +8.
        let nine_h = card(Suit::Hearts, Rank::Nine);
        let nine_c = card(Suit::Clubs, Rank::Nine);
        let v = three_player_view(
            pid(1),
            pid(1),
            vec![nine_h, nine_c],
            card(Suit::Diamonds, Rank::Nine),
        );
        let mut mem = fresh_memory();
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Clubs,
            remaining_turns: Some(2),
        });
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, nine_c.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn intermediate_queen_declares_dislike_suit_when_known() {
        // Force the queen to be the only playable card by giving us a hand
        // whose other cards don't match the top discard's suit or rank.
        let queen = card(Suit::Hearts, Rank::Queen);
        let mut mem = fresh_memory();
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Diamonds,
            remaining_turns: Some(2),
        });
        let v = three_player_view(
            pid(1),
            pid(1),
            vec![queen, card(Suit::Diamonds, Rank::Six), card(Suit::Diamonds, Rank::Seven)],
            card(Suit::Spades, Rank::Nine),
        );
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, declared_suit, .. } => {
                assert_eq!(card_id, queen.id);
                assert_eq!(declared_suit, Some(Suit::Diamonds));
            }
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn intermediate_queen_declares_majority_suit_otherwise() {
        let queen = card(Suit::Spades, Rank::Queen);
        // Force queen to be only playable (top is a non-matching suit / rank).
        let v = three_player_view(
            pid(1),
            pid(1),
            vec![queen, card(Suit::Hearts, Rank::Six), card(Suit::Hearts, Rank::Seven)],
            card(Suit::Diamonds, Rank::Nine),
        );
        let mut mem = fresh_memory();
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, declared_suit, .. } => {
                assert_eq!(card_id, queen.id);
                assert_eq!(declared_suit, Some(Suit::Hearts));
            }
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn intermediate_draws_when_no_playable() {
        let v = three_player_view(
            pid(1),
            pid(1),
            vec![card(Suit::Spades, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
        );
        let mut mem = fresh_memory();
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        assert!(matches!(cmd, GameCommand::DrawCard { player_id } if player_id == pid(1)));
    }

    #[test]
    fn intermediate_ends_turn_when_no_playable_after_draw() {
        let mut v = three_player_view(
            pid(1),
            pid(1),
            vec![card(Suit::Spades, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
        );
        v.drawn_cards_this_turn = 1;
        let mut mem = fresh_memory();
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        assert!(matches!(cmd, GameCommand::EndTurn { player_id } if player_id == pid(1)));
    }

    #[test]
    fn intermediate_must_cover_eight_draws_when_no_playable() {
        let mut v = duel_view(
            pid(1),
            vec![card(Suit::Spades, Rank::Six)],
            card(Suit::Hearts, Rank::Eight),
        );
        v.phase = TurnPhase::MustCoverOwnEight {
            player_id: pid(1),
            eight_card_id: v.top_discard.id,
        };
        let mut mem = fresh_memory();
        let cmd = IntermediateBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        assert!(matches!(cmd, GameCommand::DrawCard { player_id } if player_id == pid(1)));
    }

    #[test]
    fn intermediate_round_finished_rejected() {
        let mut v = three_player_view(
            pid(1),
            pid(1),
            vec![card(Suit::Hearts, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
        );
        v.phase = TurnPhase::RoundFinished { winner_id: pid(2) };
        let mut mem = fresh_memory();
        let err = IntermediateBot
            .choose_command(&v, &mut mem, &Rules::default())
            .unwrap_err();
        assert_eq!(err, BotError::NotBotTurn);
    }

    #[test]
    fn intermediate_game_finished_rejected() {
        let mut v = three_player_view(
            pid(1),
            pid(1),
            vec![card(Suit::Hearts, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
        );
        v.phase = TurnPhase::GameFinished { winner_id: pid(2) };
        let mut mem = fresh_memory();
        let err = IntermediateBot
            .choose_command(&v, &mut mem, &Rules::default())
            .unwrap_err();
        assert_eq!(err, BotError::NotBotTurn);
    }
}
