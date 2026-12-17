use serde::{Deserialize, Serialize};

use crate::{Channel, Emoji, GuildId, Permissions, RoleId, User, UserId};

/// A server. Discord's API calls servers guilds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guild {
    pub id: GuildId,
    pub name: String,
    pub owner: UserId,
    /// The address of the icon, if there is one.
    pub icon: Option<String>,
    /// The biggest file that can be sent here, in bytes.
    pub upload_limit: u64,
    pub roles: Vec<Role>,
    pub channels: Vec<Channel>,
    /// Roles of the signed-in account, without `@everyone`.
    pub my_roles: Vec<RoleId>,
    /// The ones that everyone on the server may use.
    pub emojis: Vec<Emoji>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    pub id: RoleId,
    pub name: String,
    pub permissions: Permissions,
    /// Everybody may mention it.
    pub mentionable: bool,
}

/// Somebody on a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub user: User,
    pub nick: Option<String>,
}

impl Member {
    pub fn display_name(&self) -> &str {
        self.nick
            .as_deref()
            .unwrap_or_else(|| self.user.display_name())
    }
}
