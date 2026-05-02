use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum RepositoryError {
    #[error("database error: {0}")]
    Database(String),
    #[error("record not found")]
    NotFound,
    #[error("constraint violation: {0}")]
    Conflict(String),
    #[error("internal error: {0}")]
    Internal(String),
}

// ── Shared newtype wrappers ────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct UserId(pub String);

impl From<&str> for UserId {
    fn from(s: &str) -> Self { Self(s.to_owned()) }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RoomId(pub String);

impl From<&str> for RoomId {
    fn from(s: &str) -> Self { Self(s.to_owned()) }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct MatchId(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActivityAreaId(pub String);

// ── DeviceKeyStatus + DeviceKeyRecord (used by security.rs) ───────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeviceKeyStatus {
    Active,
    Rotating,
    Rotated,
    Revoked,
}

impl DeviceKeyStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Rotating => "rotating",
            Self::Rotated => "rotated",
            Self::Revoked => "revoked",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DeviceKeyRecord {
    pub id: String,
    pub user_id: String,
    pub key_id: String,
    pub public_key: Vec<u8>,
    pub algorithm: String,
    pub status: DeviceKeyStatus,
}

pub struct NewDeviceKey {
    pub id: String,
    pub user_id: String,
    pub key_id: String,
    pub public_key: Vec<u8>,
    pub algorithm: String,
}

#[async_trait]
pub trait DeviceKeyRepository: Send + Sync {
    async fn create_device_key(&self, key: NewDeviceKey) -> Result<DeviceKeyRecord, RepositoryError>;
    async fn get_by_key_id(&self, key_id: &str) -> Result<Option<DeviceKeyRecord>, RepositoryError>;
    async fn list_active_by_user(&self, user_id: UserId) -> Result<Vec<DeviceKeyRecord>, RepositoryError>;
    async fn mark_last_used(&self, key_id: &str) -> Result<(), RepositoryError>;
    async fn update_status(&self, key_id: &str, status: DeviceKeyStatus) -> Result<(), RepositoryError>;
}

// ── User ───────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct UserRecord {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub avatar_item_id: Option<String>,
    pub timezone: String,
    pub is_bot: bool,
    pub country_code: Option<String>,
    pub region_code: Option<String>,
    pub city_code: Option<String>,
    pub activity_area_id: Option<String>,
    pub locale: Option<String>,
}

pub struct NewGuestUser {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub device_id: String,
    pub country_code: Option<String>,
    pub region_code: Option<String>,
    pub city_code: Option<String>,
    pub timezone: Option<String>,
    pub locale: Option<String>,
}

pub struct NewBotUser {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub difficulty: String,
    /// Arbitrary per-bot settings serialised as JSON (AI agent config, chat personality, …).
    /// Pass `serde_json::Value::Object(Default::default())` when none is needed.
    pub metadata: serde_json::Value,
}

pub struct UpdateProfile {
    pub display_name: Option<String>,
    pub avatar_item_id: Option<String>,
    pub timezone: Option<String>,
}

#[async_trait]
pub trait UserRepository: Send + Sync {
    async fn create_guest_user(&self, input: NewGuestUser) -> Result<UserRecord, RepositoryError>;
    async fn create_bot_user(&self, input: NewBotUser) -> Result<UserRecord, RepositoryError>;
    async fn get_by_id(&self, user_id: &UserId) -> Result<Option<UserRecord>, RepositoryError>;
    async fn get_by_auth_identity(&self, provider: &str, subject: &str) -> Result<Option<UserRecord>, RepositoryError>;
    async fn search(&self, query: &str, limit: i64) -> Result<Vec<UserRecord>, RepositoryError>;
    async fn update_profile(&self, user_id: &UserId, update: UpdateProfile) -> Result<UserRecord, RepositoryError>;
    async fn touch_last_login(&self, user_id: &UserId) -> Result<(), RepositoryError>;
}

// ── Friendship ─────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FriendshipStatus {
    Pending,
    Accepted,
    Rejected,
    Cancelled,
}

impl FriendshipStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Clone, Debug)]
pub struct FriendshipRecord {
    pub id: String,
    pub requester_id: String,
    pub addressee_id: String,
    pub status: FriendshipStatus,
}

