use serde::{Deserialize, Serialize};

use crate::card::{Card, Rank, Suit};

/// Result of applying the total-score rule to a provisional total.
///
/// Callers map this to a concrete `total` and an optional elimination:
/// - `Continue` -> keep `provisional` as the new total.
/// - `Reset`    -> set new total to `0` (provisional was exactly +/-101).
/// - `Eliminate` -> keep `provisional`, mark player eliminated.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ScoreRuleResult {
    Continue,
    Reset,
    Eliminate,
}

/// Per-card score under Siberian rules.
pub fn card_score(card: &Card) -> i32 {
    match card.rank {
        Rank::Six => 6,
        Rank::Seven => 7,
        Rank::Eight => 8,
        Rank::Nine => 0,
        Rank::Ten => 10,
        Rank::Jack => 2,
        Rank::Queen => 3,
        Rank::King => 4,
        Rank::Ace => 11,
    }
}

/// Score of a held hand at round finish.
///
/// Special: if the hand is exactly one card and it is a queen, the score is
/// 20 (regular queen) or 40 (queen of spades). Otherwise, the sum of card
/// scores.
pub fn hand_score(cards: &[Card]) -> i32 {
    if cards.len() == 1 && cards[0].rank == Rank::Queen {
        if cards[0].suit == Suit::Spades { 40 } else { 20 }
    } else {
        cards.iter().map(card_score).sum()
    }
}

/// Bonus applied to the round winner based on their last played card.
///
/// Finishing on a queen yields a negative bonus (-20 regular, -40 spades).
/// Any other finishing card yields zero.
pub fn finish_bonus(last_card: &Card) -> i32 {
    if last_card.rank == Rank::Queen {
        if last_card.suit == Suit::Spades { -40 } else { -20 }
    } else {
        0
    }
}

/// Apply the +/-101 reset and elimination rule to a provisional total.
///
/// Reset takes priority: a provisional total of exactly +/-101 returns
/// `Reset` even though it would otherwise satisfy `> 101`.
pub fn apply_total_score_rule(total: i32) -> ScoreRuleResult {
    if total == 101 || total == -101 {
        ScoreRuleResult::Reset
    } else if total > 101 {
        ScoreRuleResult::Eliminate
    } else {
        ScoreRuleResult::Continue
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::CardId;

    fn card(suit: Suit, rank: Rank) -> Card {
        Card { id: CardId::new(), suit, rank }
    }

    #[test]
    fn card_score_for_each_rank() {
        assert_eq!(card_score(&card(Suit::Clubs, Rank::Six)), 6);
        assert_eq!(card_score(&card(Suit::Clubs, Rank::Seven)), 7);
        assert_eq!(card_score(&card(Suit::Clubs, Rank::Eight)), 8);
        assert_eq!(card_score(&card(Suit::Clubs, Rank::Nine)), 0);
        assert_eq!(card_score(&card(Suit::Clubs, Rank::Ten)), 10);
        assert_eq!(card_score(&card(Suit::Clubs, Rank::Jack)), 2);
        assert_eq!(card_score(&card(Suit::Clubs, Rank::Queen)), 3);
        assert_eq!(card_score(&card(Suit::Clubs, Rank::King)), 4);
        assert_eq!(card_score(&card(Suit::Clubs, Rank::Ace)), 11);
    }

    #[test]
    fn hand_score_sums_simple() {
        let hand = vec![
            card(Suit::Clubs, Rank::Six),
            card(Suit::Diamonds, Rank::Seven),
        ];
        assert_eq!(hand_score(&hand), 13);
    }

    #[test]
    fn hand_score_one_card_queen_regular() {
        let hand = vec![card(Suit::Clubs, Rank::Queen)];
        assert_eq!(hand_score(&hand), 20);
    }

    #[test]
    fn hand_score_one_card_queen_spades() {
        let hand = vec![card(Suit::Spades, Rank::Queen)];
        assert_eq!(hand_score(&hand), 40);
    }

    #[test]
    fn hand_score_two_cards_with_queen_regular_value() {
        let hand = vec![
            card(Suit::Clubs, Rank::Queen),
            card(Suit::Diamonds, Rank::Nine),
        ];
        assert_eq!(hand_score(&hand), 3);
    }

    #[test]
    fn hand_score_empty_is_zero() {
        assert_eq!(hand_score(&[]), 0);
    }

    #[test]
    fn finish_bonus_queen_regular() {
        assert_eq!(finish_bonus(&card(Suit::Hearts, Rank::Queen)), -20);
        assert_eq!(finish_bonus(&card(Suit::Clubs, Rank::Queen)), -20);
        assert_eq!(finish_bonus(&card(Suit::Diamonds, Rank::Queen)), -20);
    }

    #[test]
    fn finish_bonus_queen_spades() {
        assert_eq!(finish_bonus(&card(Suit::Spades, Rank::Queen)), -40);
    }

    #[test]
    fn finish_bonus_non_queen_zero() {
        for &rank in &[
            Rank::Six,
            Rank::Seven,
            Rank::Eight,
            Rank::Nine,
            Rank::Ten,
            Rank::Jack,
            Rank::King,
            Rank::Ace,
        ] {
            assert_eq!(finish_bonus(&card(Suit::Hearts, rank)), 0);
        }
    }

    #[test]
    fn apply_total_score_rule_continue() {
        assert_eq!(apply_total_score_rule(0), ScoreRuleResult::Continue);
        assert_eq!(apply_total_score_rule(99), ScoreRuleResult::Continue);
        assert_eq!(apply_total_score_rule(100), ScoreRuleResult::Continue);
        assert_eq!(apply_total_score_rule(-50), ScoreRuleResult::Continue);
    }

    #[test]
    fn apply_total_score_rule_reset_positive() {
        assert_eq!(apply_total_score_rule(101), ScoreRuleResult::Reset);
    }

    #[test]
    fn apply_total_score_rule_reset_negative() {
        assert_eq!(apply_total_score_rule(-101), ScoreRuleResult::Reset);
    }

    #[test]
    fn apply_total_score_rule_eliminate() {
        assert_eq!(apply_total_score_rule(102), ScoreRuleResult::Eliminate);
        assert_eq!(apply_total_score_rule(200), ScoreRuleResult::Eliminate);
    }
}
