use crate::dummy::DummyBot;
use crate::intermediate::IntermediateBot;
use crate::memory::{BotMemory, MemoryPolicy};
use crate::mistake::MistakeWrapper;
use crate::pro::ProBot;
use crate::strategy::BotStrategy;

/// Difficulty tiers exposed to the host. Each strictly extends the previous:
/// `Dummy` ⊂ `Intermediate` (adds score-min, queen-save, short-term dislikes)
/// ⊂ `Pro` (adds weak-opponent targeting, K-spades caution, reverse-direction
/// tactic, persistent dislikes, discard tracking).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BotDifficulty {
    Dummy,
    Intermediate,
    Pro,
}

/// Probability of making a legal-but-suboptimal mistake per decision,
/// by difficulty tier. Higher difficulty → fewer mistakes.
pub fn mistake_chance_for(difficulty: BotDifficulty) -> f64 {
    match difficulty {
        BotDifficulty::Dummy => 0.30,
        BotDifficulty::Intermediate => 0.12,
        BotDifficulty::Pro => 0.03,
    }
}

/// Build a fresh strategy for a given difficulty, wrapped in [`MistakeWrapper`]
/// so bots probabilistically make legal but suboptimal moves.
///
/// Returns a boxed trait object so the host can store mixed-difficulty bots
/// in a single collection without generic plumbing.
pub fn create_bot_strategy(difficulty: BotDifficulty) -> Box<dyn BotStrategy> {
    let chance = mistake_chance_for(difficulty);
    match difficulty {
        BotDifficulty::Dummy => Box::new(MistakeWrapper { inner: DummyBot, chance }),
        BotDifficulty::Intermediate => Box::new(MistakeWrapper { inner: IntermediateBot, chance }),
        BotDifficulty::Pro => Box::new(MistakeWrapper { inner: ProBot, chance }),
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
    use rand::SeedableRng;
    use rand::rngs::StdRng;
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
            current_player_id: my_id,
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

    /// Dummy with an unplayable hand must draw — MistakeWrapper passes through
    /// DrawCard unchanged (only PlayCard decisions can be "mistakes").
    #[test]
    fn factory_dummy_forced_draw_is_not_affected_by_mistake_wrapper() {
        let bot = create_bot_strategy(BotDifficulty::Dummy);
        let v = three_player_view(
            pid(1),
            vec![card(Suit::Spades, Rank::Six)], // unplayable on ♥9
            card(Suit::Hearts, Rank::Nine),
            [1, 4, 4],
        );
        let mut mem = create_bot_memory(BotDifficulty::Dummy);
        let mut rng = StdRng::seed_from_u64(0);
        let cmd = bot.choose_command(&v, &mut mem, &Rules::default(), &mut rng).expect("ok");
        assert!(matches!(cmd, GameCommand::DrawCard { player_id } if player_id == pid(1)));
    }

    /// Mistake chance values match expected tier probabilities.
    #[test]
    fn factory_mistake_chances_are_correct() {
        assert_eq!(mistake_chance_for(BotDifficulty::Dummy), 0.30);
        assert_eq!(mistake_chance_for(BotDifficulty::Intermediate), 0.12);
        assert_eq!(mistake_chance_for(BotDifficulty::Pro), 0.03);
    }

    /// create_bot_strategy returns Ok commands for all tiers (smoke test).
    #[test]
    fn factory_all_tiers_produce_legal_commands() {
        let top = card(Suit::Hearts, Rank::Nine);
        let playable = card(Suit::Hearts, Rank::Six);

        for difficulty in [BotDifficulty::Dummy, BotDifficulty::Intermediate, BotDifficulty::Pro] {
            let bot = create_bot_strategy(difficulty);
            let v = three_player_view(pid(1), vec![playable], top, [1, 4, 4]);
            let mut mem = create_bot_memory(difficulty);
            let mut rng = StdRng::seed_from_u64(42);
            let cmd = bot.choose_command(&v, &mut mem, &Rules::default(), &mut rng);
            assert!(cmd.is_ok(), "{:?} strategy returned error: {:?}", difficulty, cmd);
        }
    }
}
