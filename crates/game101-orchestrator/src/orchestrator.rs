// Synthetic User Orchestrator: state machine, config, tick logic.

use chrono::{DateTime, Utc};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing::{debug, info, warn};

use crate::activity_area::{ActivityAreaId, ActivityAreaSchedule};
use crate::presence::{InMemoryPresenceStore, PresenceSource, PresenceStatus, PresenceStore, UserPresence};
use crate::storage::{InMemoryLeaseStore, LeaseResult, OrchestratorError, OrchestratorLeaseStore, SyntheticUserProfileRepository};

// ─────────────────────────────────────────────────────────────────────────────
// Configuration
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyntheticUserOrchestratorConfig {
    pub enabled: bool,
    pub instance_id: String,

    pub tick_interval_seconds: u64,

    /// Fraction of regional synthetic users to keep online by schedule.
    pub scheduled_presence_ratio: f32,         // default 0.10
    /// Minimum synthetic/real ratio online simultaneously.
    pub real_to_synthetic_min_ratio: f32,       // default 1.5

    pub min_scheduled_presence_per_activity_area: usize,
    pub max_scheduled_presence_per_activity_area: usize,

    pub min_synthetic_online: usize,
    pub max_synthetic_online: usize,
    pub max_synthetic_online_per_activity_area: usize,

    pub max_users_claimed_per_instance: usize,
    pub user_lease_ttl_seconds: u64,

    /// ±jitter for activity window start/end (minutes).
    pub activity_window_jitter_minutes: i64,    // default 30

    pub room_join_delay_min_seconds: u64,       // default 15
    pub room_join_delay_max_seconds: u64,       // default 45
    /// Multiplier applied to join delay for synthetic-only rooms.
    pub synthetic_only_room_delay_multiplier: f32,  // default 3.0

    pub empty_synthetic_room_leave_min_seconds: u64,  // default 30
    pub empty_synthetic_room_leave_max_seconds: u64,  // default 60

    pub synthetic_leave_after_game_min_seconds: u64,  // default 5
    pub synthetic_leave_after_game_max_seconds: u64,  // default 10

    pub max_new_users_online_per_tick: usize,
    pub max_users_offline_per_tick: usize,

    pub allow_synthetic_room_creation: bool,
    pub max_synthetic_owned_waiting_rooms_per_activity_area: usize,

    pub allow_mid_game_join: bool,
    pub max_score_for_mid_game_join: i32,       // default 75
}

impl Default for SyntheticUserOrchestratorConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            instance_id: "orchestrator-1".into(),
            tick_interval_seconds: 10,
            scheduled_presence_ratio: 0.10,
            real_to_synthetic_min_ratio: 1.5,
            min_scheduled_presence_per_activity_area: 1,
            max_scheduled_presence_per_activity_area: 20,
            min_synthetic_online: 0,
            max_synthetic_online: 500,
            max_synthetic_online_per_activity_area: 50,
            max_users_claimed_per_instance: 100,
            user_lease_ttl_seconds: 45,
            activity_window_jitter_minutes: 30,
            room_join_delay_min_seconds: 15,
            room_join_delay_max_seconds: 45,
            synthetic_only_room_delay_multiplier: 3.0,
            empty_synthetic_room_leave_min_seconds: 30,
            empty_synthetic_room_leave_max_seconds: 60,
            synthetic_leave_after_game_min_seconds: 5,
            synthetic_leave_after_game_max_seconds: 10,
            max_new_users_online_per_tick: 10,
            max_users_offline_per_tick: 10,
            allow_synthetic_room_creation: true,
            max_synthetic_owned_waiting_rooms_per_activity_area: 3,
            allow_mid_game_join: true,
            max_score_for_mid_game_join: 75,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Synthetic user state machine
// ─────────────────────────────────────────────────────────────────────────────

