use std::{fmt, num::NonZeroU64, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize, Serializer, de};

/// Milliseconds between the Unix epoch and the first second of 2015, the
/// epoch Discord counts its identifiers from.
const DISCORD_EPOCH_MS: u64 = 1_420_070_400_000;

/// A Discord identifier: a non-zero 64-bit number that contains its creation
/// time.
///
/// Discord sends identifiers as JSON strings, because JavaScript numbers lose
/// precision above 2^53, so this type reads and writes strings.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Snowflake(NonZeroU64);

/// The text is not a non-zero unsigned 64-bit decimal number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParseSnowflakeError;

impl Snowflake {
    /// Returns `None` for zero, which is never a valid identifier.
    pub const fn new(value: u64) -> Option<Self> {
        match NonZeroU64::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }

    pub const fn into_nonzero(self) -> NonZeroU64 {
        self.0
    }

    /// Creation time in milliseconds since the Unix epoch.
    pub const fn created_at_ms(self) -> u64 {
        (self.0.get() >> 22) + DISCORD_EPOCH_MS
    }
}

impl From<NonZeroU64> for Snowflake {
    fn from(value: NonZeroU64) -> Self {
        Self(value)
    }
}

impl fmt::Display for Snowflake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl fmt::Debug for Snowflake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Snowflake({})", self.0)
    }
}

impl fmt::Display for ParseSnowflakeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("expected a non-zero unsigned 64-bit decimal number")
    }
}

impl std::error::Error for ParseSnowflakeError {}

impl FromStr for Snowflake {
    type Err = ParseSnowflakeError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        // `u64::from_str` accepts a leading plus sign, Discord never sends one.
        if text.starts_with('+') {
            return Err(ParseSnowflakeError);
        }
        text.parse().map(Self).map_err(|_| ParseSnowflakeError)
    }
}

impl Serialize for Snowflake {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(self)
    }
}

impl<'de> Deserialize<'de> for Snowflake {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Visitor;

        impl de::Visitor<'_> for Visitor {
            type Value = Snowflake;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a Discord identifier as a string")
            }

            fn visit_str<E: de::Error>(self, text: &str) -> Result<Snowflake, E> {
                text.parse().map_err(E::custom)
            }
        }

        deserializer.deserialize_str(Visitor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creation_time_matches_discord_documentation_example() {
        let id: Snowflake = "175928847299117063".parse().unwrap();
        assert_eq!(id.created_at_ms(), 1_462_015_105_796);
    }

    #[test]
    fn rejects_invalid_text() {
        for text in ["", "0", "-1", "+1", "abc", "1.5", "18446744073709551616"] {
            assert_eq!(
                text.parse::<Snowflake>(),
                Err(ParseSnowflakeError),
                "{text}"
            );
        }
    }

    #[test]
    fn json_round_trip_uses_strings() {
        let json = "\"18446744073709551615\"";
        let id: Snowflake = serde_json::from_str(json).unwrap();
        assert_eq!(id.get(), u64::MAX);
        assert_eq!(serde_json::to_string(&id).unwrap(), json);
        assert!(serde_json::from_str::<Snowflake>("123").is_err());
    }
}
