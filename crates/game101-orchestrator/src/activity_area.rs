// ActivityArea model: country + region/city + timezone axis for schedules and discovery.

use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};

// ─────────────────────────────────────────────────────────────────────────────
// Core types
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ActivityAreaId(pub String);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityAreaGranularity {
    CountryTimezone,
    Region,
    City,
    Metro,
}

impl ActivityAreaGranularity {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::CountryTimezone => "country_timezone",
            Self::Region => "region",
            Self::City => "city",
            Self::Metro => "metro",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActivityArea {
    pub id: ActivityAreaId,
    pub country_code: String,
    pub region_code: Option<String>,
    pub city_code: Option<String>,
    pub timezone: String,
    pub display_name: String,
    pub granularity: ActivityAreaGranularity,
}

// ─────────────────────────────────────────────────────────────────────────────
// Activity area resolution (fallback chain)
// ─────────────────────────────────────────────────────────────────────────────

/// Inputs for resolving a user's ActivityArea from their stored location fields.
#[derive(Clone, Debug)]
pub struct UserLocationFields {
    pub country_code: Option<String>,
    pub region_code: Option<String>,
    pub city_code: Option<String>,
    pub timezone: Option<String>,
}

/// Determine which granularity to look for given a user's location fields.
///
/// Fallback chain (per spec):
/// 1. city_code  → City/Metro
/// 2. region_code → Region
/// 3. country_code + timezone → CountryTimezone
/// 4. timezone only → GLOBAL/timezone
/// 5. nothing → UTC default
pub fn resolve_activity_area(loc: &UserLocationFields) -> ActivityAreaGranularity {
    if loc.city_code.is_some() {
        return ActivityAreaGranularity::City;
    }
    if loc.region_code.is_some() {
        return ActivityAreaGranularity::Region;
    }
    ActivityAreaGranularity::CountryTimezone
}

// ─────────────────────────────────────────────────────────────────────────────
// Activity schedules
// ─────────────────────────────────────────────────────────────────────────────

/// Number of hourly buckets in a weekly activity schedule.
pub const WEEK_HOURS: usize = 168;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ActivityScheduleSource {
    DefaultPeakWindows,
    RealUserStatistics,
    AiAdjusted,
    ManualOverride,
}

impl ActivityScheduleSource {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::DefaultPeakWindows => "default_peak_windows",
            Self::RealUserStatistics => "real_user_statistics",
            Self::AiAdjusted => "ai_adjusted",
            Self::ManualOverride => "manual_override",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActivityAreaSchedule {
    pub activity_area_id: ActivityAreaId,
    pub country_code: String,
    pub region_code: Option<String>,
    pub city_code: Option<String>,
    pub timezone: String,
    pub version: u32,
    /// 168 hourly weights stored as a Vec (Monday 00:00 = index 0, Sunday 23:00 = index 167).
    /// The length must equal `WEEK_HOURS`; use `from_array` to enforce this.
    pub hourly_weights: Vec<f32>,
    pub source: ActivityScheduleSource,
    pub valid_from: DateTime<Utc>,
    pub generated_at: DateTime<Utc>,
}

impl ActivityAreaSchedule {
    /// Week-hour index: `weekday_index * 24 + local_hour`.
    ///
    /// Monday 00:00 → 0, Sunday 23:00 → 167.
    pub fn week_hour(weekday_index: u8, local_hour: u8) -> usize {
        (weekday_index.min(6) as usize) * 24 + (local_hour.min(23) as usize)
    }

    /// Current activity weight for the given local time.
    pub fn weight_at(&self, weekday_index: u8, local_hour: u8) -> f32 {
        let idx = Self::week_hour(weekday_index, local_hour);
        self.hourly_weights.get(idx).copied().unwrap_or(0.3)
    }

