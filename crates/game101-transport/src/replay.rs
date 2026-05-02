use std::collections::HashMap;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum ReplayError {
    #[error("duplicate request_id detected")]
    DuplicateRequestId,
    #[error("sequence {received} is not greater than last accepted {last}")]
    StaleSequence { received: u64, last: u64 },
    #[error("timestamp {client_ms} is outside the ±{window_s}s window (server: {server_ms})")]
    StaleTimestamp {
        client_ms: i64,
        server_ms: i64,
        window_s: i64,
    },
}

/// Configuration for replay protection.
#[derive(Clone, Debug)]
pub struct ReplayProtectionConfig {
    /// Maximum age difference (in seconds) between client and server clocks.
    pub timestamp_window_seconds: i64,
    /// Maximum number of request IDs to keep in the in-memory cache.
    pub request_id_cache_size: usize,
    /// How long (seconds) a request_id should be considered seen.
    pub request_id_ttl_seconds: u64,
}

impl Default for ReplayProtectionConfig {
    fn default() -> Self {
        Self {
            timestamp_window_seconds: 120,
            request_id_cache_size: 10_000,
            request_id_ttl_seconds: 300,
        }
    }
}

/// Per-session sequence/key tracking state.
#[derive(Debug, Clone)]
pub struct SessionSecurityState {
    pub session_id: String,
    pub user_id: String,
    pub key_id: String,
    pub last_client_sequence: u64,
    pub last_server_sequence: u64,
}

impl SessionSecurityState {
    pub fn new(session_id: String, user_id: String, key_id: String) -> Self {
        Self {
            session_id,
            user_id,
            key_id,
            last_client_sequence: 0,
            last_server_sequence: 0,
        }
    }
}

/// In-memory replay guard for a single server instance.
///
/// Checks: timestamp window, request_id uniqueness, and session sequence monotonicity.
pub struct ReplayGuard {
    config: ReplayProtectionConfig,
    /// Maps request_id → unix_ms of first receipt; evicted by oldest-first when over capacity.
    seen_request_ids: HashMap<String, i64>,
    insertion_order: Vec<String>,
}

impl ReplayGuard {
    pub fn new(config: ReplayProtectionConfig) -> Self {
        Self {
            config,
            seen_request_ids: HashMap::new(),
            insertion_order: Vec::new(),
        }
    }

    /// Check and record a request_id. Returns error if already seen.
    pub fn check_request_id(&mut self, request_id: &str, server_now_ms: i64) -> Result<(), ReplayError> {
        self.evict_stale(server_now_ms);
        if self.seen_request_ids.contains_key(request_id) {
            return Err(ReplayError::DuplicateRequestId);
        }
        // Evict oldest if at capacity
        while self.insertion_order.len() >= self.config.request_id_cache_size {
            if let Some(oldest) = self.insertion_order.first().cloned() {
                self.seen_request_ids.remove(&oldest);
                self.insertion_order.remove(0);
            }
        }
        self.seen_request_ids.insert(request_id.to_owned(), server_now_ms);
        self.insertion_order.push(request_id.to_owned());
        Ok(())
    }

    /// Check that `client_time_ms` is within the configured window of `server_now_ms`.
    pub fn check_timestamp(&self, client_ms: i64, server_now_ms: i64) -> Result<(), ReplayError> {
        let diff = (client_ms - server_now_ms).abs();
        let window_ms = self.config.timestamp_window_seconds * 1_000;
        if diff > window_ms {
            return Err(ReplayError::StaleTimestamp {
                client_ms,
                server_ms: server_now_ms,
                window_s: self.config.timestamp_window_seconds,
            });
        }
        Ok(())
    }

    /// Check that `sequence` is strictly greater than `session.last_client_sequence`,
    /// then update the session state.
    pub fn check_and_advance_sequence(
        &self,
        sequence: u64,
        state: &mut SessionSecurityState,
    ) -> Result<(), ReplayError> {
        if sequence <= state.last_client_sequence {
            return Err(ReplayError::StaleSequence {
                received: sequence,
                last: state.last_client_sequence,
            });
        }
        state.last_client_sequence = sequence;
        Ok(())
    }

    fn evict_stale(&mut self, server_now_ms: i64) {
        let ttl_ms = (self.config.request_id_ttl_seconds as i64) * 1_000;
        let cutoff = server_now_ms - ttl_ms;
        self.insertion_order.retain(|id| {
            if let Some(&ts) = self.seen_request_ids.get(id.as_str()) {
                if ts < cutoff {
                    self.seen_request_ids.remove(id.as_str());
                    return false;
                }
            }
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW_MS: i64 = 1_000_000_000;

    fn guard() -> ReplayGuard {
        ReplayGuard::new(ReplayProtectionConfig::default())
    }

    fn session() -> SessionSecurityState {
        SessionSecurityState::new("sess-1".into(), "user-1".into(), "ed25519:k1".into())
    }

    #[test]
    fn first_request_id_accepted() {
        let mut g = guard();
        assert!(g.check_request_id("req-1", NOW_MS).is_ok());
    }

    #[test]
    fn repeated_request_id_rejected() {
        let mut g = guard();
        g.check_request_id("req-1", NOW_MS).unwrap();
        assert!(matches!(
            g.check_request_id("req-1", NOW_MS),
            Err(ReplayError::DuplicateRequestId)
        ));
    }

    #[test]
    fn timestamp_within_window_accepted() {
        let g = guard();
        assert!(g.check_timestamp(NOW_MS + 30_000, NOW_MS).is_ok());
    }

    #[test]
    fn stale_timestamp_rejected() {
        let g = guard();
        let old = NOW_MS - 300_000; // 5 minutes ago
        assert!(matches!(
            g.check_timestamp(old, NOW_MS),
            Err(ReplayError::StaleTimestamp { .. })
        ));
    }

    #[test]
    fn future_timestamp_beyond_window_rejected() {
        let g = guard();
        let future = NOW_MS + 300_000; // 5 minutes in future
        assert!(matches!(
            g.check_timestamp(future, NOW_MS),
            Err(ReplayError::StaleTimestamp { .. })
        ));
    }

    #[test]
    fn increasing_sequence_accepted() {
        let g = guard();
        let mut sess = session();
        assert!(g.check_and_advance_sequence(1, &mut sess).is_ok());
        assert!(g.check_and_advance_sequence(2, &mut sess).is_ok());
        assert!(g.check_and_advance_sequence(100, &mut sess).is_ok());
    }

    #[test]
    fn repeated_sequence_rejected() {
        let g = guard();
        let mut sess = session();
        g.check_and_advance_sequence(5, &mut sess).unwrap();
        assert!(matches!(
            g.check_and_advance_sequence(5, &mut sess),
            Err(ReplayError::StaleSequence { .. })
        ));
    }

    #[test]
    fn lower_sequence_rejected() {
        let g = guard();
        let mut sess = session();
        g.check_and_advance_sequence(10, &mut sess).unwrap();
        assert!(matches!(
            g.check_and_advance_sequence(3, &mut sess),
            Err(ReplayError::StaleSequence { .. })
        ));
    }
}
