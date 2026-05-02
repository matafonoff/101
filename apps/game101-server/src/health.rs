use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeMode {
    DistributedRedis,
    StandaloneMemory,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DependencyStatus {
    Ok,
    Degraded { reason: String },
    Unavailable { reason: String },
}

impl DependencyStatus {
    pub fn is_ok(&self) -> bool {
        matches!(self, Self::Ok)
    }

    pub fn unavailable(reason: impl Into<String>) -> Self {
        Self::Unavailable { reason: reason.into() }
    }

    pub fn degraded(reason: impl Into<String>) -> Self {
        Self::Degraded { reason: reason.into() }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HealthStatus {
    pub node_id: String,
    pub runtime_mode: RuntimeMode,
    pub postgres: DependencyStatus,
    pub redis: DependencyStatus,
    pub zenoh: DependencyStatus,
}

impl HealthStatus {
    pub fn is_healthy(&self) -> bool {
        self.postgres.is_ok() && self.zenoh.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn health_status_serializes() {
        let status = HealthStatus {
            node_id: "node-1".into(),
            runtime_mode: RuntimeMode::StandaloneMemory,
            postgres: DependencyStatus::Ok,
            redis: DependencyStatus::unavailable("not configured"),
            zenoh: DependencyStatus::Ok,
        };

        let json = serde_json::to_string(&status).unwrap();
        assert!(json.contains("\"node_id\":\"node-1\""));
        assert!(json.contains("standalone_memory"));
        assert!(json.contains("not configured"));
    }

    #[test]
    fn healthy_requires_postgres_and_zenoh() {
        let healthy = HealthStatus {
            node_id: "n".into(),
            runtime_mode: RuntimeMode::StandaloneMemory,
            postgres: DependencyStatus::Ok,
            redis: DependencyStatus::unavailable("none"),
            zenoh: DependencyStatus::Ok,
        };
        assert!(healthy.is_healthy());

        let unhealthy = HealthStatus {
            postgres: DependencyStatus::unavailable("down"),
            ..healthy.clone()
        };
        assert!(!unhealthy.is_healthy());
    }

    #[test]
    fn redis_absent_standalone_mode_is_valid() {
        let status = HealthStatus {
            node_id: "n".into(),
            runtime_mode: RuntimeMode::StandaloneMemory,
            postgres: DependencyStatus::Ok,
            redis: DependencyStatus::unavailable("not configured"),
            zenoh: DependencyStatus::Ok,
        };
        assert!(status.is_healthy());
        assert_eq!(status.runtime_mode, RuntimeMode::StandaloneMemory);
    }
}
