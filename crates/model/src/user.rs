use serde::{Deserialize, Serialize};

use crate::UserId;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct User {
    pub id: UserId,
    /// The unique name.
    pub name: String,
    /// The name people chose to show, if it differs from the unique one.
    pub global_name: Option<String>,
    pub bot: bool,
    /// The address of the avatar, if there is one.
    pub avatar: Option<String>,
}

impl User {
    pub fn display_name(&self) -> &str {
        self.global_name.as_deref().unwrap_or(&self.name)
    }
}
