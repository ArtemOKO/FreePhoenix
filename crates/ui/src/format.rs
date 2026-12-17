//! Small texts derived from data.

use jiff::{Timestamp, ZonedDateTime, civil::Date, tz::TimeZone};

pub fn local_time(milliseconds: i64, zone: &TimeZone) -> ZonedDateTime {
    Timestamp::from_millisecond(milliseconds)
        .unwrap_or_default()
        .to_zoned_datetime(zone.clone())
}

pub fn clock(time: &ZonedDateTime) -> String {
    time.strftime("%H:%M").to_string()
}

pub fn day(date: Date, today: Date) -> String {
    if date == today {
        "Today".to_owned()
    } else if date.tomorrow().is_ok_and(|next| next == today) {
        "Yesterday".to_owned()
    } else {
        date.strftime("%-d %B %Y").to_string()
    }
}

/// A time inside a message, in the format that its author chose. The letters
/// are Discord's.
pub fn discord_time(seconds: i64, format: char, zone: &TimeZone) -> String {
    let Ok(time) = Timestamp::from_second(seconds) else {
        return "invalid date".to_owned();
    };
    if format == 'R' {
        return relative(seconds, Timestamp::now().as_second());
    }
    let pattern = match format {
        't' => "%H:%M",
        'T' => "%H:%M:%S",
        'd' => "%d.%m.%Y",
        'D' => "%-d %B %Y",
        'F' => "%A, %-d %B %Y %H:%M",
        _ => "%-d %B %Y %H:%M",
    };
    time.to_zoned_datetime(zone.clone())
        .strftime(pattern)
        .to_string()
}

/// How long ago something was.
pub fn ago(milliseconds: i64) -> String {
    relative(milliseconds / 1000, Timestamp::now().as_second())
}

pub fn count(count: u32, unit: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {unit}{plural}")
}

fn relative(seconds: i64, now: i64) -> String {
    let difference = seconds.saturating_sub(now);
    let size = difference.unsigned_abs();
    let (count, unit) = match size {
        0..60 => (size, "second"),
        60..3_600 => (size / 60, "minute"),
        3_600..86_400 => (size / 3_600, "hour"),
        86_400..2_592_000 => (size / 86_400, "day"),
        2_592_000..31_536_000 => (size / 2_592_000, "month"),
        _ => (size / 31_536_000, "year"),
    };
    let plural = if count == 1 { "" } else { "s" };
    if difference < 0 {
        format!("{count} {unit}{plural} ago")
    } else {
        format!("in {count} {unit}{plural}")
    }
}

/// Up to two letters that stand for a picture.
pub fn initials(name: &str) -> String {
    name.split(|symbol: char| !symbol.is_alphanumeric())
        .filter_map(|word| word.chars().next())
        .take(2)
        .flat_map(char::to_uppercase)
        .collect()
}

pub fn file_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut size = bytes as f64 / 1024.;
    let mut unit = 0;
    while size >= 1024. && unit + 1 < UNITS.len() {
        size /= 1024.;
        unit += 1;
    }
    format!("{size:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn days_have_short_names_when_close() {
        let today = date(2026, 1, 1);
        assert_eq!(day(today, today), "Today");
        assert_eq!(day(date(2025, 12, 31), today), "Yesterday");
        assert_eq!(day(date(2025, 12, 3), today), "3 December 2025");
    }

    #[test]
    fn times_in_messages() {
        let time = |format| discord_time(1_618_935_630, format, &TimeZone::UTC);
        assert_eq!(time('t'), "16:20");
        assert_eq!(time('T'), "16:20:30");
        assert_eq!(time('d'), "20.04.2021");
        assert_eq!(time('f'), "20 April 2021 16:20");
        assert_eq!(time('F'), "Tuesday, 20 April 2021 16:20");
        assert_eq!(discord_time(i64::MAX, 'f', &TimeZone::UTC), "invalid date");
        assert_eq!(relative(0, 60), "1 minute ago");
        assert_eq!(relative(7_200, 0), "in 2 hours");
        assert_eq!(relative(i64::MIN, i64::MAX), "292471208677 years ago");
    }

    #[test]
    fn initials_of_names() {
        assert_eq!(initials("Test server"), "TS");
        assert_eq!(initials("мой новый сервер"), "МН");
        assert_eq!(initials("🔥 fire"), "F");
        assert_eq!(initials("🔥"), "");
    }

    #[test]
    fn file_sizes() {
        assert_eq!(file_size(999), "999 B");
        assert_eq!(file_size(1536), "1.5 KB");
        assert_eq!(file_size(5 << 40), "5.0 TB");
        assert_eq!(file_size(u64::MAX), "16777216.0 TB");
    }
}
