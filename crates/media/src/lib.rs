//! Image decoding and the picture cache, later audio, voice and video.
//!
//! Code for one operating system is allowed here and in `freephoenix-platform`
//! only. Everything here blocks: keep it off the interface thread.

mod disk_cache;
mod picture;

pub use disk_cache::{DiskCache, PictureKey};
pub use picture::{Bitmap, DecodeError, decode, to_png};
