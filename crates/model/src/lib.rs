//! Data types shared by every FreePhoenix crate.
//!
//! They hold what the client uses, not everything Discord sends, and they do
//! not depend on how the data arrives. All of them can be stored in the cache.

mod channel;
mod event;
mod guild;
mod id;
pub mod markup;
mod media;
mod message;
mod permissions;
mod snowflake;
mod user;

pub use channel::{Channel, ChannelKind, Overwrite, OverwriteTarget};
pub use event::{Connection, Event};
pub use guild::{Guild, Role};
pub use id::{ChannelId, GuildId, MessageId, RoleId, UserId};
pub use media::{
    Attachment, Embed, EmbedField, EmbedLine, Picture, PictureKind, Upload, UploadSource,
};
pub use message::{Mention, Message, MessageKind, Reply, ReplyPreview};
pub use permissions::Permissions;
pub use snowflake::{ParseSnowflakeError, Snowflake};
pub use user::User;
