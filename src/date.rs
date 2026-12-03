//! Calendar dates as a day number. Days count from 1970-01-01.

use std::fmt;

/// A calendar date (proleptic Gregorian), stored as days since 1970-01-01.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date(pub i64);

fn is_leap(year: i64) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i64, month: i64) -> i64 {
    match month {
        2 => {
            if is_leap(year) {
                29
            } else {
                28
            }
        }
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Day number of a civil date (algorithm of H. Hinnant).
fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let year_of_era = y - era * 400;
    let shifted_month = (month + 9) % 12; // March is 0
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146097 + day_of_era - 719468
}

/// Civil date (year, month, day) of a day number.
fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let day_of_era = z - era * 146097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36524 - day_of_era / 146096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day)
}

impl Date {
    /// Make a date. Return None when the date does not exist.
    pub fn from_ymd(year: i64, month: i64, day: i64) -> Option<Date> {
        if year < 1 || year > 9999 || month < 1 || month > 12 {
            return None;
        }
        if day < 1 || day > days_in_month(year, month) {
            return None;
        }
        Some(Date(days_from_civil(year, month, day)))
    }

    /// Parse "YYYY-MM-DD" (spaces around it are allowed). Return None otherwise.
    pub fn parse(text: &str) -> Option<Date> {
        let text = text.trim();
        let bytes = text.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }
        for (i, b) in bytes.iter().enumerate() {
            if i != 4 && i != 7 && !b.is_ascii_digit() {
                return None;
            }
        }
        let year: i64 = text[0..4].parse().ok()?;
        let month: i64 = text[5..7].parse().ok()?;
        let day: i64 = text[8..10].parse().ok()?;
        Date::from_ymd(year, month, day)
    }

    /// Return the date `days` days later (or earlier when negative).
    pub fn add_days(self, days: i64) -> Date {
        Date(self.0 + days)
    }

    /// Return the number of days from `other` to this date.
    pub fn days_since(self, other: Date) -> i64 {
        self.0 - other.0
    }

    /// Monday is 0 and Sunday is 6.
    pub fn weekday(self) -> i64 {
        (self.0 + 3).rem_euclid(7)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (year, month, day) = civil_from_days(self.0);
        write!(f, "{:04}-{:02}-{:02}", year, month, day)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_epoch() {
        assert_eq!(Date::parse("1970-01-01"), Some(Date(0)));
        for text in ["2026-03-02", "2024-02-29", "2000-02-29", "1999-12-31", "0001-01-01", "9999-12-31"] {
            assert_eq!(Date::parse(text).unwrap().to_string(), text);
        }
    }

    #[test]
    fn rejects_bad_dates() {
        for text in ["2026-02-30", "2026-13-45", "03/01/2026", "2025-02-29", "1900-02-29", "0000-01-01", "2026-3-2", ""] {
            assert_eq!(Date::parse(text), None, "{}", text);
        }
    }

    #[test]
    fn weekday_and_arithmetic() {
        let start = Date::parse("2026-03-02").unwrap();
        assert_eq!(start.weekday(), 0); // Monday
        assert_eq!(start.add_days(5).weekday(), 5); // Saturday
        assert_eq!(start.add_days(30).to_string(), "2026-04-01");
        let old = Date::parse("2025-01-01").unwrap();
        assert_eq!(start.days_since(old), 425);
    }
}
