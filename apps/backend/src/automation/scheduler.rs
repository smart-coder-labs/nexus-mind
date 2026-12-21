use anyhow::Result;
use chrono::{DateTime, Datelike, Duration, NaiveTime, TimeZone, Utc, Weekday};
use chrono_tz::Tz;
use std::str::FromStr;

pub fn next_occurrence(
    kind: &str,
    expression: Option<&str>,
    timezone: &str,
    after: DateTime<Utc>,
) -> Result<Option<DateTime<Utc>>> {
    match kind {
        "manual" => Ok(None),
        "interval" => {
            let minutes: i64 = expression
                .ok_or_else(|| anyhow::anyhow!("schedule_expression_required"))?
                .parse()?;
            if minutes < 15 {
                anyhow::bail!("interval_too_short");
            }
            Ok(Some(after + Duration::minutes(minutes)))
        }
        "daily" => {
            let tz = Tz::from_str(timezone).map_err(|_| anyhow::anyhow!("invalid_timezone"))?;
            let time = NaiveTime::parse_from_str(
                expression.ok_or_else(|| anyhow::anyhow!("schedule_expression_required"))?,
                "%H:%M",
            )
            .map_err(|_| anyhow::anyhow!("invalid_daily_time"))?;
            next_local(tz, time, after, |_| true)
        }
        "weekly" => {
            let tz = Tz::from_str(timezone).map_err(|_| anyhow::anyhow!("invalid_timezone"))?;
            let (days, time) = parse_weekly(
                expression.ok_or_else(|| anyhow::anyhow!("schedule_expression_required"))?,
            )?;
            next_local(tz, time, after, |weekday| days.contains(&weekday))
        }
        _ => anyhow::bail!("invalid_schedule_kind"),
    }
}

/// Parses a weekly expression: one or more English weekday abbreviations
/// separated by commas, a space, then "HH:MM" in the schedule's timezone, e.g.
/// "MON 07:00" or "MON,THU 07:00". Days are case-insensitive and deduplicated.
pub fn parse_weekly(expression: &str) -> Result<(Vec<Weekday>, NaiveTime)> {
    let mut parts = expression.split_whitespace();
    let (Some(days_part), Some(time_part), None) = (parts.next(), parts.next(), parts.next()) else {
        anyhow::bail!("invalid_weekly_expression");
    };
    let time = NaiveTime::parse_from_str(time_part, "%H:%M")
        .map_err(|_| anyhow::anyhow!("invalid_weekly_expression"))?;
    let mut days = Vec::new();
    for raw in days_part.split(',') {
        let day = match raw.trim().to_ascii_uppercase().as_str() {
            "MON" => Weekday::Mon,
            "TUE" => Weekday::Tue,
            "WED" => Weekday::Wed,
            "THU" => Weekday::Thu,
            "FRI" => Weekday::Fri,
            "SAT" => Weekday::Sat,
            "SUN" => Weekday::Sun,
            _ => anyhow::bail!("invalid_weekly_expression"),
        };
        if !days.contains(&day) {
            days.push(day);
        }
    }
    if days.is_empty() {
        anyhow::bail!("invalid_weekly_expression");
    }
    Ok((days, time))
}

