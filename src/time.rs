//! The few bits of date handling the app needs, without a date library.

use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since 1970, in UTC.
pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// Milliseconds since 1970 as RFC 3339 text in UTC, e.g. `2026-12-23T04:26:40.123Z`.
pub fn iso(ms: i64) -> String {
    const DAY: i64 = 86_400;
    let seconds = ms.div_euclid(1000);
    let millis = ms.rem_euclid(1000);
    let (year, month, day) = civil_from_days(seconds.div_euclid(DAY));
    let time = seconds.rem_euclid(DAY);
    let (hour, minute, second) = (time / 3600, time % 3600 / 60, time % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z")
}

/// Days since 1970-01-01 to (year, month, day). This is Howard Hinnant's `civil_from_days`:
/// <https://howardhinnant.github.io/date_algorithms.html#civil_from_days>
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    // Months counted from March, so that the leap day comes last.
    let mp = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// The time as the member's own clock shows it, without seconds.
#[cfg(windows)]
pub fn local_clock() -> String {
    use windows_sys::Win32::Globalization::{GetTimeFormatEx, TIME_NOSECONDS};
    let mut buffer = [0u16; 64];
    let no_text = std::ptr::null();
    // SAFETY: the buffer and its length belong together. The other arguments may be null.
    let length = unsafe {
        GetTimeFormatEx(no_text, TIME_NOSECONDS, std::ptr::null(), no_text, buffer.as_mut_ptr(), buffer.len() as i32)
    };
    // The length counts the 0 at the end.
    match usize::try_from(length) {
        Ok(length) if length > 1 => String::from_utf16_lossy(&buffer[..length - 1]),
        _ => "now".into(),
    }
}

/// The time in the member's own time zone, without seconds.
#[cfg(target_os = "linux")]
pub fn local_clock() -> String {
    let seconds = now_ms() / 1000;
    // SAFETY: `tm` is plain data, for which all zeros is a valid value. Both pointers are valid during the call, which
    // fills `tm`, or returns null and leaves it as it is.
    let (found, time) = unsafe {
        let mut time: libc::tm = std::mem::zeroed();
        let found = !libc::localtime_r(&raw const seconds, &raw mut time).is_null();
        (found, time)
    };
    if found {
        format!("{:02}:{:02}", time.tm_hour, time.tm_min)
    } else {
        "now".into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_formats_utc() {
        assert_eq!(iso(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso(-1), "1969-12-31T23:59:59.999Z");
        assert_eq!(iso(951_782_400_000), "2000-02-29T00:00:00.000Z");
        assert_eq!(iso(1_798_000_000_123), "2026-12-23T04:26:40.123Z");
    }
}
