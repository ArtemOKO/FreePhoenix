use serde::{Deserialize, Serialize};

use crate::{Channel, GuildId, Permissions, RoleId, UserId};

/// A server. Discord's API calls servers guilds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Guild {
    pub id: GuildId,
    pub name: String,
    pub owner: UserId,
    pub roles: Vec<Role>,
    pub channels: Vec<Channel>,
    /// Roles of the signed-in account, without `@everyone`.
    pub my_roles: Vec<RoleId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Role {
    pub id: RoleId,
    pub name: String,
    pub permissions: Permissions,
}
