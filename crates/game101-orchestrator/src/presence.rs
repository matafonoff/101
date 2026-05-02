// User presence model for synthetic and real users.

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::activity_area::ActivityAreaId;
use crate::storage::OrchestratorError;

// ─────────────────────────────────────────────────────────────────────────────
// Presence types
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresenceStatus {
    Offline,
    Online,
    SearchingRoom,
    InRoom,
    Playing,
    Spectating,
}

impl PresenceStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Offline => "offline",
            Self::Online => "online",
            Self::SearchingRoom => "searching_room",
            Self::InRoom => "in_room",
            Self::Playing => "playing",
            Self::Spectating => "spectating",
        }
    }

    pub fn is_online(&self) -> bool {
        !matches!(self, Self::Offline)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PresenceSource {
    RealSession,
    SyntheticOrchestrator,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UserPresence {
    pub user_id: String,
    pub status: PresenceStatus,
    pub source: PresenceSource,
    pub activity_area_id: Option<ActivityAreaId>,
    pub updated_at: DateTime<Utc>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Presence storage trait
// ─────────────────────────────────────────────────────────────────────────────

/// Abstracts Redis (prod) vs in-memory (standalone/test) presence storage.
///
/// Redis key scheme:
/// - `game101:presence:user:{user_id}`
/// - `game101:presence:activity_area:{activity_area_id}:real_count`
/// - `game101:presence:activity_area:{activity_area_id}:synthetic_count`
#[async_trait]
pub trait PresenceStore: Send + Sync {
    async fn set_presence(
        &self,
        presence: UserPresence,
        ttl_secs: u64,
    ) -> Result<(), OrchestratorError>;

    async fn get_presence(
        &self,
        user_id: &str,
    ) -> Result<Option<UserPresence>, OrchestratorError>;

    async fn remove_presence(&self, user_id: &str) -> Result<(), OrchestratorError>;

    /// Count of online real users in the given ActivityArea.
    async fn real_count(&self, area: &ActivityAreaId) -> Result<u64, OrchestratorError>;

    /// Count of online synthetic users in the given ActivityArea.
    async fn synthetic_count(&self, area: &ActivityAreaId) -> Result<u64, OrchestratorError>;

    async fn increment_real_count(&self, area: &ActivityAreaId) -> Result<(), OrchestratorError>;
    async fn decrement_real_count(&self, area: &ActivityAreaId) -> Result<(), OrchestratorError>;
    async fn increment_synthetic_count(&self, area: &ActivityAreaId) -> Result<(), OrchestratorError>;
    async fn decrement_synthetic_count(&self, area: &ActivityAreaId) -> Result<(), OrchestratorError>;
}

// ─────────────────────────────────────────────────────────────────────────────
// In-memory presence store (standalone / tests)
// ─────────────────────────────────────────────────────────────────────────────

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
pub struct InMemoryPresenceStore {
    users: Mutex<HashMap<String, UserPresence>>,
    real_counts: Mutex<HashMap<String, u64>>,
    synthetic_counts: Mutex<HashMap<String, u64>>,
}

#[async_trait]
impl PresenceStore for InMemoryPresenceStore {
    async fn set_presence(
        &self,
        presence: UserPresence,
        _ttl_secs: u64,
    ) -> Result<(), OrchestratorError> {
        self.users.lock().unwrap().insert(presence.user_id.clone(), presence);
        Ok(())
    }

    async fn get_presence(&self, user_id: &str) -> Result<Option<UserPresence>, OrchestratorError> {
        Ok(self.users.lock().unwrap().get(user_id).cloned())
    }

    async fn remove_presence(&self, user_id: &str) -> Result<(), OrchestratorError> {
        self.users.lock().unwrap().remove(user_id);
        Ok(())
    }

    async fn real_count(&self, area: &ActivityAreaId) -> Result<u64, OrchestratorError> {
        Ok(*self.real_counts.lock().unwrap().get(&area.0).unwrap_or(&0))
    }

    async fn synthetic_count(&self, area: &ActivityAreaId) -> Result<u64, OrchestratorError> {
        Ok(*self.synthetic_counts.lock().unwrap().get(&area.0).unwrap_or(&0))
    }

    async fn increment_real_count(&self, area: &ActivityAreaId) -> Result<(), OrchestratorError> {
        *self.real_counts.lock().unwrap().entry(area.0.clone()).or_default() += 1;
        Ok(())
    }

    async fn decrement_real_count(&self, area: &ActivityAreaId) -> Result<(), OrchestratorError> {
        let mut m = self.real_counts.lock().unwrap();
        let v = m.entry(area.0.clone()).or_default();
        *v = v.saturating_sub(1);
        Ok(())
    }

    async fn increment_synthetic_count(&self, area: &ActivityAreaId) -> Result<(), OrchestratorError> {
        *self.synthetic_counts.lock().unwrap().entry(area.0.clone()).or_default() += 1;
        Ok(())
    }

    async fn decrement_synthetic_count(&self, area: &ActivityAreaId) -> Result<(), OrchestratorError> {
        let mut m = self.synthetic_counts.lock().unwrap();
        let v = m.entry(area.0.clone()).or_default();
        *v = v.saturating_sub(1);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn area(id: &str) -> ActivityAreaId {
        ActivityAreaId(id.to_owned())
    }

    fn make_presence(user_id: &str, status: PresenceStatus) -> UserPresence {
        UserPresence {
            user_id: user_id.to_owned(),
            status,
            source: PresenceSource::SyntheticOrchestrator,
            activity_area_id: Some(area("area-1")),
            updated_at: Utc::now(),
        }
    }

    #[tokio::test]
    async fn set_and_get_presence() {
        let store = Arc::new(InMemoryPresenceStore::default());
        let p = make_presence("user-1", PresenceStatus::Online);
        store.set_presence(p.clone(), 60).await.unwrap();
        let fetched = store.get_presence("user-1").await.unwrap();
        assert!(fetched.is_some());
        assert_eq!(fetched.unwrap().status, PresenceStatus::Online);
    }

    #[tokio::test]
    async fn remove_presence_clears_entry() {
        let store = Arc::new(InMemoryPresenceStore::default());
        store.set_presence(make_presence("user-2", PresenceStatus::Playing), 60).await.unwrap();
        store.remove_presence("user-2").await.unwrap();
        assert!(store.get_presence("user-2").await.unwrap().is_none());
    }

    #[tokio::test]
    async fn real_count_increments_and_decrements() {
        let store = Arc::new(InMemoryPresenceStore::default());
        let a = area("area-x");
        assert_eq!(store.real_count(&a).await.unwrap(), 0);
        store.increment_real_count(&a).await.unwrap();
        store.increment_real_count(&a).await.unwrap();
        assert_eq!(store.real_count(&a).await.unwrap(), 2);
        store.decrement_real_count(&a).await.unwrap();
        assert_eq!(store.real_count(&a).await.unwrap(), 1);
    }

    #[tokio::test]
    async fn synthetic_count_saturating_sub() {
        let store = Arc::new(InMemoryPresenceStore::default());
        let a = area("area-y");
        store.decrement_synthetic_count(&a).await.unwrap(); // should not underflow
        assert_eq!(store.synthetic_count(&a).await.unwrap(), 0);
    }

    #[test]
    fn presence_status_is_online() {
        assert!(PresenceStatus::Online.is_online());
        assert!(PresenceStatus::Playing.is_online());
        assert!(!PresenceStatus::Offline.is_online());
    }
}
