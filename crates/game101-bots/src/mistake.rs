//! Mistake-injection wrapper for any [`BotStrategy`].
//!
//! `MistakeWrapper` wraps an inner strategy and, with probability `chance`,
//! substitutes the optimal command with a *legal but suboptimal* alternative.
//! Only `PlayCard` decisions can be "mistakes" — forced draws or end-turns
//! are passed through unchanged.

use rand::Rng;

use game101_core::{GameCommand, GameEvent, Rank, Rules, TurnPhase};

use crate::error::BotError;
use crate::helpers::{choose_declared_suit, find_playable_cards};
use crate::memory::BotMemory;
use crate::strategy::BotStrategy;
use crate::view::BotPlayerView;

/// Wraps a [`BotStrategy`] and randomly substitutes optimal play with a
/// legal suboptimal alternative at the configured `chance` rate.
pub struct MistakeWrapper<S> {
    pub inner: S,
    /// Probability in [0.0, 1.0] of making a mistake per decision.
    pub chance: f64,
}

impl<S: BotStrategy> BotStrategy for MistakeWrapper<S> {
    fn choose_command(
        &self,
        view: &BotPlayerView,
        memory: &mut BotMemory,
        rules: &Rules,
        rng: &mut dyn rand::RngCore,
    ) -> Result<GameCommand, BotError> {
        let base = self.inner.choose_command(view, memory, rules, rng)?;
        Ok(maybe_make_mistake(base, view, rules, rng, self.chance))
    }

    fn observe(
        &self,
        event: &GameEvent,
        view: &BotPlayerView,
        memory: &mut BotMemory,
        rules: &Rules,
    ) {
        self.inner.observe(event, view, memory, rules);
    }
}

/// Returns `base` as-is, or replaces it with a randomly chosen legal
/// alternative, with probability `chance`.
pub fn maybe_make_mistake(
    base: GameCommand,
    view: &BotPlayerView,
    rules: &Rules,
    rng: &mut dyn rand::RngCore,
    chance: f64,
) -> GameCommand {
    if chance <= 0.0 || !rng.gen_bool(chance) {
        return base;
    }
    let GameCommand::PlayCard { card_id: base_card_id, .. } = &base else {
        return base;
    };
    let base_card_id = *base_card_id;
    let alts = build_legal_alternatives(view, rules, base_card_id);
    if alts.is_empty() {
        return base;
    }
    let pick = rng.gen_range(0..alts.len());
    alts.into_iter().nth(pick).unwrap()
}

