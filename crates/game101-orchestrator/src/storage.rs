// Repository traits and error type for the orchestrator.

use async_trait::async_trait;
use thiserror::Error;

use crate::activity_area::{ActivityArea, ActivityAreaId, ActivityAreaSchedule, ActivityAreaStatsBucket};

#[derive(Debug, Error)]
pub enum OrchestratorError {
    #[error("storage error: {0}")]
    Storage(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("lease conflict: {0}")]
    LeaseConflict(String),
    #[error("internal error: {0}")]
    Internal(String),
}

// ─────────────────────────────────────────────────────────────────────────────
// ActivityArea repository
// ─────────────────────────────────────────────────────────────────────────────

#[async_trait]
pub trait ActivityAreaRepository: Send + Sync {
    async fn get_area(&self, id: &ActivityAreaId) -> Result<Option<ActivityArea>, OrchestratorError>;

    async fn find_area(
        &self,
        country_code: &str,
        region_code: Option<&str>,
        city_code: Option<&str>,
        timezone: &str,
    ) -> Result<Option<ActivityArea>, OrchestratorError>;

    async fn list_all(&self) -> Result<Vec<ActivityArea>, OrchestratorError>;

    async fn neighbor_ids(&self, area_id: &ActivityAreaId) -> Result<Vec<ActivityAreaId>, OrchestratorError>;

    async fn get_active_schedule(
        &self,
        area_id: &ActivityAreaId,
    ) -> Result<Option<ActivityAreaSchedule>, OrchestratorError>;

    async fn save_schedule(
        &self,
        schedule: ActivityAreaSchedule,
    ) -> Result<(), OrchestratorError>;

    async fn upsert_stats_bucket(
        &self,
        bucket: ActivityAreaStatsBucket,
    ) -> Result<(), OrchestratorError>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Synthetic user profile repository
// ─────────────────────────────────────────────────────────────────────────────

use crate::orchestrator::SyntheticUserProfile;

#[async_trait]
pub trait SyntheticUserProfileRepository: Send + Sync {
    async fn get_profile(
        &self,
        user_id: &str,
    ) -> Result<Option<SyntheticUserProfile>, OrchestratorError>;

    async fn list_enabled_by_shard(
        &self,
        shard_key: &str,
    ) -> Result<Vec<SyntheticUserProfile>, OrchestratorError>;

    async fn list_enabled(&self) -> Result<Vec<SyntheticUserProfile>, OrchestratorError>;

    async fn save_profile(&self, profile: SyntheticUserProfile) -> Result<(), OrchestratorError>;
}

// ─────────────────────────────────────────────────────────────────────────────
// Orchestrator lease store
// ─────────────────────────────────────────────────────────────────────────────

/// Result of attempting to claim ownership of a synthetic user.
#[derive(Debug, PartialEq, Eq)]
pub enum LeaseResult {
    Claimed,
    AlreadyClaimed { owner: String },
}

#[async_trait]
pub trait OrchestratorLeaseStore: Send + Sync {
    /// Try to claim a synthetic user for this orchestrator instance.
    async fn try_claim_user(
        &self,
        user_id: &str,
        instance_id: &str,
        ttl_secs: u64,
    ) -> Result<LeaseResult, OrchestratorError>;

    /// Renew an existing claim.
    async fn renew_user_claim(
        &self,
        user_id: &str,
        instance_id: &str,
        ttl_secs: u64,
    ) -> Result<(), OrchestratorError>;

    /// Release a claim when the orchestrator is done with this user.
    async fn release_user_claim(
        &self,
        user_id: &str,
        instance_id: &str,
    ) -> Result<(), OrchestratorError>;

    /// Return all user_ids currently claimed by this instance.
    async fn list_claimed(&self, instance_id: &str) -> Result<Vec<String>, OrchestratorError>;
}

// ─────────────────────────────────────────────────────────────────────────────
// In-memory lease store (standalone / tests)
// ─────────────────────────────────────────────────────────────────────────────

use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Default)]
pub struct InMemoryLeaseStore {
    claims: Mutex<HashMap<String, String>>, // user_id -> instance_id
}

