use thiserror::Error;

/// Errors a bot strategy can return when asked to choose a command.
///
/// Strategies are pure functions of the public view; they never panic. Any
/// inconsistency in the view or attempt to act outside of the bot's turn is
/// surfaced as one of these variants.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum BotError {
    #[error("not the bot's turn")]
    NotBotTurn,
    #[error("invalid view: {0}")]
    InvalidView(&'static str),
}
