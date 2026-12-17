use std::fmt;

use serde::{Deserialize, Serialize};

use crate::Snowflake;

/// Makes one identifier type per kind of object, so that a channel can never
/// be passed where a server is expected.
macro_rules! ids {
    ($($(#[$doc:meta])* $name:ident),* $(,)?) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub Snowflake);

        impl $name {
            /// Returns `None` for zero, which is never a valid identifier.
            pub const fn new(value: u64) -> Option<Self> {
                match Snowflake::new(value) {
                    Some(value) => Some(Self(value)),
                    None => None,
                }
            }

            pub const fn get(self) -> u64 {
                self.0.get()
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.0)
            }
        }
    )*};
}

ids! {
    UserId,
    GuildId,
    ChannelId,
    /// Message identifiers grow with time, so their order is the order of the
    /// messages in a channel.
    MessageId,
    RoleId,
    EmojiId,
}

impl GuildId {
    /// The `@everyone` role has the identifier of its server.
    pub const fn everyone_role(self) -> RoleId {
        RoleId(self.0)
    }
}
