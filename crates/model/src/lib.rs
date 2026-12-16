//! Data types shared by every FreePhoenix crate.

mod snowflake;

pub use snowflake::{ParseSnowflakeError, Snowflake};
