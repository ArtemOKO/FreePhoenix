//! Pictures, files and embeds.

use std::{fmt, path::PathBuf, sync::Arc};

use serde::{Deserialize, Serialize};

/// An image on Discord's servers. Pictures from other sites come through
/// Discord's proxy, so that the sites do not learn who looks at them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Picture {
    pub url: String,
    pub width: u32,
    pub height: u32,
    pub kind: PictureKind,
}

impl Picture {
    /// The size that fits into a box without stretching or enlarging.
    pub fn fit(&self, max_width: f32, max_height: f32) -> (f32, f32) {
        let (width, height) = (self.width.max(1) as f32, self.height.max(1) as f32);
        let scale = (max_width / width).min(max_height / height).min(1.);
        (
            (width * scale).round().max(1.),
            (height * scale).round().max(1.),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PictureKind {
    Still,
    /// Only the first frame is shown.
    Animated,
    /// One frame of a video.
    Video,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attachment {
    pub file_name: String,
    pub size: u64,
    /// The original file.
    pub url: String,
    /// What the author wrote about it for people who cannot see it.
    pub description: Option<String>,
    /// Set when Discord can show the file as a picture.
    pub picture: Option<Picture>,
    /// Covered until it is clicked.
    pub spoiler: bool,
}

/// A card under a message: the preview of a link, or made by a bot.
///
/// All addresses start with `http://` or `https://`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Embed {
    /// Just a picture, without a card around it.
    pub is_picture: bool,
    pub url: Option<String>,
    /// The name of the site.
    pub provider: Option<String>,
    pub author: Option<EmbedLine>,
    pub title: Option<String>,
    /// With markdown, like the field values.
    pub description: Option<String>,
    /// Red, green and blue.
    pub color: Option<u32>,
    pub fields: Vec<EmbedField>,
    pub picture: Option<Picture>,
    /// A small picture in the corner.
    pub thumbnail: Option<Picture>,
    pub footer: Option<EmbedLine>,
    pub sent_at_ms: Option<i64>,
}

/// The author or the footer of an embed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbedLine {
    pub text: String,
    pub url: Option<String>,
    /// The address of a small square picture.
    pub icon: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EmbedField {
    pub name: String,
    pub value: String,
    /// May stand in a row with others.
    pub inline: bool,
}

/// A file that the user wants to send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Upload {
    pub name: String,
    pub size: u64,
    pub source: UploadSource,
}

impl Upload {
    /// The most files in one message.
    pub const MAX_COUNT: usize = 10;
}

#[derive(Clone, PartialEq, Eq)]
pub enum UploadSource {
    File(PathBuf),
    /// Something from the clipboard.
    Bytes(Arc<[u8]>),
}

impl fmt::Debug for UploadSource {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(_) => formatter.write_str("File"),
            Self::Bytes(bytes) => write!(formatter, "Bytes({})", bytes.len()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_shrink_but_never_grow() {
        let fit = |width, height| {
            Picture {
                url: String::new(),
                width,
                height,
                kind: PictureKind::Still,
            }
            .fit(400., 300.)
        };
        assert_eq!(fit(800, 300), (400., 150.));
        assert_eq!(fit(300, 600), (150., 300.));
        assert_eq!(fit(20, 10), (20., 10.));
        assert_eq!(fit(100_000, 10), (400., 1.));
        assert_eq!(fit(0, 0), (1., 1.));
    }
}
