use chrono::{DateTime, Utc};
use cron::Schedule;
use std::str::FromStr;

pub fn next_run(
    minute: &str,
    hour: &str,
    day_of_month: &str,
    month: &str,
    day_of_week: &str,
) -> Result<DateTime<Utc>, String> {
    // Laravel stores 5 fields; cron crate expects 6 with seconds.
    // Laravel's CronExpression accepts 0-7 for day of week; cron crate uses 1-7.
    let dow = if day_of_week.trim() == "0" {
        "7".to_string()
    } else {
        day_of_week.to_string()
    };
    let expr = format!("0 {} {} {} {} {}", minute, hour, day_of_month, month, dow);
    let schedule = Schedule::from_str(&expr).map_err(|error| error.to_string())?;
    let mut upcoming = schedule.upcoming(jiff::tz::TimeZone::UTC);
    let next = upcoming.next().ok_or_else(|| "no upcoming run".to_string())?;
    let ts = next.timestamp();
    Ok(DateTime::<Utc>::from_timestamp(ts.as_second(), ts.subsec_nanosecond() as u32).unwrap_or_else(Utc::now))
}