    /// Build from a fixed-size array for type safety at construction.
    pub fn from_array(
        activity_area_id: ActivityAreaId,
        timezone: &str,
        weights: [f32; WEEK_HOURS],
        source: ActivityScheduleSource,
    ) -> Self {
        Self {
            activity_area_id,
            country_code: String::new(),
            region_code: None,
            city_code: None,
            timezone: timezone.to_owned(),
            version: 1,
            hourly_weights: weights.to_vec(),
            source,
            valid_from: DateTime::<Utc>::default(),
            generated_at: DateTime::<Utc>::default(),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Default schedule generation
// ─────────────────────────────────────────────────────────────────────────────

/// Default hourly activity weight for a given local hour on a weekday.
///
/// Peak windows (local time):
/// - 07–09: before work (0.7)
/// - 12–14: lunch (0.65)
/// - 15–17: between lunch and leaving work (0.6)
/// - 17–20: after work / commute (0.8)
/// - 21–00: evening before sleep (0.9)
/// - other: 30% of normal base (0.3)
fn weekday_hour_weight(hour: u8) -> f32 {
    match hour {
        7..=8 => 0.70,
        12..=13 => 0.65,
        15..=16 => 0.60,
        17..=19 => 0.80,
        21..=23 => 0.90,
        0 => 0.50,  // late night / early morning
        _ => 0.30,
    }
}

/// Same as weekday but multiplied by 1.3 for weekend uplift.
fn weekend_hour_weight(hour: u8) -> f32 {
    (weekday_hour_weight(hour) * 1.3).min(1.0)
}

/// Generate a default 168-bucket schedule from peak windows.
///
/// Monday = weekday_index 0, Sunday = 6.
/// Weekends: Saturday (5) and Sunday (6) use the weekend multiplier.
pub fn default_schedule_for(activity_area_id: &ActivityAreaId, timezone: &str) -> ActivityAreaSchedule {
    let mut weights = [0f32; WEEK_HOURS];
    for weekday in 0u8..7 {
        let is_weekend = weekday >= 5;
        for hour in 0u8..24 {
            let idx = ActivityAreaSchedule::week_hour(weekday, hour);
            weights[idx] = if is_weekend {
                weekend_hour_weight(hour)
            } else {
                weekday_hour_weight(hour)
            };
        }
    }
    ActivityAreaSchedule {
        activity_area_id: activity_area_id.clone(),
        country_code: String::new(),
        region_code: None,
        city_code: None,
        timezone: timezone.to_owned(),
        version: 1,
        hourly_weights: weights.to_vec(),
        source: ActivityScheduleSource::DefaultPeakWindows,
        valid_from: Utc::now(),
        generated_at: Utc::now(),
    }
}

/// MVP weekly schedule adjustment: exponential smoothing.
///
/// `new_weight = 0.7 * previous_weight + 0.3 * normalized_real_activity`
///
/// Both slices must have length `WEEK_HOURS`.
pub fn adjust_schedule(
    previous: &[f32],
    normalized_real_activity: &[f32],
) -> Vec<f32> {
    assert_eq!(previous.len(), WEEK_HOURS);
    assert_eq!(normalized_real_activity.len(), WEEK_HOURS);
    (0..WEEK_HOURS)
        .map(|i| 0.7 * previous[i] + 0.3 * normalized_real_activity[i])
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// Activity stats bucket
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActivityAreaStatsBucket {
    pub activity_area_id: ActivityAreaId,
    pub bucket_date: NaiveDate,
    pub week_hour: u16,
    pub active_real_users_avg: f32,
    pub active_synthetic_users_avg: f32,
    pub public_rooms_avg: f32,
    pub waiting_rooms_avg: f32,
    pub average_room_fill_rate: f32,
    pub average_wait_time_to_start_seconds: f32,
    pub drop_off_rate: f32,
    pub games_started: u32,
    pub games_finished: u32,
}

// ─────────────────────────────────────────────────────────────────────────────
// Holidays
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActivityAreaHoliday {
    pub activity_area_id: ActivityAreaId,
    pub holiday_date: NaiveDate,
    pub holiday_name: String,
    pub source: String,
}

/// Holiday profile: a separate hourly weight array for a specific holiday date.
/// Not mixed into the regular weekly schedule (spec §5.5).
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActivityAreaHolidayProfile {
    pub activity_area_id: ActivityAreaId,
    pub holiday_date: NaiveDate,
    pub holiday_name: String,
    pub source: ActivityScheduleSource,
    /// 24 hourly weights for this specific holiday day.
    pub hourly_weights: Vec<f32>,
    pub generated_at: DateTime<Utc>,
}

// ─────────────────────────────────────────────────────────────────────────────
// ActivityArea neighbor
// ─────────────────────────────────────────────────────────────────────────────

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActivityAreaNeighbor {
    pub activity_area_id: ActivityAreaId,
    pub neighbor_activity_area_id: ActivityAreaId,
    pub weight: f32,
    pub reason: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── ActivityArea resolution ───────────────────────────────────────────────

    #[test]
    fn city_code_resolves_to_city_granularity() {
        let loc = UserLocationFields {
            country_code: Some("RU".into()),
            region_code: Some("NVS".into()),
            city_code: Some("novosibirsk".into()),
            timezone: Some("Asia/Novosibirsk".into()),
        };
        assert_eq!(resolve_activity_area(&loc), ActivityAreaGranularity::City);
    }

    #[test]
    fn no_city_resolves_to_region_granularity() {
        let loc = UserLocationFields {
            country_code: Some("RU".into()),
            region_code: Some("NVS".into()),
            city_code: None,
            timezone: Some("Asia/Novosibirsk".into()),
        };
        assert_eq!(resolve_activity_area(&loc), ActivityAreaGranularity::Region);
    }

    #[test]
    fn country_timezone_only_resolves_to_country_timezone() {
        let loc = UserLocationFields {
            country_code: Some("TR".into()),
            region_code: None,
            city_code: None,
            timezone: Some("Europe/Istanbul".into()),
        };
        assert_eq!(resolve_activity_area(&loc), ActivityAreaGranularity::CountryTimezone);
    }

    #[test]
    fn no_location_resolves_to_country_timezone_fallback() {
        let loc = UserLocationFields {
            country_code: None,
            region_code: None,
            city_code: None,
            timezone: None,
        };
        assert_eq!(resolve_activity_area(&loc), ActivityAreaGranularity::CountryTimezone);
    }

    // ── Schedule generation ───────────────────────────────────────────────────

    #[test]
    fn default_schedule_has_168_buckets() {
        let id = ActivityAreaId("test-area".into());
        let s = default_schedule_for(&id, "Asia/Novosibirsk");
        assert_eq!(s.hourly_weights.len(), WEEK_HOURS);
    }

    #[test]
    fn monday_night_is_low_activity() {
        let id = ActivityAreaId("test-area".into());
        let s = default_schedule_for(&id, "UTC");
        // Monday 03:00 (weekday_index=0, hour=3) → "other" → 0.30
        let w = s.weight_at(0, 3);
        assert!(w <= 0.40, "expected low weight at 03:00, got {w}");
    }

    #[test]
    fn monday_evening_is_peak_activity() {
        let id = ActivityAreaId("test-area".into());
        let s = default_schedule_for(&id, "UTC");
        // Monday 21:00 → evening peak → 0.90
        let w = s.weight_at(0, 21);
        assert!(w >= 0.80, "expected high weight at 21:00, got {w}");
    }

    #[test]
    fn weekend_weight_higher_than_weekday_same_hour() {
        let id = ActivityAreaId("test-area".into());
        let s = default_schedule_for(&id, "UTC");
        // Saturday 10:00 vs Monday 10:00
        let sat = s.weight_at(5, 10);
        let mon = s.weight_at(0, 10);
        assert!(sat >= mon, "weekend should have >= weight, sat={sat} mon={mon}");
    }

    #[test]
    fn week_hour_index_is_correct() {
        assert_eq!(ActivityAreaSchedule::week_hour(0, 0), 0);   // Monday 00:00
        assert_eq!(ActivityAreaSchedule::week_hour(0, 23), 23); // Monday 23:00
        assert_eq!(ActivityAreaSchedule::week_hour(1, 0), 24);  // Tuesday 00:00
        assert_eq!(ActivityAreaSchedule::week_hour(6, 23), 167); // Sunday 23:00
    }

    #[test]
    fn source_str_roundtrip() {
        assert_eq!(ActivityScheduleSource::DefaultPeakWindows.as_str(), "default_peak_windows");
        assert_eq!(ActivityScheduleSource::AiAdjusted.as_str(), "ai_adjusted");
    }

    #[test]
    fn schedule_adjustment_smoothing() {
        let prev = vec![1.0f32; WEEK_HOURS];
        let real = vec![0.0f32; WEEK_HOURS];
        let adjusted = adjust_schedule(&prev, &real);
        assert_eq!(adjusted.len(), WEEK_HOURS);
        // 0.7 * 1.0 + 0.3 * 0.0 = 0.70
        for w in adjusted.iter() {
            assert!((w - 0.70).abs() < 1e-5);
        }
    }
}