/// State machine for a single synthetic user controlled by this orchestrator.
///
/// Transitions must be explicit — do not issue room/game actions from ambiguous states.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyntheticUserState {
    Offline,
    GoingOnline,
    OnlineIdle,
    SearchingRoom,
    CreatingRoom,
    JoiningRoom { room_id: String },
    WaitingInRoom { room_id: String },
    Playing { room_id: String },
    Spectating { room_id: String },
    LeavingRoom { room_id: String },
    GoingOffline,
}

impl SyntheticUserState {
    pub fn is_offline(&self) -> bool { matches!(self, Self::Offline) }
    pub fn is_online(&self) -> bool { !self.is_offline() }

    pub fn current_room_id(&self) -> Option<&str> {
        match self {
            Self::JoiningRoom { room_id }
            | Self::WaitingInRoom { room_id }
            | Self::Playing { room_id }
            | Self::Spectating { room_id }
            | Self::LeavingRoom { room_id } => Some(room_id),
            _ => None,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Synthetic user profile
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SyntheticUserProfile {
    pub user_id: String,
    pub activity_area_id: ActivityAreaId,
    pub activity_profile: String,
    pub bot_personality: String,
    pub skill_level: String,
    pub preferred_play_windows: Vec<(u8, u8)>, // (weekday_index, local_hour)
    pub shard_key: String,
    pub is_enabled: bool,
}

// ─────────────────────────────────────────────────────────────────────────────
// Room waiting state (for synthetic join timing)
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomWaitingState {
    pub room_id: String,
    pub waiting_since: DateTime<Utc>,
    pub last_human_joined_at: Option<DateTime<Utc>>,
    pub last_synthetic_joined_at: Option<DateTime<Utc>>,
    pub next_synthetic_join_not_before: DateTime<Utc>,
    /// True if no real (non-synthetic) user has ever joined.
    pub is_synthetic_only: bool,
}

impl RoomWaitingState {
    /// Compute the next join delay based on whether the room is synthetic-only.
    pub fn next_join_delay_secs(
        &self,
        cfg: &SyntheticUserOrchestratorConfig,
        rng: &mut dyn rand::RngCore,
    ) -> u64 {
        let range = cfg.room_join_delay_max_seconds - cfg.room_join_delay_min_seconds;
        let base: u64 = cfg.room_join_delay_min_seconds
            + (rng.next_u64() % range.max(1));
        if self.is_synthetic_only {
            (base as f32 * cfg.synthetic_only_room_delay_multiplier) as u64
        } else {
            base
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Target calculation
// ─────────────────────────────────────────────────────────────────────────────

/// Inputs for computing how many synthetic users should be online for an area.
#[derive(Clone, Debug)]
pub struct SyntheticTargetInputs {
    pub active_real_users: u64,
    /// Weight from the current hour of the week (0.0–1.0).
    pub schedule_weight: f32,
    /// Total synthetic users registered for this area.
    pub total_synthetic_users: u64,
    /// Number of underfilled public rooms waiting for players.
    pub underfilled_waiting_rooms: u64,
}

/// Compute the target number of online synthetic users for one ActivityArea.
///
/// `target = max(base_target, presence_target, room_pressure_target)`
pub fn compute_synthetic_target(
    inputs: &SyntheticTargetInputs,
    cfg: &SyntheticUserOrchestratorConfig,
) -> usize {
    // Base: at least 1.5× active real users.
    let base_target = ((inputs.active_real_users as f32) * cfg.real_to_synthetic_min_ratio).ceil() as usize;

    // Scheduled presence pool: 10% of regional synthetic users per schedule weight.
    let raw_presence = (inputs.total_synthetic_users as f32 * cfg.scheduled_presence_ratio * inputs.schedule_weight).ceil() as usize;
    let presence_target = raw_presence
        .max(cfg.min_scheduled_presence_per_activity_area)
        .min(cfg.max_scheduled_presence_per_activity_area);

    // Room pressure: each underfilled waiting room demands one extra synthetic user.
    let room_pressure_target = base_target + inputs.underfilled_waiting_rooms as usize;

    let target = base_target.max(presence_target).max(room_pressure_target);
    target.min(cfg.max_synthetic_online_per_activity_area)
}

// ─────────────────────────────────────────────────────────────────────────────
// Orchestrator
// ─────────────────────────────────────────────────────────────────────────────

/// The synthetic user orchestrator manages a pool of synthetic users for one
/// instance. In distributed deployments multiple instances share the Redis
/// lease store; in standalone mode an in-memory store is used.
pub struct SyntheticUserOrchestrator {
    pub config: SyntheticUserOrchestratorConfig,
    presence: Arc<dyn PresenceStore>,
    leases: Arc<dyn OrchestratorLeaseStore>,
    profiles: Arc<dyn SyntheticUserProfileRepository>,
}

impl SyntheticUserOrchestrator {
    pub fn new(
        config: SyntheticUserOrchestratorConfig,
        presence: Arc<dyn PresenceStore>,
        leases: Arc<dyn OrchestratorLeaseStore>,
        profiles: Arc<dyn SyntheticUserProfileRepository>,
    ) -> Self {
        Self { config, presence, leases, profiles }
    }

    /// Build an in-memory orchestrator suitable for standalone or testing use.
    pub fn standalone(profiles: Arc<dyn SyntheticUserProfileRepository>) -> Self {
        Self::new(
            SyntheticUserOrchestratorConfig::default(),
            Arc::new(InMemoryPresenceStore::default()),
            Arc::new(InMemoryLeaseStore::default()),
            profiles,
        )
    }

    /// Bring one synthetic user online (mark presence, claim lease).
    pub async fn bring_online(
        &self,
        profile: &SyntheticUserProfile,
    ) -> Result<(), OrchestratorError> {
        let result = self.leases
            .try_claim_user(&profile.user_id, &self.config.instance_id, self.config.user_lease_ttl_seconds)
            .await?;

        match result {
            LeaseResult::Claimed => {
                let presence = UserPresence {
                    user_id: profile.user_id.clone(),
                    status: PresenceStatus::Online,
                    source: PresenceSource::SyntheticOrchestrator,
                    activity_area_id: Some(profile.activity_area_id.clone()),
                    updated_at: Utc::now(),
                };
                self.presence.set_presence(presence, self.config.user_lease_ttl_seconds + 10).await?;
                self.presence.increment_synthetic_count(&profile.activity_area_id).await?;
                info!(user_id = %profile.user_id, "synthetic user brought online");
                Ok(())
            }
            LeaseResult::AlreadyClaimed { owner } => {
                debug!(user_id = %profile.user_id, %owner, "synthetic user already claimed by another instance");
                Ok(())
            }
        }
    }

    /// Take one synthetic user offline (remove presence, release lease).
    pub async fn take_offline(&self, user_id: &str, area: &ActivityAreaId) -> Result<(), OrchestratorError> {
        self.presence.remove_presence(user_id).await?;
        self.presence.decrement_synthetic_count(area).await?;
        self.leases.release_user_claim(user_id, &self.config.instance_id).await?;
        info!(user_id, "synthetic user taken offline");
        Ok(())
    }

    /// Update presence status for a synthetic user the orchestrator owns.
    pub async fn update_status(
        &self,
        user_id: &str,
        area: &ActivityAreaId,
        status: PresenceStatus,
    ) -> Result<(), OrchestratorError> {
        let presence = UserPresence {
            user_id: user_id.to_owned(),
            status,
            source: PresenceSource::SyntheticOrchestrator,
            activity_area_id: Some(area.clone()),
            updated_at: Utc::now(),
        };
        self.presence.set_presence(presence, self.config.user_lease_ttl_seconds + 10).await
    }

    /// Return how many synthetic users this instance currently owns.
    pub async fn claimed_count(&self) -> Result<usize, OrchestratorError> {
        Ok(self.leases.list_claimed(&self.config.instance_id).await?.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    // Minimal in-memory profile repository for tests.
    #[derive(Default)]
    struct TestProfileRepo {
        profiles: Mutex<Vec<SyntheticUserProfile>>,
    }

    #[async_trait::async_trait]
    impl SyntheticUserProfileRepository for TestProfileRepo {
        async fn get_profile(&self, user_id: &str) -> Result<Option<SyntheticUserProfile>, OrchestratorError> {
            Ok(self.profiles.lock().unwrap().iter().find(|p| p.user_id == user_id).cloned())
        }
        async fn list_enabled_by_shard(&self, shard_key: &str) -> Result<Vec<SyntheticUserProfile>, OrchestratorError> {
            Ok(self.profiles.lock().unwrap().iter().filter(|p| p.is_enabled && p.shard_key == shard_key).cloned().collect())
        }
        async fn list_enabled(&self) -> Result<Vec<SyntheticUserProfile>, OrchestratorError> {
            Ok(self.profiles.lock().unwrap().iter().filter(|p| p.is_enabled).cloned().collect())
        }
        async fn save_profile(&self, profile: SyntheticUserProfile) -> Result<(), OrchestratorError> {
            self.profiles.lock().unwrap().push(profile);
            Ok(())
        }
    }

    fn area(id: &str) -> ActivityAreaId { ActivityAreaId(id.to_owned()) }

    fn profile(user_id: &str) -> SyntheticUserProfile {
        SyntheticUserProfile {
            user_id: user_id.to_owned(),
            activity_area_id: area("NVS"),
            activity_profile: "casual".into(),
            bot_personality: "friendly".into(),
            skill_level: "intermediate".into(),
            preferred_play_windows: vec![],
            shard_key: "shard-1".into(),
            is_enabled: true,
        }
    }

    fn make_orchestrator() -> SyntheticUserOrchestrator {
        let profiles: Arc<dyn SyntheticUserProfileRepository> = Arc::new(TestProfileRepo::default());
        SyntheticUserOrchestrator::standalone(profiles)
    }

    // ── State machine ─────────────────────────────────────────────────────────

    #[test]
    fn offline_state_is_not_online() {
        assert!(SyntheticUserState::Offline.is_offline());
        assert!(!SyntheticUserState::Offline.is_online());
    }

    #[test]
    fn in_room_state_reports_room_id() {
        let s = SyntheticUserState::Playing { room_id: "r-1".into() };
        assert_eq!(s.current_room_id(), Some("r-1"));
    }

    #[test]
    fn idle_state_has_no_room() {
        assert_eq!(SyntheticUserState::OnlineIdle.current_room_id(), None);
    }

    // ── Target calculation ────────────────────────────────────────────────────

    #[test]
    fn target_is_at_least_1_5x_real_users() {
        let cfg = SyntheticUserOrchestratorConfig::default();
        let inputs = SyntheticTargetInputs {
            active_real_users: 10,
            schedule_weight: 0.5,
            total_synthetic_users: 50,
            underfilled_waiting_rooms: 0,
        };
        let target = compute_synthetic_target(&inputs, &cfg);
        assert!(target >= 15, "expected >= 15, got {target}");
    }

    #[test]
    fn scheduled_presence_uses_10_percent_ratio() {
        let cfg = SyntheticUserOrchestratorConfig::default();
        let inputs = SyntheticTargetInputs {
            active_real_users: 0,
            schedule_weight: 1.0,
            total_synthetic_users: 100,
            underfilled_waiting_rooms: 0,
        };
        let target = compute_synthetic_target(&inputs, &cfg);
        // 10% of 100 = 10, base = 0, room_pressure = 0 → 10
        assert!(target >= 10, "expected at least 10 from presence pool");
    }

    #[test]
    fn room_pressure_increases_target_above_base() {
        let cfg = SyntheticUserOrchestratorConfig::default();
        let base_inputs = SyntheticTargetInputs {
            active_real_users: 4,
            schedule_weight: 0.3,
            total_synthetic_users: 10,
            underfilled_waiting_rooms: 0,
        };
        let pressure_inputs = SyntheticTargetInputs {
            underfilled_waiting_rooms: 5,
            ..base_inputs.clone()
        };
        let base_target = compute_synthetic_target(&base_inputs, &cfg);
        let pressure_target = compute_synthetic_target(&pressure_inputs, &cfg);
        assert!(pressure_target > base_target, "room pressure must raise target");
    }

    #[test]
    fn target_respects_max_per_area() {
        let mut cfg = SyntheticUserOrchestratorConfig::default();
        cfg.max_synthetic_online_per_activity_area = 5;
        let inputs = SyntheticTargetInputs {
            active_real_users: 1000,
            schedule_weight: 1.0,
            total_synthetic_users: 5000,
            underfilled_waiting_rooms: 100,
        };
        let target = compute_synthetic_target(&inputs, &cfg);
        assert_eq!(target, 5, "must not exceed per-area max");
    }

    // ── Orchestrator ──────────────────────────────────────────────────────────

    #[tokio::test]
    async fn bring_online_sets_presence() {
        let orch = make_orchestrator();
        let p = profile("user-a");
        orch.bring_online(&p).await.unwrap();
        let presence = orch.presence.get_presence("user-a").await.unwrap();
        assert!(presence.is_some());
        assert_eq!(presence.unwrap().status, PresenceStatus::Online);
    }

    #[tokio::test]
    async fn take_offline_removes_presence() {
        let orch = make_orchestrator();
        let p = profile("user-b");
        orch.bring_online(&p).await.unwrap();
        orch.take_offline("user-b", &area("NVS")).await.unwrap();
        let presence = orch.presence.get_presence("user-b").await.unwrap();
        assert!(presence.is_none());
    }

    #[tokio::test]
    async fn claimed_count_tracks_online_users() {
        let orch = make_orchestrator();
        assert_eq!(orch.claimed_count().await.unwrap(), 0);
        orch.bring_online(&profile("u1")).await.unwrap();
        orch.bring_online(&profile("u2")).await.unwrap();
        assert_eq!(orch.claimed_count().await.unwrap(), 2);
    }

    #[tokio::test]
    async fn standalone_in_memory_mode_works() {
        let orch = make_orchestrator();
        let p = profile("standalone-user");
        orch.bring_online(&p).await.unwrap();
        assert_eq!(orch.claimed_count().await.unwrap(), 1);
    }

    // ── RoomWaitingState delay ─────────────────────────────────────────────────

    #[test]
    fn synthetic_only_room_uses_3x_delay() {
        use rand::SeedableRng;
        let cfg = SyntheticUserOrchestratorConfig::default();
        let state = RoomWaitingState {
            room_id: "r".into(),
            waiting_since: Utc::now(),
            last_human_joined_at: None,
            last_synthetic_joined_at: None,
            next_synthetic_join_not_before: Utc::now(),
            is_synthetic_only: true,
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(0);
        let delay = state.next_join_delay_secs(&cfg, &mut rng);
        // Minimum delay for synthetic-only: 15 * 3 = 45
        assert!(delay >= 45, "synthetic-only delay must be >= 45s, got {delay}");
    }

    #[test]
    fn real_room_uses_normal_delay() {
        use rand::SeedableRng;
        let cfg = SyntheticUserOrchestratorConfig::default();
        let state = RoomWaitingState {
            room_id: "r".into(),
            waiting_since: Utc::now(),
            last_human_joined_at: Some(Utc::now()),
            last_synthetic_joined_at: None,
            next_synthetic_join_not_before: Utc::now(),
            is_synthetic_only: false,
        };
        let mut rng = rand::rngs::StdRng::seed_from_u64(42);
        let delay = state.next_join_delay_secs(&cfg, &mut rng);
        assert!(delay >= 15 && delay <= 45, "normal delay must be 15–45s, got {delay}");
    }
}
