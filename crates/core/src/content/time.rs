use chrono::{DateTime, Datelike, Local, TimeZone};

/// Such as `Mon, Dec 28, 2026, 5:33 PM`, in the time zone of this device.
pub fn local_time(seconds: i64) -> String {
    format(seconds, &Local, "%a, %b %-d, %Y, %-I:%M %p")
}

/// Such as `5:33 PM`.
pub fn local_clock(seconds: i64) -> String {
    format(seconds, &Local, "%-I:%M %p")
}

/// Such as `Dec 28 17:33`, for names.
pub(crate) fn local_short(seconds: i64) -> String {
    format(seconds, &Local, "%b %-d %H:%M")
}

/// `Today`, `Yesterday`, `Tomorrow`, or a date with the year if it is another one.
pub fn local_day(seconds: i64) -> String {
    day(seconds, Local::now().timestamp(), &Local)
}

fn day<Z: TimeZone<Offset: std::fmt::Display>>(seconds: i64, now: i64, zone: &Z) -> String {
    let date = |seconds| {
        let time = DateTime::from_timestamp(seconds, 0)?;
        Some(time.with_timezone(zone).date_naive())
    };
    let (Some(then), Some(today)) = (date(seconds), date(now)) else {
        return seconds.to_string();
    };
    match (today - then).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        -1 => "Tomorrow".into(),
        _ if then.year() == today.year() => then.format("%A, %B %-d").to_string(),
        _ => then.format("%B %-d, %Y").to_string(),
    }
}

fn format<Z: TimeZone<Offset: std::fmt::Display>>(seconds: i64, zone: &Z, how: &str) -> String {
    match DateTime::from_timestamp(seconds, 0) {
        Some(time) => time.with_timezone(zone).format(how).to_string(),
        None => seconds.to_string(),
    }
}

#[test]
fn in_the_zone_of_the_reader() {
    let zone = chrono::FixedOffset::east_opt(7 * 3600).unwrap();
    let text = |seconds| format(seconds, &zone, "%a, %b %-d, %Y, %-I:%M %p");
    assert_eq!(text(1_798_453_980), "Mon, Dec 28, 2026, 5:33 PM");
    assert_eq!(text(0), "Thu, Jan 1, 1970, 7:00 AM");
    assert_eq!(text(i64::MAX), i64::MAX.to_string());

    let now = 1_798_453_980;
    let day = |seconds| day(seconds, now, &zone);
    // midnight is at 17:00 UTC
    let midnight = now - (17 * 3600 + 33 * 60);
    assert_eq!(day(midnight), "Today");
    assert_eq!(day(midnight - 1), "Yesterday");
    assert_eq!(day(midnight + 86_400), "Tomorrow");
    assert_eq!(day(midnight + 2 * 86_400), "Wednesday, December 30");
    assert_eq!(day(midnight - 86_401), "Saturday, December 26");
    assert_eq!(day(0), "January 1, 1970");
}
