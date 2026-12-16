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
