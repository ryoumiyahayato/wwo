pub(crate) fn year_start_day(year: i64) -> i64 {
    let previous = year - 1;
    previous * 365 + previous / 4 - previous / 100 + previous / 400
}

pub fn month_length(year: i32, month: u32) -> u32 {
    match month {
        2 => 28 + u32::from(year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)),
        4 | 6 | 9 | 11 => 30,
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        _ => 0,
    }
}

/// Civil date shared by the formal clock and daily physical models.
/// Day zero is 1900-01-01 (Monday). Gregorian dates repeat every 400 years.
pub(crate) fn date_at_day(days: i64) -> (i64, u32, u32) {
    const DAYS_PER_CYCLE: i64 = 146_097;
    let cycle = days.div_euclid(DAYS_PER_CYCLE);
    let mut remaining = days.rem_euclid(DAYS_PER_CYCLE);
    // Dividing by the longest year cannot skip past the requested date.
    let mut year = 1900 + (remaining / 366) as i32;
    remaining -= year_start_day(i64::from(year)) - year_start_day(1900);
    loop {
        let length = 365 + i64::from(month_length(year, 2) - 28);
        if remaining < length { break; }
        remaining -= length;
        year += 1;
    }
    let mut month = 1;
    loop {
        let length = i64::from(month_length(year, month));
        if remaining < length { break; }
        remaining -= length;
        month += 1;
    }
    (i64::from(year) + cycle * 400, month, remaining as u32 + 1)
}
