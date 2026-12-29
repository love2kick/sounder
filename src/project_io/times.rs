//! Dates and times for file names and for people.

use std::time::SystemTime;

/// Give the year, month and day of a count of days since 1970-01-01 (the
/// civil calendar algorithm of Howard Hinnant).
pub(super) fn civil_date(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

/// Give the count of days since 1970-01-01 of a date, the reverse of [`civil_date`]. `None`: no
/// such date.
pub(super) fn days_of(year: u64, month: u64, day: u64) -> Option<u64> {
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = if month <= 2 { year - 1 } else { year };
    let (era, yoe) = (y / 400, y % 400);
    let doy = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146_097 + doe).checked_sub(719_468)
}

/// Give the number of the local day of a time in seconds since 1970-01-01 (UTC): two times of
/// the same day have the same number, and the next day has the next number.
pub(super) fn local_day(seconds: u64) -> u64 {
    let (year, month, day, ..) = local_date(seconds);
    days_of(year, month, day).unwrap_or(0)
}

/// Give a time in seconds since 1970-01-01 (UTC) for people, in the time zone of the
/// computer: "24 Dec, 23:10". A time in another year than now has its year.
pub fn local_time_text(seconds: u64) -> String {
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    time_text(local_date(seconds), local_date(now).0)
}

/// Give the line about the last work, for example "Last work (24 Dec, 23:10): Move clip".
pub fn last_work_text(last: &sounder_model::LastEdits) -> String {
    let time = local_time_text(last.time);
    format!("Last work ({time}): {}", last.names.join(" · "))
}

/// Give a date (year, month and day) and a time (hour and minute) for people. The year
/// shows only if it is not `this_year`.
pub(super) fn time_text(
    (year, month, day, hour, minute): (u64, u64, u64, u64, u64),
    this_year: u64,
) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let name = MONTHS[(month.clamp(1, 12) - 1) as usize];
    let year = if year == this_year {
        String::new()
    } else {
        format!(" {year}")
    };
    format!("{day} {name}{year}, {hour:02}:{minute:02}")
}

/// Give the local year, month, day, hour and minute of a time in seconds since
/// 1970-01-01 (UTC). Without a time zone of the system it is UTC.
pub(super) fn local_date(seconds: u64) -> (u64, u64, u64, u64, u64) {
    #[cfg(unix)]
    if let Ok(time) = libc::time_t::try_from(seconds) {
        // SAFETY: all fields of `tm` are numbers or a pointer: zero is a correct value.
        let mut date: libc::tm = unsafe { std::mem::zeroed() };
        // SAFETY: both pointers are valid during the call, which keeps none of them.
        let done = unsafe { libc::localtime_r(&raw const time, &raw mut date) };
        if !done.is_null() {
            let number = |value: i32| u64::try_from(value).unwrap_or(0);
            return (
                number(date.tm_year + 1900),
                number(date.tm_mon + 1),
                number(date.tm_mday),
                number(date.tm_hour),
                number(date.tm_min),
            );
        }
    }
    // A damaged file can have any number.
    let seconds = seconds.min(253_402_300_799);
    let (year, month, day) = civil_date(seconds / 86_400);
    let rest = seconds % 86_400;
    (year, month, day, rest / 3_600, rest % 3_600 / 60)
}
