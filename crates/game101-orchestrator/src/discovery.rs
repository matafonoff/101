// Room discovery and regional ranking.

use serde::{Deserialize, Serialize};

use crate::activity_area::ActivityAreaId;

// ─────────────────────────────────────────────────────────────────────────────
// Configuration
// ─────────────────────────────────────────────────────────────────────────────

/// Weights used when scoring rooms for a given user/area.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RoomDiscoveryConfig {
    pub same_activity_area_weight: f32,
    pub neighbor_activity_area_weight: f32,
    pub same_country_weight: f32,
    pub same_language_weight: f32,
    pub real_players_weight: f32,
    pub waiting_room_weight: f32,
    pub good_fill_rate_weight: f32,
    pub random_exploration_weight: f32,
    /// Fraction of results allowed from outside the user's area (0.0–1.0).
    pub cross_area_exploration_ratio: f32,
}

impl Default for RoomDiscoveryConfig {
    fn default() -> Self {
        Self {
            same_activity_area_weight: 100.0,
            neighbor_activity_area_weight: 60.0,
            same_country_weight: 40.0,
            same_language_weight: 30.0,
            real_players_weight: 25.0,
            waiting_room_weight: 20.0,
            good_fill_rate_weight: 15.0,
            random_exploration_weight: 10.0,
            cross_area_exploration_ratio: 0.15,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Room discovery input (snapshot of a public room for scoring)
// ─────────────────────────────────────────────────────────────────────────────

/// Minimal room snapshot needed for discovery scoring.
#[derive(Clone, Debug)]
pub struct RoomDiscoveryInput {
    pub room_id: String,
    pub activity_area_id: Option<ActivityAreaId>,
    pub country_code: Option<String>,
    /// True if at least one real (non-synthetic) player is present.
    pub has_real_players: bool,
    /// True if the room is in `waiting` status (not yet started).
    pub is_waiting: bool,
    /// Current player count / max_players in [0.0, 1.0].
    pub fill_rate: f32,
    /// Random jitter already computed externally (0.0–`random_exploration_weight`).
    pub random_jitter: f32,
}

// ─────────────────────────────────────────────────────────────────────────────
// Scoring
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug)]
pub struct RoomScore {
    pub room_id: String,
    pub score: f32,
}

/// Viewer context needed for scoring.
#[derive(Clone, Debug)]
pub struct ViewerContext<'a> {
    pub activity_area_id: Option<&'a ActivityAreaId>,
    pub country_code: Option<&'a str>,
    /// IDs of activity areas neighboring the viewer's area.
    pub neighbor_area_ids: &'a [ActivityAreaId],
}

/// Score a single room from the viewer's perspective.
pub fn score_room(
    room: &RoomDiscoveryInput,
    viewer: &ViewerContext<'_>,
    cfg: &RoomDiscoveryConfig,
) -> f32 {
    let mut score = 0f32;

    // ActivityArea proximity.
    let same_area = viewer.activity_area_id
        .and_then(|va| room.activity_area_id.as_ref().map(|ra| va == ra))
        .unwrap_or(false);

    let neighbor_area = !same_area && viewer.neighbor_area_ids.iter()
        .any(|n| room.activity_area_id.as_ref().map_or(false, |ra| ra == n));

    if same_area {
        score += cfg.same_activity_area_weight;
    } else if neighbor_area {
        score += cfg.neighbor_activity_area_weight;
    }

    // Country proximity.
    let same_country = viewer.country_code
        .and_then(|vc| room.country_code.as_deref().map(|rc| vc == rc))
        .unwrap_or(false);
    if same_country && !same_area {
        score += cfg.same_country_weight;
    }

    // Room quality signals.
    if room.has_real_players {
        score += cfg.real_players_weight;
    }
    if room.is_waiting {
        score += cfg.waiting_room_weight;
    }
    // Good fill rate: 0.33–0.80 is ideal.
    if room.fill_rate >= 0.33 && room.fill_rate <= 0.80 {
        score += cfg.good_fill_rate_weight;
    }

    // Random exploration jitter (caller-supplied, capped).
    score += room.random_jitter.min(cfg.random_exploration_weight);

    score
}

