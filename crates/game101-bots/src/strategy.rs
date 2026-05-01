use game101_core::{GameCommand, GameEvent, Rules};

use crate::error::BotError;
use crate::memory::BotMemory;
use crate::view::BotPlayerView;

/// A bot that decides its next command from a public view + external memory.
///
/// Strategies are pure decision functions. The trait is `&self` (no interior
/// mutation), and `Send + Sync` so a `Box<dyn BotStrategy>` can be shipped
/// across threads or held by a long-lived service.
///
/// Memory is owned by the caller and threaded explicitly; this keeps each
/// bot a stateless policy and lets higher layers (e.g. the host engine) save,
/// restore, or reset memory independently of strategy lifetime.
pub trait BotStrategy: Send + Sync {
    /// Pick the next command for `view.player_id`.
    ///
    /// Implementations should return `BotError::NotBotTurn` when the bot
    /// isn't the active player (or, in `MustCoverOwnEight`, the eight's
    /// owner). Validation beyond turn ownership is left to the engine — the
    /// strategy guarantees a *legal* play (covering, queen with declared
    /// suit, draw/end-turn ordering) but not a globally optimal one.
    fn choose_command(
        &self,
        view: &BotPlayerView,
        memory: &mut BotMemory,
        rules: &Rules,
    ) -> Result<GameCommand, BotError>;

    /// Update memory in response to an observed engine event.
    ///
    /// The default forwards to [`BotMemory::observe`]. Strategies can
    /// override to add per-tier logic (e.g. extra invariants or richer
    /// signals not captured by the default policy).
    fn observe(
        &self,
        event: &GameEvent,
        view: &BotPlayerView,
        memory: &mut BotMemory,
        _rules: &Rules,
    ) {
        memory.observe(event, view);
    }
}
