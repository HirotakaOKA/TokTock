use anyhow::{Context, Result};
use jiff::{SignedDuration as Duration, Timestamp, ZonedDateTime, civil::Date, tz::TimeZone};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::{fmt, str::FromStr};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Zone(TimeZone);

impl FromStr for Zone {
    type Err = &'static str;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        let zone = TimeZone::get(name).map_err(|_| "unknown IANA time zone")?;
        zone.iana_name().ok_or("expected an IANA time zone")?;
        Ok(Self(zone))
    }
}

impl fmt::Display for Zone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0.iana_name().expect("validated IANA name"))
    }
}

impl Serialize for Zone {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Zone {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(serde::de::Error::custom)
    }
}

impl Zone {
    pub(crate) fn local(&self, t: Timestamp) -> ZonedDateTime {
        t.to_zoned_datetime(self.0.clone())
    }

    pub(crate) fn start_of_day(&self, date: Date) -> Result<Timestamp> {
        Ok(date.to_zoned_datetime(self.0.clone())?.timestamp())
    }

    pub(crate) fn start_at(&self, date: Date, hour: u8) -> Result<Timestamp> {
        if hour == 0 {
            return self.start_of_day(date);
        }
        let requested: jiff::civil::DateTime = format!("{date}T{hour:02}:00:00")
            .parse()
            .context("invalid local start")?;
        let resolved = requested.to_zoned_datetime(self.0.clone())?;
        let actual = self.0.to_datetime(resolved.timestamp());
        if actual == requested {
            return Ok(resolved.timestamp());
        }
        let transition = if actual > requested {
            let lower = resolved
                .timestamp()
                .checked_add(-Duration::from_hours(48))
                .context("local start out of range")?;
            self.0
                .following(lower)
                .take_while(|transition| transition.timestamp() <= resolved.timestamp())
                .last()
        } else {
            self.0.following(resolved.timestamp()).next()
        }
        .context("missing time-zone transition")?;
        Ok(transition.timestamp())
    }

    pub(crate) fn elapsed_hour(&self, t: Timestamp) -> Duration {
        let local = self.0.to_datetime(t);
        Duration::from_secs(i64::from(local.minute()) * 60 + i64::from(local.second()))
            + Duration::from_nanos(local.subsec_nanosecond().into())
    }

    pub(crate) fn next_hour(&self, start: Timestamp) -> Result<Timestamp> {
        let end = start
            .checked_add(Duration::from_hours(1) - self.elapsed_hour(start))
            .context("hour out of range")?;
        let offset = self.0.to_offset(start);
        Ok(self
            .0
            .following(start)
            .take_while(|t| t.timestamp() < end)
            .find(|t| t.offset() != offset)
            .map_or(end, |t| t.timestamp()))
    }
}

pub fn timestamp(value: &str) -> Result<Timestamp, &'static str> {
    const INVALID: &str = "expected RFC 3339 timestamp with UTC offset";
    let b = value.as_bytes();
    if b.len() < 20
        || b[4] != b'-'
        || b[7] != b'-'
        || !matches!(b[10], b'T' | b't' | b' ')
        || b[13] != b':'
        || b[16] != b':'
    {
        return Err(INVALID);
    }
    let offset = match b {
        [.., b'Z' | b'z'] => b.len() - 1,
        [.., b'+' | b'-', tens, ones, b':', _, _] if (*tens, *ones) <= (b'2', b'3') => b.len() - 6,
        _ => return Err(INVALID),
    };
    if offset != 19
        && (offset < 21 || b[19] != b'.' || !b[20..offset].iter().all(u8::is_ascii_digit))
    {
        return Err(INVALID);
    }
    let trimmed;
    let input = if offset > 29 {
        trimmed = format!(
            "{}{}",
            value.get(..29).ok_or(INVALID)?,
            value.get(offset..).ok_or(INVALID)?
        );
        &trimmed
    } else {
        value
    };
    let parsed: Timestamp = input.parse().map_err(|_| INVALID)?;
    if &b[17..19] == b"60" {
        return parsed
            .checked_add(Duration::from_secs(1))
            .map_err(|_| INVALID);
    }
    Ok(parsed)
}

pub(crate) fn floor_ms(time: Timestamp) -> i64 {
    time.as_nanosecond().div_euclid(1_000_000) as i64
}

pub(crate) fn ceil_ms(time: Timestamp) -> i64 {
    -(-time.as_nanosecond()).div_euclid(1_000_000) as i64
}

pub(crate) fn from_ms(ms: i64) -> Option<Timestamp> {
    Timestamp::from_millisecond(ms).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_accept_offsets_and_complete_clock_times() {
        let epoch = Timestamp::UNIX_EPOCH;
        for value in [
            "1970-01-01T00:00:00Z",
            "1970-01-01t00:00:00z",
            "1970-01-01 09:00:00+09:00",
            "1969-12-31T18:30:00-05:30",
            "1969-12-31T23:59:60Z",
            "1970-01-01T00:00:00.000000000123+00:00",
        ] {
            assert_eq!(timestamp(value).unwrap(), epoch, "{value}");
        }
        for value in [
            "1970-01-01T00:00Z",
            "1970-01-01T00:00:00",
            "1970-01-01T00:00:00+09",
            "1970-01-01T00:00:00+24:00",
            "1970-01-01T00:00:00+01:60",
            "1970-02-29T00:00:00Z",
            "1970-01-01T00:00:00.Z",
            "1970-01-01T00:00:00.00123Z[UTC]",
            "1970-01-01T00:00:00+09:00[Asia/Tokyo]",
            "1970-01-01T00:00:00.000000000あZ",
        ] {
            assert!(timestamp(value).is_err(), "{value}");
        }
    }

    #[test]
    fn millisecond_boundaries_are_signed_and_half_open() {
        for n in [-1_000_001, -1_000_000, -1, 0, 1, 1_000_000, 1_000_001] {
            let t = Timestamp::from_nanosecond(n).unwrap();
            let lower = from_ms(floor_ms(t)).unwrap();
            let upper = from_ms(ceil_ms(t)).unwrap();
            assert!(lower <= t && t <= upper);
            let ms = Duration::from_millis(1);
            assert!(lower + ms > t && upper - ms < t);
        }
    }

    #[test]
    fn settings_round_trip_named_zones_only() {
        for name in ["Asia/Tokyo", "UTC", "Etc/UTC", "US/Eastern"] {
            let zone: Zone = name.parse().unwrap();
            let encoded = serde_json::to_string(&zone).unwrap();
            assert_eq!(encoded, format!("\"{name}\""));
            assert_eq!(serde_json::from_str::<Zone>(&encoded).unwrap(), zone);
        }
        for name in ["Etc/Unknown", "../UTC", "+09:00", "", "UTC[Asia/Tokyo]"] {
            assert!(name.parse::<Zone>().is_err(), "{name}");
        }
    }
}
