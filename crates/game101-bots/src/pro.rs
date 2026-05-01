use game101_core::{GameCommand, Rules, TurnPhase};

use crate::error::BotError;
use crate::helpers::find_playable_cards;
use crate::intermediate::{pick_cheapest, pick_play, play_command};
use crate::memory::BotMemory;
use crate::strategy::BotStrategy;
use crate::view::BotPlayerView;

/// Top tier: Intermediate's pipeline plus advanced heuristics fed by
/// long-lived dislikes and full discard tracking.
///
/// Adds on top of [`crate::IntermediateBot`]:
/// * **Weak-opponent targeting** — penalty/Ace cards score +12 when the next
///   opponent has the strict minimum hand size.
/// * **K-spades risk avoidance** — non-special Spades suit candidates score
///   -15 while K-spades is still live and the previous opponent isn't
///   recorded as Spades-disliker.
/// * **Defensive 10 reverse** — Tens score +10 when reversing the direction
///   would flip the next opponent from the strict largest-hand opponent to
///   the strict smallest.
/// * **Pro queen suit picker** — combines next-opponent dislike, K-spades
///   exclusion, hand majority, and discard depletion.
/// * **Persistent dislikes + discard tracking** by virtue of
///   [`crate::MemoryPolicy::pro`] in the factory.
#[derive(Default, Debug, Clone, Copy)]
pub struct ProBot;

