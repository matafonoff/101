// Stage 10.5 — Synthetic User Orchestrator, ActivityArea, and Regional Room Discovery

pub mod activity_area;
pub mod presence;
pub mod discovery;
pub mod orchestrator;
pub mod storage;

pub use activity_area::{
    ActivityArea, ActivityAreaId, ActivityAreaGranularity,
    ActivityAreaSchedule, ActivityScheduleSource,
    ActivityAreaStatsBucket, ActivityAreaHoliday,
    default_schedule_for, resolve_activity_area,
};
pub use presence::{PresenceStatus, PresenceSource, UserPresence, PresenceStore};
pub use discovery::{
    RoomDiscoveryConfig, RoomDiscoveryInput, RoomScore,
    rank_rooms_for_user,
};
pub use orchestrator::{
    SyntheticUserOrchestratorConfig, SyntheticUserState,
    RoomWaitingState, SyntheticUserProfile,
    SyntheticUserOrchestrator,
};
pub use storage::{
    ActivityAreaRepository, SyntheticUserProfileRepository,
    OrchestratorError,
};
