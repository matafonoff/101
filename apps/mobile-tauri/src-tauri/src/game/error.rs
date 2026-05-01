use std::fmt;

use game101_bots::BotError;
use game101_core::GameError;

/// Anything that can go wrong inside a Tauri command before it produces a
/// view DTO. `Display` is used directly to build the human-readable error
/// string returned to the UI layer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommandError {
    /// Wraps a core engine rule violation (out of turn, invalid move, etc.).
    Game(GameError),
    /// Wraps a bot-side error (NotBotTurn, InvalidView). Surfacing these as
    /// strings is rare but possible if the bot loop is fed an inconsistent
    /// view; we never panic on them.
    Bot(BotError),
    /// A command was called before `create_local_game`, or after a game has
    /// fully finished and not reset.
    NoActiveGame,
    /// Malformed request payload (bad UUID, bad enum string, count out of
    /// range, mismatched difficulties length, etc.).
    BadInput(String),
}

impl fmt::Display for CommandError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Game(err) => write!(f, "{err}"),
            Self::Bot(err) => write!(f, "{err}"),
            Self::NoActiveGame => write!(f, "no active game"),
            Self::BadInput(msg) => write!(f, "invalid input: {msg}"),
        }
    }
}

impl std::error::Error for CommandError {}

impl From<GameError> for CommandError {
    fn from(value: GameError) -> Self {
        Self::Game(value)
    }
}

impl From<BotError> for CommandError {
    fn from(value: BotError) -> Self {
        Self::Bot(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use game101_core::{CardId, GameError, PlayerId};
    use uuid::Uuid;

    #[test]
    fn from_game_error_preserves_message() {
        let err: CommandError = GameError::NotPlayerTurn.into();
        assert_eq!(err.to_string(), "not player's turn");
    }

    #[test]
    fn from_bot_error_preserves_message() {
        let err: CommandError = BotError::NotBotTurn.into();
        assert_eq!(err.to_string(), "not the bot's turn");
    }

    #[test]
    fn no_active_game_has_readable_string() {
        assert_eq!(CommandError::NoActiveGame.to_string(), "no active game");
    }

    #[test]
    fn bad_input_includes_detail() {
        let err = CommandError::BadInput("malformed card id".to_string());
        assert_eq!(err.to_string(), "invalid input: malformed card id");
    }

    #[test]
    fn from_card_not_found_error_uses_underlying_display() {
        let cid = CardId::from_uuid(Uuid::nil());
        let err: CommandError = GameError::CardNotFound(cid).into();
        // sanity: contains "card not found"
        assert!(err.to_string().starts_with("card not found"));
    }

    #[test]
    fn from_player_not_found_error_uses_underlying_display() {
        let pid = PlayerId::from_uuid(Uuid::nil());
        let err: CommandError = GameError::PlayerNotFound(pid).into();
        assert!(err.to_string().starts_with("player not found"));
    }
}
