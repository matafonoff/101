use game101_bots::BotDifficulty;
use serde::{Deserialize, Serialize};

/// Public-safe representation of a single card. IDs are stringified UUIDs.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CardDto {
    pub id: String,
    pub suit: String,
    pub rank: String,
}

/// One row in the seat list. Hand contents are never exposed here — only the
/// hand size — so the UI can render opponents without seeing their cards.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PlayerViewDto {
    pub id: String,
    pub display_name: String,
    pub kind: String,
    pub status: String,
    pub hand_size: usize,
    pub total_score: i32,
    pub bot_difficulty: Option<String>,
}

/// Snapshot returned by every Tauri command. Carries the human's own hand
/// (the only hand we may reveal) plus the events emitted by the most recent
/// command (human action + any bot actions that followed).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LocalGameViewDto {
    pub players: Vec<PlayerViewDto>,
    pub current_player_id: String,
    pub your_player_id: String,
    pub top_discard: CardDto,
    pub declared_suit: Option<String>,
    pub phase: String,
    pub your_hand: Vec<CardDto>,
    pub can_end_turn: bool,
    pub round_number: u32,
    pub last_events: Vec<GameEventDto>,
    pub round_winner_id: Option<String>,
    pub game_winner_id: Option<String>,
}

/// Sanitised event variants. `CardsDrawn` only carries actual card payloads
/// when the human is the drawer; otherwise just `count`. `DeckShuffled`
/// hides the deck order.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum GameEventDto {
    RoundStarted {
        round_id: String,
        dealer_id: String,
        opening: CardDto,
    },
    CardPlayed {
        player_id: String,
        card: CardDto,
        declared_suit: Option<String>,
    },
    CardsDrawn {
        player_id: String,
        cards: Option<Vec<CardDto>>,
        count: u32,
    },
    DeckShuffled,
    TurnSkipped {
        player_id: String,
    },
    SuitDeclared {
        player_id: String,
        suit: String,
    },
    DirectionChanged {
        new_direction: String,
    },
    TurnChanged {
        next_player_id: String,
    },
    RoundFinished {
        winner_id: String,
        round_id: String,
    },
    ScoreApplied {
        player_id: String,
        delta: i32,
        total: i32,
    },
    PlayerEliminated {
        player_id: String,
    },
    GameFinished {
        winner_id: String,
    },
}

/// Request payload for `create_local_game`. The UI sends either:
/// - `bot_difficulties`: explicit per-bot difficulty list (length must equal
///   `bot_count`); takes priority when present.
/// - `stake_tier`: ignored when `bot_difficulties` is set; otherwise the
///   runtime derives the seating preset.
/// - Neither: defaults to a `Medium` preset.
#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateLocalGameRequest {
    pub human_player_name: String,
    pub bot_count: u8,
    pub bot_difficulties: Option<Vec<String>>,
    pub stake_tier: Option<String>,
}

/// Coarse difficulty preset driven by the (currently informal) "stakes"
/// concept. `Medium` is the default seating used when the request supplies
/// neither an explicit list nor a tier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StakeTier {
    Low,
    Medium,
    High,
}

impl StakeTier {
    pub fn parse(value: &str) -> Option<Self> {
        match value.to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            _ => None,
        }
    }
}

/// Build a per-bot difficulty list for a stake tier.
///
/// - **Low**: "warm-up table" — at most one Intermediate, the rest Dummy.
/// - **Medium**: "regular game" — at most one Pro, the rest Intermediate.
/// - **High**: "championship table" — every seat is a Pro.
///
/// `bot_count == 0` returns an empty vec (the runtime validates the count
/// separately, so we never panic here).
pub fn preset_for_stake(tier: StakeTier, bot_count: u8) -> Vec<BotDifficulty> {
    let n = bot_count as usize;
    match tier {
        StakeTier::Low => (0..n)
            .map(|i| if i == 0 { BotDifficulty::Intermediate } else { BotDifficulty::Dummy })
            .collect(),
        StakeTier::Medium => (0..n)
            .map(|i| if i == 0 { BotDifficulty::Pro } else { BotDifficulty::Intermediate })
            .collect(),
        StakeTier::High => (0..n).map(|_| BotDifficulty::Pro).collect(),
    }
}