/// The first local `time` strictly after `after` on a day accepted by `day_ok`,
/// in UTC. DST-safe: a time inside a spring-forward gap runs at the next valid
/// local minute, and an ambiguous fall-back time runs at its first instant.
fn next_local(
    tz: Tz,
    time: NaiveTime,
    after: DateTime<Utc>,
    day_ok: impl Fn(Weekday) -> bool,
) -> Result<Option<DateTime<Utc>>> {
    let local_after = after.with_timezone(&tz);
    let mut date = local_after.date_naive();
    if local_after.time() >= time {
        date += Duration::days(1);
    }
    for _ in 0..370 {
        if day_ok(date.weekday()) {
            let candidate = date.and_time(time);
            match tz.from_local_datetime(&candidate) {
                chrono::LocalResult::Single(value) => return Ok(Some(value.with_timezone(&Utc))),
                chrono::LocalResult::Ambiguous(first, second) => {
                    return Ok(Some(first.min(second).with_timezone(&Utc)));
                }
                chrono::LocalResult::None => {
                    // Spring-forward gap: run at the next valid local minute.
                    for minute in 1..=180 {
                        let shifted = candidate + Duration::minutes(minute);
                        if let chrono::LocalResult::Single(value) = tz.from_local_datetime(&shifted)
                        {
                            return Ok(Some(value.with_timezone(&Utc)));
                        }
                    }
                }
            }
        }
        date += Duration::days(1);
    }
    anyhow::bail!("schedule_unresolvable")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bogota_daily_six_is_eleven_utc() {
        let after = DateTime::parse_from_rfc3339("2026-08-18T00:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next = next_occurrence("daily", Some("06:00"), "America/Bogota", after)
            .unwrap()
            .unwrap();
        assert_eq!(next.to_rfc3339(), "2026-08-18T11:00:00+00:00");
    }

    #[test]
    fn interval_rejects_less_than_fifteen_minutes() {
        assert!(next_occurrence("interval", Some("5"), "UTC", Utc::now()).is_err());
    }

    #[test]
    fn spring_forward_gap_uses_next_valid_local_minute() {
        let after = DateTime::parse_from_rfc3339("2026-03-08T05:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next = next_occurrence("daily", Some("02:30"), "America/New_York", after)
            .unwrap()
            .unwrap();
        assert_eq!(next.to_rfc3339(), "2026-03-08T07:00:00+00:00");
    }

    #[test]
    fn fall_back_ambiguity_chooses_first_instant() {
        let after = DateTime::parse_from_rfc3339("2026-11-01T04:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next = next_occurrence("daily", Some("01:30"), "America/New_York", after)
            .unwrap()
            .unwrap();
        assert_eq!(next.to_rfc3339(), "2026-11-01T05:30:00+00:00");
    }

    #[test]
    fn weekly_monday_seven_bogota() {
        // 2026-12-18 is a Friday.
        let after = DateTime::parse_from_rfc3339("2026-12-18T15:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next = next_occurrence("weekly", Some("MON 07:00"), "America/Bogota", after)
            .unwrap()
            .unwrap();
        assert_eq!(next.to_rfc3339(), "2026-12-21T12:00:00+00:00");
    }

    #[test]
    fn weekly_multiple_days_picks_the_nearest() {
        // Monday 2026-12-21 08:00 Bogota (13:00 UTC): Monday 07:00 already passed.
        let after = DateTime::parse_from_rfc3339("2026-12-21T13:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next = next_occurrence("weekly", Some("mon,THU 07:00"), "America/Bogota", after)
            .unwrap()
            .unwrap();
        assert_eq!(next.to_rfc3339(), "2026-12-24T12:00:00+00:00");
    }

    #[test]
    fn weekly_same_day_later_time_runs_today() {
        let after = DateTime::parse_from_rfc3339("2026-12-21T11:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next = next_occurrence("weekly", Some("MON 07:00"), "America/Bogota", after)
            .unwrap()
            .unwrap();
        assert_eq!(next.to_rfc3339(), "2026-12-21T12:00:00+00:00");
    }

    #[test]
    fn weekly_spring_forward_gap_uses_next_valid_minute() {
        // 2026-03-08 is a Sunday; 02:30 does not exist in New York that day.
        let after = DateTime::parse_from_rfc3339("2026-03-07T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let next = next_occurrence("weekly", Some("SUN 02:30"), "America/New_York", after)
            .unwrap()
            .unwrap();
        assert_eq!(next.to_rfc3339(), "2026-03-08T07:00:00+00:00");
    }

    #[test]
    fn weekly_rejects_malformed_expressions() {
        for bad in ["", "MON", "07:00", "MON 7", "XYZ 07:00", "MON,, 07:00", "MON 07:00 extra"] {
            assert!(
                next_occurrence("weekly", Some(bad), "UTC", Utc::now()).is_err(),
                "{bad} must be rejected"
            );
        }
        assert!(next_occurrence("weekly", None, "UTC", Utc::now()).is_err());
        assert!(next_occurrence("weekly", Some("MON 07:00"), "Mars/Base", Utc::now()).is_err());
    }
}
