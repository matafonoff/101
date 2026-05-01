use crate::dummy::DummyBot;
use crate::intermediate::IntermediateBot;
use crate::memory::{BotMemory, MemoryPolicy};
use crate::pro::ProBot;
use crate::strategy::BotStrategy;

/// Difficulty tiers exposed to the host. Each strictly extends the previous:
/// `Dummy` ⊂ `Intermediate` (adds score-min, queen-save, short-term dislikes)
/// ⊂ `Pro` (adds weak-opponent targeting, K-spades caution, reverse-direction
/// tactic, persistent dislikes, discard tracking).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotDifficulty {
    Dummy,
    Intermediate,
    Pro,
}

/// Build a fresh strategy for a given difficulty.
///
/// Returns a boxed trait object so the host can store mixed-difficulty bots
/// in a single collection without generic plumbing.
pub fn create_bot_strategy(difficulty: BotDifficulty) -> Box<dyn BotStrategy> {
    match difficulty {
        BotDifficulty::Dummy => Box::new(DummyBot),
        BotDifficulty::Intermediate => Box::new(IntermediateBot),
        BotDifficulty::Pro => Box::new(ProBot),
    }
}

/// Build a fresh memory matching the difficulty's policy.
///
/// Pairs naturally with [`create_bot_strategy`] — the host typically calls
/// both to materialise a (strategy, memory) pair when seating a bot.
pub fn create_bot_memory(difficulty: BotDifficulty) -> BotMemory {
    let policy = match difficulty {
        BotDifficulty::Dummy => MemoryPolicy::dummy(),
        BotDifficulty::Intermediate => MemoryPolicy::intermediate(),
        BotDifficulty::Pro => MemoryPolicy::pro(),
    };
    BotMemory::new(policy)
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{
        Card, CardId, Direction, GameCommand, PlayerId, PlayerStatus, Rank, Rules, Suit, TurnPhase,
    };
    use uuid::Uuid;

    use crate::view::{BotPlayerView, PublicPlayer};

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

    #[test]
    fn factory_dummy_creates_memory_with_zero_ttl_no_discard_tracking() {
        let mem = create_bot_memory(BotDifficulty::Dummy);
        assert_eq!(mem.policy.dislike_ttl_turns, Some(0));
        assert!(!mem.policy.track_discards);
    }

    #[test]
    fn factory_intermediate_creates_memory_with_two_turn_ttl() {
        let mem = create_bot_memory(BotDifficulty::Intermediate);
        assert_eq!(mem.policy.dislike_ttl_turns, Some(2));
        assert!(!mem.policy.track_discards);
    }

    #[test]
    fn factory_pro_creates_memory_with_persistent_dislikes_and_discard_tracking() {
        let mem = create_bot_memory(BotDifficulty::Pro);
        assert_eq!(mem.policy.dislike_ttl_turns, None);
        assert!(mem.policy.track_discards);
    }

    #[test]
    fn factory_dummy_dispatches_to_dummy_strategy() {
        let bot = create_bot_strategy(BotDifficulty::Dummy);
        let v = three_player_view(
            pid(1),
            vec![card(Suit::Spades, Rank::Six)], // unplayable
            card(Suit::Hearts, Rank::Nine),
            [1, 4, 4],
        );
        let mut mem = create_bot_memory(BotDifficulty::Dummy);
        let cmd = bot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        assert!(matches!(cmd, GameCommand::DrawCard { player_id } if player_id == pid(1)));
    }

    #[test]
    fn factory_intermediate_dispatches_to_intermediate_strategy() {
        // [9♥ (weight 0), A♥ (weight 14 + 5 multi-player = 19)]. Intermediate
        // picks the ace; Dummy would pick the first hand index (the nine).
        let nine = card(Suit::Hearts, Rank::Nine);
        let ace = card(Suit::Hearts, Rank::Ace);
        let v = three_player_view(
            pid(1),
            vec![nine, ace],
            card(Suit::Hearts, Rank::Nine),
            [2, 4, 4],
        );

        let bot = create_bot_strategy(BotDifficulty::Intermediate);
        let mut mem = create_bot_memory(BotDifficulty::Intermediate);
        let cmd = bot.choose_command(&v, &mut mem, &Rules::default()).expect("ok");
        match cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, ace.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }

        // Dummy on the same view picks the nine (first valid).
        let dummy = create_bot_strategy(BotDifficulty::Dummy);
        let mut dummy_mem = create_bot_memory(BotDifficulty::Dummy);
        let dummy_cmd = dummy.choose_command(&v, &mut dummy_mem, &Rules::default()).expect("ok");
        match dummy_cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, nine.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }

    #[test]
    fn factory_pro_dispatches_to_pro_strategy() {
        // Weak-opponent test: [9♥, 6♥], top 9♥, P2 (next) hand_size = 2 vs P3 = 5.
        // Pro picks 6♥ (weak-target +12). Intermediate also picks 6♥ on this
        // setup (penalty bonus dominates), but Pro's signal compounds. Use a
        // setup where Pro and Intermediate diverge via reverse-direction
        // bonus instead: [9♣ (weight 0), 10♥ (weight 10)] on top 10♣.
        // - Intermediate: Tens are not specials in its scoring; weight 10 → picks 10.
        //   Wait — both pick 10 then. Use [9♣ (weight 0), 10♣ (weight 10 base)] vs
        //   reversal flip. Intermediate picks 10 (weight 10), Pro picks 10 (weight 10
        //   + 10 reverse). Outcome same.
        //
        // Differentiator: K-spades caution. [9♣, J♠] on top 9♠.
        // - Intermediate: 9♣ = 0, J♠ = 2. Picks J♠.
        // - Pro (K-spades live): J♠ = 2 - 15 = -13, 9♣ = 0. Picks 9♣.
        let nine_c = card(Suit::Clubs, Rank::Nine);
        let jack_s = card(Suit::Spades, Rank::Jack);
        let v = three_player_view(
            pid(1),
            vec![nine_c, jack_s],
            card(Suit::Spades, Rank::Nine),
            [2, 4, 4],
        );

        let pro = create_bot_strategy(BotDifficulty::Pro);
        let mut pro_mem = create_bot_memory(BotDifficulty::Pro);
        let pro_cmd = pro.choose_command(&v, &mut pro_mem, &Rules::default()).expect("ok");
        match pro_cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, nine_c.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }

        let inter = create_bot_strategy(BotDifficulty::Intermediate);
        let mut inter_mem = create_bot_memory(BotDifficulty::Intermediate);
        let inter_cmd = inter.choose_command(&v, &mut inter_mem, &Rules::default()).expect("ok");
        match inter_cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(card_id, jack_s.id),
            other => panic!("expected PlayCard, got {:?}", other),
        }
    }
}