/// Parse the wire-format difficulty string. Case-insensitive.
pub fn parse_bot_difficulty(value: &str) -> Option<BotDifficulty> {
    match value.to_ascii_lowercase().as_str() {
        "dummy" => Some(BotDifficulty::Dummy),
        "intermediate" => Some(BotDifficulty::Intermediate),
        "pro" => Some(BotDifficulty::Pro),
        _ => None,
    }
}

/// Reverse of [`parse_bot_difficulty`].
pub fn bot_difficulty_to_string(d: BotDifficulty) -> String {
    match d {
        BotDifficulty::Dummy => "dummy".to_string(),
        BotDifficulty::Intermediate => "intermediate".to_string(),
        BotDifficulty::Pro => "pro".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_for_stake_low() {
        let p = preset_for_stake(StakeTier::Low, 3);
        assert_eq!(p, vec![BotDifficulty::Intermediate, BotDifficulty::Dummy, BotDifficulty::Dummy]);
    }

    #[test]
    fn preset_for_stake_medium() {
        let p = preset_for_stake(StakeTier::Medium, 4);
        assert_eq!(
            p,
            vec![
                BotDifficulty::Pro,
                BotDifficulty::Intermediate,
                BotDifficulty::Intermediate,
                BotDifficulty::Intermediate,
            ]
        );
    }

    #[test]
    fn preset_for_stake_high() {
        let p = preset_for_stake(StakeTier::High, 2);
        assert_eq!(p, vec![BotDifficulty::Pro, BotDifficulty::Pro]);
    }

    #[test]
    fn preset_for_stake_zero_bots_empty() {
        assert!(preset_for_stake(StakeTier::Medium, 0).is_empty());
    }

    #[test]
    fn parse_stake_tier_case_insensitive() {
        assert_eq!(StakeTier::parse("LOW"), Some(StakeTier::Low));
        assert_eq!(StakeTier::parse("Medium"), Some(StakeTier::Medium));
        assert_eq!(StakeTier::parse("high"), Some(StakeTier::High));
        assert_eq!(StakeTier::parse("epic"), None);
    }

    #[test]
    fn parse_bot_difficulty_case_insensitive() {
        assert_eq!(parse_bot_difficulty("Dummy"), Some(BotDifficulty::Dummy));
        assert_eq!(
            parse_bot_difficulty("INTERMEDIATE"),
            Some(BotDifficulty::Intermediate)
        );
        assert_eq!(parse_bot_difficulty("pro"), Some(BotDifficulty::Pro));
        assert_eq!(parse_bot_difficulty("expert"), None);
    }

    #[test]
    fn card_dto_serializes_camel_case() {
        let card = CardDto {
            id: "00000000-0000-0000-0000-000000000000".to_string(),
            suit: "hearts".to_string(),
            rank: "queen".to_string(),
        };
        let json = serde_json::to_string(&card).unwrap();
        assert_eq!(
            json,
            r#"{"id":"00000000-0000-0000-0000-000000000000","suit":"hearts","rank":"queen"}"#
        );
    }

    #[test]
    fn player_view_dto_serializes_camel_case() {
        let p = PlayerViewDto {
            id: "x".to_string(),
            display_name: "Alice".to_string(),
            kind: "human".to_string(),
            status: "active".to_string(),
            hand_size: 4,
            total_score: 12,
            bot_difficulty: None,
        };
        let json = serde_json::to_string(&p).unwrap();
        assert!(json.contains("\"displayName\":\"Alice\""));
        assert!(json.contains("\"handSize\":4"));
        assert!(json.contains("\"totalScore\":12"));
        assert!(json.contains("\"botDifficulty\":null"));
    }

    #[test]
    fn game_event_dto_tagged_serialization() {
        let evt = GameEventDto::TurnChanged { next_player_id: "p2".to_string() };
        let json = serde_json::to_string(&evt).unwrap();
        assert!(json.contains("\"type\":\"turnChanged\""));
        assert!(json.contains("\"nextPlayerId\":\"p2\""));
    }

    #[test]
    fn game_event_dto_cards_drawn_round_trip() {
        let evt = GameEventDto::CardsDrawn {
            player_id: "p1".to_string(),
            cards: None,
            count: 2,
        };
        let json = serde_json::to_string(&evt).unwrap();
        let back: GameEventDto = serde_json::from_str(&json).unwrap();
        assert_eq!(evt, back);
    }
}