/// Rank a list of rooms for a given user and return them sorted by score descending.
pub fn rank_rooms_for_user(
    rooms: &[RoomDiscoveryInput],
    viewer: &ViewerContext<'_>,
    cfg: &RoomDiscoveryConfig,
) -> Vec<RoomScore> {
    let mut scores: Vec<RoomScore> = rooms
        .iter()
        .map(|r| RoomScore {
            room_id: r.room_id.clone(),
            score: score_room(r, viewer, cfg),
        })
        .collect();
    scores.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));
    scores
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(id: &str) -> ActivityAreaId { ActivityAreaId(id.to_owned()) }

    fn room(
        id: &str,
        area_id: Option<&str>,
        country: Option<&str>,
        has_real: bool,
        waiting: bool,
        fill: f32,
    ) -> RoomDiscoveryInput {
        RoomDiscoveryInput {
            room_id: id.to_owned(),
            activity_area_id: area_id.map(|s| area(s)),
            country_code: country.map(|s| s.to_owned()),
            has_real_players: has_real,
            is_waiting: waiting,
            fill_rate: fill,
            random_jitter: 0.0,
        }
    }

    #[test]
    fn same_activity_area_ranks_highest() {
        let cfg = RoomDiscoveryConfig::default();
        let viewer_area = area("NVS");
        let viewer = ViewerContext {
            activity_area_id: Some(&viewer_area),
            country_code: Some("RU"),
            neighbor_area_ids: &[area("TOM")],
        };

        // Use no quality signals so only area proximity drives score.
        let rooms = vec![
            room("room-global", None, None, false, false, 0.0),
            room("room-neighbor", Some("TOM"), None, false, false, 0.0),
            room("room-same", Some("NVS"), None, false, false, 0.0),
        ];

        let ranked = rank_rooms_for_user(&rooms, &viewer, &cfg);
        assert_eq!(ranked[0].room_id, "room-same", "same area must rank first");
        assert_eq!(ranked[1].room_id, "room-neighbor", "neighbor must rank second");
        assert_eq!(ranked[2].room_id, "room-global", "global must rank last");
    }

    #[test]
    fn neighbor_activity_area_ranks_before_same_country() {
        let cfg = RoomDiscoveryConfig::default();
        let viewer_area = area("MOW");
        let viewer = ViewerContext {
            activity_area_id: Some(&viewer_area),
            country_code: Some("RU"),
            neighbor_area_ids: &[area("SPB")],
        };

        // SPB is neighbor; KGD is same country but not neighbor; TR is neither.
        let rooms = vec![
            room("room-kgd", Some("KGD"), Some("RU"), false, true, 0.5),
            room("room-spb", Some("SPB"), Some("RU"), false, true, 0.5),
            room("room-tr", Some("IST"), Some("TR"), false, true, 0.5),
        ];

        let ranked = rank_rooms_for_user(&rooms, &viewer, &cfg);
        assert_eq!(ranked[0].room_id, "room-spb");
        assert_eq!(ranked[1].room_id, "room-kgd");
        assert_eq!(ranked[2].room_id, "room-tr");
    }

    #[test]
    fn real_players_adds_score() {
        let cfg = RoomDiscoveryConfig::default();
        let viewer = ViewerContext {
            activity_area_id: None,
            country_code: None,
            neighbor_area_ids: &[],
        };

        let rooms = vec![
            room("empty", None, None, false, true, 0.2),
            room("with-real", None, None, true, true, 0.2),
        ];

        let ranked = rank_rooms_for_user(&rooms, &viewer, &cfg);
        assert_eq!(ranked[0].room_id, "with-real");
    }

    #[test]
    fn score_is_zero_for_empty_foreign_room() {
        let cfg = RoomDiscoveryConfig::default();
        let viewer_area = area("NVS");
        let viewer = ViewerContext {
            activity_area_id: Some(&viewer_area),
            country_code: Some("RU"),
            neighbor_area_ids: &[],
        };
        let r = room("far-room", Some("US-NY"), Some("US"), false, false, 1.0);
        let s = score_room(&r, &viewer, &cfg);
        // No area/country match, no real players, not waiting, fill=1.0 (not ideal)
        assert_eq!(s, 0.0);
    }
}
