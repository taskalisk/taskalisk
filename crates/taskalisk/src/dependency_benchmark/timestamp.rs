//! Validated RFC 3339 UTC second-precision timestamps (`YYYY-MM-DDTHH:MM:SSZ`).
//!
//! This module owns deterministic parsing and total chronological ordering of
//! UTC timestamps without external calendar crates or ambient timezone access.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// Validated UTC instant at one-second resolution (`YYYY-MM-DDTHH:MM:SSZ`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UtcTimestamp {
    year: u16,
    month: u8,
    day: u8,
    hour: u8,
    minute: u8,
    second: u8,
}

/// Failure when parsing an RFC 3339 UTC second-precision timestamp.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TimestampParseError {
    /// Input length or literal separators (`-`, `T`, `:`, `Z`) did not match `YYYY-MM-DDTHH:MM:SSZ`.
    InvalidFormat {
        /// Observed raw input bounded to 64 characters for diagnostics.
        observed: String,
    },
    /// Calendar month, day, or time component fell outside valid Gregorian UTC ranges.
    ComponentOutOfRange {
        /// Name of the invalid component (`month`, `day`, `hour`, `minute`, `second`).
        component: &'static str,
        /// Observed numeric value.
        value: u16,
    },
}

impl fmt::Display for TimestampParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat { observed } => {
                write!(
                    f,
                    "expected UTC timestamp YYYY-MM-DDTHH:MM:SSZ, observed {observed:?}"
                )
            }
            Self::ComponentOutOfRange { component, value } => {
                write!(f, "timestamp component {component} out of range: {value}")
            }
        }
    }
}

impl std::error::Error for TimestampParseError {}

impl UtcTimestamp {
    /// Parses and validates an exact 20-byte `YYYY-MM-DDTHH:MM:SSZ` timestamp.
    ///
    /// # Errors
    ///
    /// Returns [`TimestampParseError`] when the format is not `YYYY-MM-DDTHH:MM:SSZ`
    /// or any date/time field falls outside Gregorian UTC bounds.
    pub fn parse(raw: &str) -> Result<Self, TimestampParseError> {
        let bytes = raw.as_bytes();
        let invalid = || TimestampParseError::InvalidFormat {
            observed: raw.chars().take(64).collect(),
        };
        if bytes.len() != 20 {
            return Err(invalid());
        }
        if bytes.get(4) != Some(&b'-')
            || bytes.get(7) != Some(&b'-')
            || bytes.get(10) != Some(&b'T')
            || bytes.get(13) != Some(&b':')
            || bytes.get(16) != Some(&b':')
            || bytes.get(19) != Some(&b'Z')
        {
            return Err(invalid());
        }

        let year = parse_four_digits(bytes, 0).ok_or_else(invalid)?;
        let month = parse_two_digits(bytes, 5).ok_or_else(invalid)?;
        let day = parse_two_digits(bytes, 8).ok_or_else(invalid)?;
        let hour = parse_two_digits(bytes, 11).ok_or_else(invalid)?;
        let minute = parse_two_digits(bytes, 14).ok_or_else(invalid)?;
        let second = parse_two_digits(bytes, 17).ok_or_else(invalid)?;

        if !(1..=12).contains(&month) {
            return Err(TimestampParseError::ComponentOutOfRange {
                component: "month",
                value: u16::from(month),
            });
        }
        let max_day = days_in_month(year, month);
        if day < 1 || day > max_day {
            return Err(TimestampParseError::ComponentOutOfRange {
                component: "day",
                value: u16::from(day),
            });
        }
        if hour > 23 {
            return Err(TimestampParseError::ComponentOutOfRange {
                component: "hour",
                value: u16::from(hour),
            });
        }
        if minute > 59 {
            return Err(TimestampParseError::ComponentOutOfRange {
                component: "minute",
                value: u16::from(minute),
            });
        }
        if second > 59 {
            return Err(TimestampParseError::ComponentOutOfRange {
                component: "second",
                value: u16::from(second),
            });
        }

        Ok(Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        })
    }
}

impl fmt::Display for UtcTimestamp {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

impl Serialize for UtcTimestamp {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for UtcTimestamp {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

fn digit(bytes: &[u8], index: usize) -> Option<u8> {
    let byte = *bytes.get(index)?;
    if byte.is_ascii_digit() {
        Some(byte - b'0')
    } else {
        None
    }
}

fn parse_two_digits(bytes: &[u8], start: usize) -> Option<u8> {
    let tens = digit(bytes, start)?;
    let ones = digit(bytes, start.checked_add(1)?)?;
    tens.checked_mul(10)?.checked_add(ones)
}

fn parse_four_digits(bytes: &[u8], start: usize) -> Option<u16> {
    let hi = u16::from(parse_two_digits(bytes, start)?);
    let lo = u16::from(parse_two_digits(bytes, start.checked_add(2)?)?);
    hi.checked_mul(100)?.checked_add(lo)
}

const fn is_leap_year(year: u16) -> bool {
    (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
}

const fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::{TimestampParseError, UtcTimestamp};

    #[test]
    fn chronological_ordering_and_round_trip_formatting_hold() {
        let earlier = UtcTimestamp::parse("2026-12-03T17:15:51Z").unwrap();
        let later = UtcTimestamp::parse("2026-12-03T17:15:52Z").unwrap();
        assert!(earlier < later);
        assert_eq!(earlier.to_string(), "2026-12-03T17:15:51Z");
    }

    #[test]
    fn calendar_validation_enforces_leap_year_and_utc_suffix() {
        // 2024 is a leap year; 2026 is not.
        assert!(UtcTimestamp::parse("2024-02-29T23:59:59Z").is_ok());
        assert_eq!(
            UtcTimestamp::parse("2026-02-29T00:00:00Z"),
            Err(TimestampParseError::ComponentOutOfRange {
                component: "day",
                value: 29,
            })
        );
        assert!(matches!(
            UtcTimestamp::parse("2026-12-03T17:15:51+00:00"),
            Err(TimestampParseError::InvalidFormat { .. })
        ));
    }
}