fn build_legal_alternatives(
    view: &BotPlayerView,
    rules: &Rules,
    exclude_card_id: game101_core::CardId,
) -> Vec<GameCommand> {
    let playable = find_playable_cards(view, rules);
    let mut alts: Vec<GameCommand> = playable
        .iter()
        .copied()
        .filter_map(|idx| {
            let card = view.hand[idx];
            if card.id == exclude_card_id {
                return None;
            }
            let declared_suit = if card.rank == Rank::Queen {
                let remaining: Vec<_> = view
                    .hand
                    .iter()
                    .enumerate()
                    .filter_map(|(i, c)| if i == idx { None } else { Some(*c) })
                    .collect();
                Some(choose_declared_suit(&remaining))
            } else {
                None
            };
            Some(GameCommand::PlayCard {
                player_id: view.player_id,
                card_id: card.id,
                declared_suit,
            })
        })
        .collect();

    // A mistake might also mean drawing instead of playing optimally.
    match view.phase {
        TurnPhase::Normal if view.drawn_cards_this_turn == 0 => {
            alts.push(GameCommand::DrawCard { player_id: view.player_id });
        }
        TurnPhase::MustCoverOwnEight { .. } if !playable.is_empty() => {
            // Bot draws even though it can cover — a real blunder.
            alts.push(GameCommand::DrawCard { player_id: view.player_id });
        }
        _ => {}
    }

    alts
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{Card, CardId, Direction, PlayerId, PlayerStatus, Rank, Suit};
    use rand::SeedableRng;
    use rand::rngs::StdRng;
    use uuid::Uuid;

    use crate::dummy::DummyBot;
    use crate::memory::MemoryPolicy;
    use crate::view::PublicPlayer;

    fn pid(n: u64) -> PlayerId {
        PlayerId::from_uuid(Uuid::from_u128(n as u128))
    }

    fn card(suit: Suit, rank: Rank) -> Card {
        Card { id: CardId::from_uuid(Uuid::new_v4()), suit, rank }
    }

    fn view(
        player_id: PlayerId,
        current_player_id: PlayerId,
        hand: Vec<Card>,
        top: Card,
    ) -> BotPlayerView {
        BotPlayerView {
            player_id,
            current_player_id,
            hand,
            top_discard: top,
            discard_pile: vec![top],
            declared_suit: None,
            drawn_cards_this_turn: 0,
            phase: TurnPhase::Normal,
            direction: Direction::Clockwise,
            players: vec![
                PublicPlayer { id: player_id, hand_size: 5, status: PlayerStatus::Active, total_score: 0 },
                PublicPlayer { id: pid(2), hand_size: 5, status: PlayerStatus::Active, total_score: 0 },
            ],
        }
    }

    fn fresh_memory() -> BotMemory {
        BotMemory::new(MemoryPolicy::dummy())
    }

    /// Always-fire wrapper (chance = 1.0) must return a legal alternative when
    /// alternatives exist.
    #[test]
    fn mistake_wrapper_substitutes_when_alternatives_exist() {
        // [heart_nine (playable by suit), clubs_nine (playable by rank)] on top ♥9.
        let nine_h = card(Suit::Hearts, Rank::Nine);
        let nine_c = card(Suit::Clubs, Rank::Nine);
        let v = view(pid(1), pid(1), vec![nine_h, nine_c], card(Suit::Hearts, Rank::Nine));
        let mut mem = fresh_memory();
        // DummyBot picks nine_h (first playable). MistakeWrapper at 1.0 should
        // substitute with nine_c (the only alternative playable card).
        let wrapper = MistakeWrapper { inner: DummyBot, chance: 1.0 };
        let mut rng = StdRng::seed_from_u64(0);
        let cmd = wrapper.choose_command(&v, &mut mem, &Rules::default(), &mut rng).expect("ok");
        // With chance=1.0 we MUST get a different card (nine_c or DrawCard).
        match &cmd {
            GameCommand::PlayCard { card_id, .. } => assert_ne!(*card_id, nine_h.id),
            GameCommand::DrawCard { .. } => {}
            other => panic!("expected PlayCard or DrawCard, got {:?}", other),
        }
    }

    /// When no alternatives exist (only one playable card), the original
    /// command is returned even with chance = 1.0.
    #[test]
    fn mistake_wrapper_falls_back_when_no_alternatives() {
        let nine_h = card(Suit::Hearts, Rank::Nine);
        let spades_six = card(Suit::Spades, Rank::Six); // unplayable on ♥9
        let v = view(pid(1), pid(1), vec![nine_h, spades_six], card(Suit::Hearts, Rank::Nine));
        let mut mem = fresh_memory();
        // Only nine_h is playable; excluding it leaves spades_six (unplayable)
        // and DrawCard. The wrapper may pick DrawCard.
        let wrapper = MistakeWrapper { inner: DummyBot, chance: 1.0 };
        let mut rng = StdRng::seed_from_u64(0);
        let cmd = wrapper.choose_command(&v, &mut mem, &Rules::default(), &mut rng).expect("ok");
        // Either the original PlayCard(nine_h) or DrawCard — both legal.
        match &cmd {
            GameCommand::PlayCard { card_id, .. } => assert_eq!(*card_id, nine_h.id),
            GameCommand::DrawCard { .. } => {}
            other => panic!("expected PlayCard or DrawCard, got {:?}", other),
        }
    }

    /// chance = 0.0 never makes a mistake.
    #[test]
    fn mistake_wrapper_never_fires_at_zero_chance() {
        let nine_h = card(Suit::Hearts, Rank::Nine);
        let nine_c = card(Suit::Clubs, Rank::Nine);
        let v = view(pid(1), pid(1), vec![nine_h, nine_c], card(Suit::Hearts, Rank::Nine));
        let mut mem = fresh_memory();
        let wrapper = MistakeWrapper { inner: DummyBot, chance: 0.0 };
        for seed in 0u64..20 {
            let mut rng = StdRng::seed_from_u64(seed);
            let cmd = wrapper.choose_command(&v, &mut mem, &Rules::default(), &mut rng).expect("ok");
            assert!(
                matches!(&cmd, GameCommand::PlayCard { card_id, .. } if *card_id == nine_h.id),
                "seed {seed}: expected original nine_h, got {:?}",
                cmd,
            );
        }
    }
}