#[async_trait]
pub trait FriendRepository: Send + Sync {
    async fn send_request(&self, requester: &UserId, addressee: &UserId) -> Result<FriendshipRecord, RepositoryError>;
    async fn respond_request(&self, friendship_id: &str, status: FriendshipStatus) -> Result<FriendshipRecord, RepositoryError>;
    async fn list_friends(&self, user_id: &UserId) -> Result<Vec<UserRecord>, RepositoryError>;
    async fn list_incoming_requests(&self, user_id: &UserId) -> Result<Vec<FriendshipRecord>, RepositoryError>;
    async fn list_outgoing_requests(&self, user_id: &UserId) -> Result<Vec<FriendshipRecord>, RepositoryError>;
    /// Find an existing request between two users (in either direction).
    async fn find_request_between(&self, a: &UserId, b: &UserId) -> Result<Option<FriendshipRecord>, RepositoryError>;
}

// ── Room ───────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomVisibility { Public, Private }

impl RoomVisibility {
    pub fn as_str(&self) -> &'static str {
        match self { Self::Public => "public", Self::Private => "private" }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RoomStatus { Waiting, Playing, Finished, Closed }

impl RoomStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Waiting => "waiting",
            Self::Playing => "playing",
            Self::Finished => "finished",
            Self::Closed => "closed",
        }
    }
}

#[derive(Clone, Debug)]
pub struct RoomRecord {
    pub id: String,
    pub owner_user_id: String,
    pub title: String,
    pub visibility: RoomVisibility,
    pub max_players: i32,
    pub has_password: bool,
    pub status: RoomStatus,
    pub allow_spectators: bool,
    pub allow_mid_game_join: bool,
    pub activity_area_id: Option<String>,
    pub country_code: Option<String>,
    pub region_code: Option<String>,
    pub city_code: Option<String>,
    pub timezone: Option<String>,
}

pub struct NewRoom {
    pub id: String,
    pub owner_user_id: String,
    pub title: String,
    pub visibility: RoomVisibility,
    pub max_players: i32,
    pub password_hash: Option<String>,
    pub allow_spectators: bool,
    pub allow_mid_game_join: bool,
    pub activity_area_id: Option<String>,
    pub country_code: Option<String>,
    pub region_code: Option<String>,
    pub city_code: Option<String>,
    pub timezone: Option<String>,
}

pub struct RoomInviteRecord {
    pub id: String,
    pub room_id: String,
    pub token_hash: String,
}

#[async_trait]
pub trait RoomRepository: Send + Sync {
    async fn create_room(&self, input: NewRoom) -> Result<RoomRecord, RepositoryError>;
    async fn get_room(&self, room_id: &RoomId) -> Result<Option<RoomRecord>, RepositoryError>;
    async fn list_public_rooms(&self, limit: i64, offset: i64) -> Result<Vec<RoomRecord>, RepositoryError>;
    async fn update_room_status(&self, room_id: &RoomId, status: RoomStatus) -> Result<(), RepositoryError>;
    async fn create_invite(&self, room_id: &RoomId, token_hash: &str) -> Result<RoomInviteRecord, RepositoryError>;
    async fn find_invite_by_hash(&self, token_hash: &str) -> Result<Option<RoomInviteRecord>, RepositoryError>;
}

// ── Match ──────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct MatchRecord {
    pub id: String,
    pub room_id: String,
    pub status: String,
}

pub struct NewMatch {
    pub id: String,
    pub room_id: String,
}

pub struct MatchPlayerResult {
    pub user_id: String,
    pub seat_index: i32,
    pub is_bot: bool,
    pub final_place: Option<i32>,
    pub final_score: Option<i32>,
}

#[async_trait]
pub trait MatchRepository: Send + Sync {
    async fn create_match(&self, input: NewMatch) -> Result<MatchRecord, RepositoryError>;
    async fn finish_match(&self, match_id: &MatchId) -> Result<(), RepositoryError>;
    async fn save_match_players(&self, match_id: &MatchId, players: Vec<MatchPlayerResult>) -> Result<(), RepositoryError>;
}

// ── Statistics ─────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct StatsDelta {
    pub user_id: String,
    pub games_played: i64,
    pub games_won: i64,
    pub rounds_played: i64,
    pub score_delta: i64,
}

#[async_trait]
pub trait StatisticsRepository: Send + Sync {
    async fn apply_match_result(&self, deltas: Vec<StatsDelta>) -> Result<(), RepositoryError>;
}
