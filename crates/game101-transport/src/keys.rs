//! Stable Zenoh key expressions shared by server and client.
//!
//! The client only configures transport locators (host:port). Which backend instance handles a
//! request is determined by infrastructure (ingress, Zenoh router, etc.), not by app-level node ids.

/// Queryable for all RPC (heartbeat, auth, rooms, …).
pub const RPC_QUERYABLE: &str = "game101/v1/rpc";

/// Queryable for JSON health snapshots (see game101-server `HealthStatus`).
pub const HEALTH_QUERYABLE: &str = "game101/v1/health";
