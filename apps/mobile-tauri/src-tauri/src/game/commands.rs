use std::sync::{Arc, Mutex};

use tauri::State;

use super::dto::{CreateLocalGameRequest, LocalGameViewDto};
use super::error::CommandError;
use super::runtime::{parse_card_id, parse_optional_suit, LocalGameRuntime};

/// Tauri-managed runtime handle. Wrap once in `lib.rs` via `manage()`.
pub type SharedRuntime = Arc<Mutex<LocalGameRuntime>>;

fn lock(runtime: &SharedRuntime) -> Result<std::sync::MutexGuard<'_, LocalGameRuntime>, String> {
    runtime.lock().map_err(|_| {
        let msg = CommandError::BadInput("runtime mutex poisoned".to_string()).to_string();
        log::error!("runtime lock failed: {msg}");
        msg
    })
}

fn snapshot(runtime: &LocalGameRuntime) -> Result<LocalGameViewDto, String> {
    runtime.to_view_dto().map_err(|e| {
        let msg = e.to_string();
        log::warn!("snapshot failed: {msg}");
        msg
    })
}

fn report(scope: &'static str, err: CommandError) -> String {
    let msg = err.to_string();
    log::warn!("{scope} failed: {msg}");
    msg
}

#[tauri::command]
pub fn create_local_game(
    runtime: State<'_, SharedRuntime>,
    request: CreateLocalGameRequest,
) -> Result<LocalGameViewDto, String> {
    log::info!(
        "create_local_game: bots={} stake_tier={:?} explicit_difficulties={}",
        request.bot_count,
        request.stake_tier,
        request.bot_difficulties.is_some(),
    );
    let mut rt = lock(&runtime)?;
    rt.create(request).map_err(|e| report("create_local_game", e))?;
    snapshot(&rt)
}

#[tauri::command]
pub fn play_card(
    runtime: State<'_, SharedRuntime>,
    card_id: String,
    declared_suit: Option<String>,
) -> Result<LocalGameViewDto, String> {
    log::info!(
        "play_card: card_id={} declared_suit={:?}",
        card_id,
        declared_suit,
    );
    let mut rt = lock(&runtime)?;
    let cid = parse_card_id(&card_id).map_err(|e| report("play_card.parse_card_id", e))?;
    let suit = parse_optional_suit(declared_suit.as_deref())
        .map_err(|e| report("play_card.parse_declared_suit", e))?;
    rt.play_card(cid, suit).map_err(|e| report("play_card", e))?;
    snapshot(&rt)
}

#[tauri::command]
pub fn draw_card(runtime: State<'_, SharedRuntime>) -> Result<LocalGameViewDto, String> {
    log::info!("draw_card");
    let mut rt = lock(&runtime)?;
    rt.draw_card().map_err(|e| report("draw_card", e))?;
    snapshot(&rt)
}

#[tauri::command]
pub fn end_turn(runtime: State<'_, SharedRuntime>) -> Result<LocalGameViewDto, String> {
    log::info!("end_turn");
    let mut rt = lock(&runtime)?;
    rt.end_turn().map_err(|e| report("end_turn", e))?;
    snapshot(&rt)
}

#[tauri::command]
pub fn start_next_round(runtime: State<'_, SharedRuntime>) -> Result<LocalGameViewDto, String> {
    log::info!("start_next_round");
    let mut rt = lock(&runtime)?;
    rt.start_next_round().map_err(|e| report("start_next_round", e))?;
    snapshot(&rt)
}
