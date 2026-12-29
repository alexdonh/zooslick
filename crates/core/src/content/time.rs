use chrono::{DateTime, Local, TimeZone};

/// Such as `Mon, Dec 28, 2026, 5:33 PM`, in the time zone of this device.
pub fn local_time(seconds: i64) -> String {
    format(seconds, &Local)
}

fn format<Z: TimeZone<Offset: std::fmt::Display>>(seconds: i64, zone: &Z) -> String {
    match DateTime::from_timestamp(seconds, 0) {
        Some(time) => time
            .with_timezone(zone)
            .format("%a, %b %-d, %Y, %-I:%M %p")
            .to_string(),
        None => seconds.to_string(),
    }
}

#[test]
fn in_the_zone_of_the_reader() {
    let zone = chrono::FixedOffset::east_opt(7 * 3600).unwrap();
    let text = |seconds| format(seconds, &zone);
    assert_eq!(text(1_798_453_980), "Mon, Dec 28, 2026, 5:33 PM");
    assert_eq!(text(0), "Thu, Jan 1, 1970, 7:00 AM");
    assert_eq!(text(i64::MAX), i64::MAX.to_string());
}
