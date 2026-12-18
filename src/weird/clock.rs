//! Dates and Eastern time without a timezone database: the league runs on
//! America/New_York (draws Tuesday 12:00 PM ET; nflverse kickoff times are
//! ET), and US daylight saving is a fixed rule since 2007: from the second
//! Sunday of March, 2:00 AM local, to the first Sunday of November, 2:00 AM.
//! Instants are Unix seconds (UTC).

/// Days since 1970-01-01 for a proleptic Gregorian date (Howard Hinnant's
/// `days_from_civil`).
pub fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// 0 = Sunday ... 6 = Saturday.
pub fn weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

/// The n-th (1-based) Sunday of a month, as days since the epoch.
fn nth_sunday(y: i64, m: i64, n: i64) -> i64 {
    let first = days_from_civil(y, m, 1);
    first + (7 - weekday(first)) % 7 + 7 * (n - 1)
}

/// UTC offset of US Eastern time at a UTC instant, in hours (-4 or -5).
pub fn et_offset(utc: i64) -> i64 {
    let (y, _, _) = civil_from_days(utc.div_euclid(86_400));
    // 2:00 AM EST = 7:00 UTC; 2:00 AM EDT = 6:00 UTC.
    let start = nth_sunday(y, 3, 2) * 86_400 + 7 * 3600;
    let end = nth_sunday(y, 11, 1) * 86_400 + 6 * 3600;
    if (start..end).contains(&utc) {
        -4
    } else {
        -5
    }
}

/// The UTC instant of an Eastern wall-clock time.
pub fn et_to_utc(days: i64, hour: i64, minute: i64) -> i64 {
    let local = days * 86_400 + hour * 3600 + minute * 60;
    // Try EDT first; if that instant isn't in DST, it's EST.
    let as_edt = local + 4 * 3600;
    if et_offset(as_edt) == -4 {
        as_edt
    } else {
        local + 5 * 3600
    }
}

/// "2026-09-10" -> days since the epoch.
pub fn parse_date(text: &str) -> Option<i64> {
    let mut it = text.trim().splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (it.next()??, it.next()??, it.next()??);
    ((1..=12).contains(&m) && (1..=31).contains(&d)).then(|| days_from_civil(y, m, d))
}

/// "20:15" -> (20, 15).
pub fn parse_time(text: &str) -> Option<(i64, i64)> {
    let (h, m) = text.trim().split_once(':')?;
    Some((h.parse().ok()?, m.parse().ok()?))
}

/// "2026-09-08T16:41:00Z" (seconds and the Z optional) -> Unix seconds.
pub fn parse_utc(text: &str) -> Option<i64> {
    let text = text.trim().trim_end_matches('Z');
    let (date, time) = text.split_once('T').unwrap_or((text, "00:00"));
    let days = parse_date(date)?;
    let mut parts = time.split(':').map(|p| p.parse::<i64>().ok());
    let h = parts.next().flatten()?;
    let m = parts.next().flatten().unwrap_or(0);
    let s = parts.next().flatten().unwrap_or(0);
    Some(days * 86_400 + h * 3600 + m * 60 + s)
}

pub fn format_utc(t: i64) -> String {
    let (y, m, d) = civil_from_days(t.div_euclid(86_400));
    let secs = t.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        secs / 3600,
        secs / 60 % 60,
        secs % 60
    )
}

/// The draw time for a week whose first game is on `first_game` (days):
/// 12:00 PM ET on the Tuesday on or before that day.
pub fn draw_time(first_game: i64) -> i64 {
    let back = (weekday(first_game) - 2).rem_euclid(7);
    et_to_utc(first_game - back, 12, 0)
}

/// When a week's results lock: 12:00 PM ET on the first Tuesday after its
/// last game day.
pub fn lock_time(last_game: i64) -> i64 {
    let ahead = (2 - weekday(last_game)).rem_euclid(7);
    let ahead = if ahead == 0 { 7 } else { ahead };
    et_to_utc(last_game + ahead, 12, 0)
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}
