//! ISO-8601 UTC timestamp and Vietnam (`Asia/Ho_Chi_Minh`, UTC+7) date helpers.

use chrono::{Datelike, Duration, FixedOffset, NaiveDate, SecondsFormat, Utc};

/// Returns the current UTC timestamp formatted as millisecond-precision ISO-8601 (`...Z`).
pub fn now_iso() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// Returns today's date (`YYYY-MM-DD`) in Vietnam time (`UTC+7`).
pub fn vietnam_date() -> String {
    let offset = FixedOffset::east_opt(7 * 3600).expect("valid UTC+7 offset");
    Utc::now()
        .with_timezone(&offset)
        .format("%Y-%m-%d")
        .to_string()
}

/// Returns the Monday (`YYYY-MM-DD`) of the ISO week containing `date_str`.
pub fn workforce_week(date_str: &str) -> String {
    let Ok(date) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") else {
        return date_str.to_string();
    };
    let days_from_monday = date.weekday().num_days_from_monday() as i64;
    let monday = date - Duration::days(days_from_monday);
    monday.format("%Y-%m-%d").to_string()
}

/// Adds `days` calendar days to a `YYYY-MM-DD` date string.
pub fn add_work_days(date_str: &str, days: i64) -> String {
    let Ok(date) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") else {
        return date_str.to_string();
    };
    (date + Duration::days(days))
        .format("%Y-%m-%d")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workforce_week_snaps_to_monday() {
        // 2026-12-14 is Monday; 2026-12-16 is Wednesday; 2026-12-20 is Sunday.
        assert_eq!(workforce_week("2026-12-16"), "2026-12-14");
        assert_eq!(workforce_week("2026-12-20"), "2026-12-14");
        assert_eq!(add_work_days("2026-12-14", 6), "2026-12-20");
    }
}
