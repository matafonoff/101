use serde::{Deserialize, Serialize};

/// Configurable rule parameters for Game 101.
///
/// Only fields that genuinely vary between rule sets live here; behaviors that
/// are always on under the Siberian rules (queen covers any, ace skips next,
/// eight must be covered, opening card applies effects, draw/play after draw,
/// etc.) are baked into the engine and not surfaced as toggles.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rules {
    pub target_score: i32,
    pub regular_hand_size: u8,
    pub dealer_hand_size: u8,
    pub six_penalty_draw: u8,
    pub seven_penalty_draw: u8,
    pub king_of_spades_penalty_draw: u8,
    pub ten_reverses_direction: bool,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            target_score: 101,
            regular_hand_size: 4,
            dealer_hand_size: 3,
            six_penalty_draw: 1,
            seven_penalty_draw: 2,
            king_of_spades_penalty_draw: 4,
            ten_reverses_direction: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_leaves_ten_not_reversing_direction() {
        let rules = Rules::default();
        assert_eq!(rules.target_score, 101);
        assert_eq!(rules.regular_hand_size, 4);
        assert_eq!(rules.dealer_hand_size, 3);
        assert_eq!(rules.six_penalty_draw, 1);
        assert_eq!(rules.seven_penalty_draw, 2);
        assert_eq!(rules.king_of_spades_penalty_draw, 4);
        assert!(!rules.ten_reverses_direction);
    }

    #[test]
    fn rules_serde_round_trip() {
        let rules = Rules::default();
        let json = serde_json::to_string(&rules).expect("serialize Rules");
        let back: Rules = serde_json::from_str(&json).expect("deserialize Rules");
        assert_eq!(rules, back);
    }
}
