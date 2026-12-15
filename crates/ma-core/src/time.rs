//! ISO-8601 UTC timestamp and Vietnam (`Asia/Ho_Chi_Minh`, UTC+7) date helpers.

use chrono::{Duration, FixedOffset, NaiveDate, SecondsFormat, Utc};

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

/// Adds `days` calendar days to a `YYYY-MM-DD` date string.
pub fn add_work_days(date_str: &str, days: i64) -> String {
    let Ok(date) = NaiveDate::parse_from_str(date_str, "%Y-%m-%d") else {
        return date_str.to_string();
    };
    (date + Duration::days(days)).format("%Y-%m-%d").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_calendar_days() {
        assert_eq!(add_work_days("2026-12-14", 6), "2026-12-20");
    }
}