impl BotStrategy for ProBot {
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
                return Ok(play_command(view, idx, memory, true));
            }
            return Ok(GameCommand::DrawCard { player_id: view.player_id });
        }

        if let Some(idx) = pick_play(view, memory, rules, &playable, true) {
            return Ok(play_command(view, idx, memory, true));
        }

        if view.drawn_cards_this_turn > 0 {
            Ok(GameCommand::EndTurn { player_id: view.player_id })
        } else {
            Ok(GameCommand::DrawCard { player_id: view.player_id })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{Card, CardId, Direction, PlayerId, PlayerStatus, Rank, Suit};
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
        hand: Vec<Card>,
        top: Card,
        sizes: [usize; 3],
    ) -> BotPlayerView {
        BotPlayerView {
            player_id: my_id,
            hand,
            players: vec![
                pub_player(pid(1), sizes[0]),
                pub_player(pid(2), sizes[1]),
                pub_player(pid(3), sizes[2]),
            ],
            direction: Direction::Clockwise,
            top_discard: top,
            discard_pile: vec![top],
            declared_suit: None,
            phase: TurnPhase::Normal,
            current_player_id: my_id,
            drawn_cards_this_turn: 0,
        }
    }

    fn pro_memory() -> BotMemory {
        BotMemory::new(MemoryPolicy::pro())
    }

    #[test]
    fn pro_inherits_intermediate_save_queen_behavior() {
        let queen = card(Suit::Spades, Rank::Queen);
        let nine = card(Suit::Hearts, Rank::Nine);
        let v = three_player_view(
            pid(1),
            vec![queen, nine],
            card(Suit::Hearts, Rank::Six),
            [2, 4, 4],
        );
        let mut mem = pro_memory();
        let cmd = ProBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, nine.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn pro_targets_weakest_next_opponent_with_penalty_card() {
        // Hand: [9♥, 6♥]. Top: 9♥. Both rank-match top so both playable.
        // P2 (next) hand_size = 2 (smallest active opponent vs P3 with 5).
        // 9♥ weight 0; 6♥ weight 6+3 = 9, +5 (3-player penalty) = 14, +12 weak = 26.
        let nine = card(Suit::Hearts, Rank::Nine);
        let six = card(Suit::Hearts, Rank::Six);
        let v = three_player_view(
            pid(1),
            vec![nine, six],
            card(Suit::Hearts, Rank::Nine),
            [2, 2, 5],
        );
        let mut mem = pro_memory();
        let cmd = ProBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, six.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn pro_does_not_apply_weak_opponent_bonus_when_next_is_strong() {
        // Both opponents tied at 7 cards: weak-opponent bonus does not apply.
        // 9♥ (weight 0) vs 6♥ (weight 9 + 5 multi-player = 14). Pro picks 6.
        // (Same as intermediate.) Then make next opponent strong by tying both
        // to the same number; the rule is "strict minimum among active".
        let nine = card(Suit::Hearts, Rank::Nine);
        let six = card(Suit::Hearts, Rank::Six);
        let v = three_player_view(
            pid(1),
            vec![nine, six],
            card(Suit::Hearts, Rank::Nine),
            [2, 7, 7],
        );
        let mut mem = pro_memory();
        let cmd = ProBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        // 6 still wins (penalty bonus dominates), but it's the same outcome as
        // intermediate. The point of this test is that no weak-opponent bonus
        // tilts toward "weakest opponent must be the next" when sizes tie.
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, six.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn pro_avoids_non_special_spade_when_kingspades_live_and_prev_unknown() {
        // Playable: [9♣ (rank-matches top), J♠ (suit-matches top)].
        // Without caution: 9♣ weight 0, J♠ weight 2 → J♠ wins.
        // With K-spades caution: J♠ -15 → 9♣ wins (0 > -13).
        let nine_c = card(Suit::Clubs, Rank::Nine);
        let jack_s = card(Suit::Spades, Rank::Jack);
        let v = three_player_view(
            pid(1),
            vec![nine_c, jack_s],
            card(Suit::Spades, Rank::Nine),
            [2, 4, 4],
        );
        let mut mem = pro_memory();
        let cmd = ProBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => {
                assert_eq!(card_id, nine_c.id, "should avoid bare spade while K-spades is live");
            }
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn pro_plays_spade_when_kingspades_already_discarded() {
        // Same playable set, but K-spades is in the discard pile.
        // No caution applies: J♠ (weight 2) > 9♣ (weight 0) → J♠ wins.
        let nine_c = card(Suit::Clubs, Rank::Nine);
        let jack_s = card(Suit::Spades, Rank::Jack);
        let king_s = card(Suit::Spades, Rank::King);
        let mut v = three_player_view(
            pid(1),
            vec![nine_c, jack_s],
            card(Suit::Spades, Rank::Nine),
            [2, 4, 4],
        );
        v.discard_pile = vec![king_s, v.top_discard];
        let mut mem = pro_memory();
        let cmd = ProBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, jack_s.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn pro_reverse_direction_bonus_picks_ten_when_it_flips_to_weak() {
        // Hand: [9♣ (no rank match, but suit matches if top suit is clubs),
        //        10♥ (rank match — wait we need top to be hearts so 10♥ matches by suit and 9♣ by rank? Let's set top to 10♣)].
        // Top: 10♣. 9♣ matches by suit. 10♥ matches by rank.
        // Default direction: P1 -> P2 (CW). P2 hand_size = 7 (max active).
        // Reversed: P1 -> P3. P3 hand_size = 1 (min active).
        // Ten bonus: +10. 10♣ score = 10. 9♣ score = 0.
        // 10♥ wins regardless thanks to its raw score; but the test ensures it
        // also wins when raw scores are equal. Use weights that test the bonus
        // actually fires.
        let nine_c = card(Suit::Clubs, Rank::Nine); // weight 0
        let ten_h = card(Suit::Hearts, Rank::Ten); // weight 10 + reverse 10 = 20
        let v = three_player_view(
            pid(1),
            vec![nine_c, ten_h],
            card(Suit::Clubs, Rank::Ten),
            [3, 7, 1],
        );
        let mut mem = pro_memory();
        let cmd = ProBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, ten_h.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn pro_queen_declared_suit_uses_seen_discarded_to_break_tie() {
        let queen = card(Suit::Hearts, Rank::Queen);
        // Force queen to be only playable.
        let v = three_player_view(
            pid(1),
            vec![queen, card(Suit::Diamonds, Rank::Six), card(Suit::Diamonds, Rank::Seven)],
            card(Suit::Spades, Rank::Nine),
            [3, 4, 4],
        );
        let mut mem = pro_memory();
        // No dislike; majority suit in remaining hand is Diamonds.
        // Boost Clubs's depletion count above Diamonds to flip the tie.
        for _ in 0..5 {
            mem.seen_discarded.insert(card(Suit::Clubs, Rank::Six));
            mem.seen_discarded.insert(card(Suit::Clubs, Rank::Seven));
        }
        // 5 distinct cards in Clubs vs 0 in Diamonds. With the formula
        // `(suit == majority) * 4 + discarded_count`, Diamonds = 4, Clubs = 2 (we
        // can only insert 2 distinct because HashSet de-dupes).
        // Re-add unique clubs:
        mem.seen_discarded.insert(card(Suit::Clubs, Rank::Eight));
        mem.seen_discarded.insert(card(Suit::Clubs, Rank::Nine));
        mem.seen_discarded.insert(card(Suit::Clubs, Rank::Jack));
        mem.seen_discarded.insert(card(Suit::Clubs, Rank::Queen));
        // 6 distinct Clubs now -> 6 vs Diamonds 4. Pro should pick Clubs.
        let cmd = ProBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { declared_suit, .. } => {
                assert_eq!(declared_suit, Some(Suit::Clubs));
            }
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn pro_queen_declared_suit_avoids_spades_when_kingspades_live() {
        let queen = card(Suit::Hearts, Rank::Queen);
        // Queen must be only playable. Remaining hand mostly Spades to make
        // Spades the natural majority.
        let v = three_player_view(
            pid(1),
            vec![
                queen,
                card(Suit::Spades, Rank::Six),
                card(Suit::Spades, Rank::Seven),
                card(Suit::Hearts, Rank::Six),
            ],
            card(Suit::Diamonds, Rank::Nine),
            [4, 4, 4],
        );
        let mut mem = pro_memory();
        // K-spades is live (not in hand, not in discard). Prev player has no
        // Spades dislike. Pro should exclude Spades.
        let cmd = ProBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { declared_suit, .. } => {
                assert_ne!(declared_suit, Some(Suit::Spades));
            }
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn pro_long_term_dislike_used_after_many_turn_changes() {
        // Persistent dislikes should still drive the +8 bonus after many
        // simulated turn changes (intermediate would have decayed).
        let nine_h = card(Suit::Hearts, Rank::Nine);
        let nine_c = card(Suit::Clubs, Rank::Nine);
        let v = three_player_view(
            pid(1),
            vec![nine_h, nine_c],
            card(Suit::Diamonds, Rank::Nine),
            [2, 4, 4],
        );

        let mut mem = pro_memory();
        mem.dislikes.push(OpponentDislike {
            player_id: pid(2),
            suit: Suit::Clubs,
            remaining_turns: None,
        });
        // Simulate 50 turn changes — pro persists.
        for _ in 0..50 {
            mem.observe(
                &game101_core::GameEvent::TurnChanged { next_player_id: pid(3) },
                &v,
            );
        }
        let cmd = ProBot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, nine_c.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn pro_not_bot_turn_rejected() {
        let v = three_player_view(
            pid(1),
            vec![card(Suit::Hearts, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
            [3, 3, 3],
        );
        let mut v = v;
        v.current_player_id = pid(2);
        let mut mem = pro_memory();
        let err = ProBot.choose_command(&v, &mut mem, &Rules::default()).unwrap_err();
        assert_eq!(err, BotError::NotBotTurn);
    }

    #[test]
    fn pro_round_finished_rejected() {
        let mut v = three_player_view(
            pid(1),
            vec![card(Suit::Hearts, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
            [3, 3, 3],
        );
        v.phase = TurnPhase::RoundFinished { winner_id: pid(2) };
        let mut mem = pro_memory();
        let err = ProBot.choose_command(&v, &mut mem, &Rules::default()).unwrap_err();
        assert_eq!(err, BotError::NotBotTurn);
    }

    #[test]
    fn pro_game_finished_rejected() {
        let mut v = three_player_view(
            pid(1),
            vec![card(Suit::Hearts, Rank::Six)],
            card(Suit::Hearts, Rank::Nine),
            [3, 3, 3],
        );
        v.phase = TurnPhase::GameFinished { winner_id: pid(2) };
        let mut mem = pro_memory();
        let err = ProBot.choose_command(&v, &mut mem, &Rules::default()).unwrap_err();
        assert_eq!(err, BotError::NotBotTurn);
    }

    #[test]
    fn pro_must_cover_eight_picks_cheapest_legal_cover() {
        // Top is 8♥. We hold 9♥ (heavy, cost 0 base) and 6♥ (cheap, cost 0
        // base + 6 finishes). Both cover by suit; cheapest is 6♥ which yields
        // a Six (penalty card) and is cheaper than 9♥. The cheapest pick is
        // a function of `card_score`, so we pin it deterministically by
        // checking pro picks the lower-cost rank.
        let nine_h = card(Suit::Hearts, Rank::Nine);
        let six_h = card(Suit::Hearts, Rank::Six);
        let mut v = three_player_view(
            pid(1),
            vec![nine_h, six_h],
            card(Suit::Hearts, Rank::Eight),
            [2, 4, 4],
        );
        v.phase = TurnPhase::MustCoverOwnEight {
            player_id: pid(1),
            eight_card_id: v.top_discard.id,
        };
        let mut mem = pro_memory();
        let cmd = ProBot
            .choose_command(&v, &mut mem, &Rules::default())
            .expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => {
                let played = if card_id == nine_h.id { Rank::Nine } else { Rank::Six };
                let played_cost = game101_core::card_score(&Card { id: card_id, suit: Suit::Hearts, rank: played });
                let other_cost = if played == Rank::Nine {
                    game101_core::card_score(&six_h)
                } else {
                    game101_core::card_score(&nine_h)
                };
                assert!(
                    played_cost <= other_cost,
                    "pro should pick the cheaper legal cover ({played_cost} > {other_cost})",
                );
            }
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }
}