#[async_trait]
impl OrchestratorLeaseStore for InMemoryLeaseStore {
    async fn try_claim_user(
        &self,
        user_id: &str,
        instance_id: &str,
        _ttl_secs: u64,
    ) -> Result<LeaseResult, OrchestratorError> {
        let mut map = self.claims.lock().unwrap();
        match map.get(user_id) {
            Some(owner) if owner != instance_id => {
                Ok(LeaseResult::AlreadyClaimed { owner: owner.clone() })
            }
            _ => {
                map.insert(user_id.to_owned(), instance_id.to_owned());
                Ok(LeaseResult::Claimed)
            }
        }
    }

    async fn renew_user_claim(
        &self,
        user_id: &str,
        instance_id: &str,
        _ttl_secs: u64,
    ) -> Result<(), OrchestratorError> {
        let map = self.claims.lock().unwrap();
        match map.get(user_id) {
            Some(owner) if owner == instance_id => Ok(()),
            Some(owner) => Err(OrchestratorError::LeaseConflict(format!(
                "user {user_id} is owned by {owner}"
            ))),
            None => Err(OrchestratorError::NotFound(user_id.to_owned())),
        }
    }

    async fn release_user_claim(
        &self,
        user_id: &str,
        instance_id: &str,
    ) -> Result<(), OrchestratorError> {
        let mut map = self.claims.lock().unwrap();
        if map.get(user_id).map_or(false, |o| o == instance_id) {
            map.remove(user_id);
        }
        Ok(())
    }

    async fn list_claimed(&self, instance_id: &str) -> Result<Vec<String>, OrchestratorError> {
        let map = self.claims.lock().unwrap();
        Ok(map
            .iter()
            .filter(|(_, v)| v.as_str() == instance_id)
            .map(|(k, _)| k.clone())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[tokio::test]
    async fn two_orchestrators_do_not_claim_same_user() {
        let store: Arc<dyn OrchestratorLeaseStore> = Arc::new(InMemoryLeaseStore::default());

        let r1 = store.try_claim_user("user-1", "orch-1", 30).await.unwrap();
        assert_eq!(r1, LeaseResult::Claimed);

        let r2 = store.try_claim_user("user-1", "orch-2", 30).await.unwrap();
        assert!(matches!(r2, LeaseResult::AlreadyClaimed { owner } if owner == "orch-1"));
    }

    #[tokio::test]
    async fn same_instance_can_reclaim_own_user() {
        let store = Arc::new(InMemoryLeaseStore::default());
        store.try_claim_user("user-2", "orch-1", 30).await.unwrap();
        let r = store.try_claim_user("user-2", "orch-1", 30).await.unwrap();
        assert_eq!(r, LeaseResult::Claimed);
    }

    #[tokio::test]
    async fn release_allows_other_instance_to_claim() {
        let store = Arc::new(InMemoryLeaseStore::default());
        store.try_claim_user("user-3", "orch-1", 30).await.unwrap();
        store.release_user_claim("user-3", "orch-1").await.unwrap();
        let r = store.try_claim_user("user-3", "orch-2", 30).await.unwrap();
        assert_eq!(r, LeaseResult::Claimed);
    }

    #[tokio::test]
    async fn list_claimed_returns_only_own_users() {
        let store = Arc::new(InMemoryLeaseStore::default());
        store.try_claim_user("u1", "orch-1", 30).await.unwrap();
        store.try_claim_user("u2", "orch-2", 30).await.unwrap();
        store.try_claim_user("u3", "orch-1", 30).await.unwrap();

        let mut claimed = store.list_claimed("orch-1").await.unwrap();
        claimed.sort();
        assert_eq!(claimed, vec!["u1", "u3"]);
    }
}
