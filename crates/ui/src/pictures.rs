//! Decoded pictures, kept in memory while they are in use.

use std::{cell::RefCell, collections::HashMap, rc::Rc, sync::Arc};

use freephoenix_media::Bitmap;
use gpui_kit::{prelude::*, *};
use image::{Frame, RgbaImage};

use crate::{Bridge, Command, PictureError, PictureId, format, theme::Tokens};

/// Memory for pictures that are not on the screen. GPUI keeps another copy for
/// the graphics card, so they take more than twice as much. What is dropped
/// comes back from the disk.
const MEMORY_LIMIT: usize = 32 * 1024 * 1024;

/// Shared by all views of the main window.
#[derive(Clone)]
pub struct Pictures {
    bridge: Bridge,
    inner: Rc<RefCell<Inner>>,
}

#[derive(Default)]
struct Inner {
    known: HashMap<PictureId, Known>,
    bytes: usize,
    /// Counts the frames, to know what was drawn last.
    frame: u64,
    /// Pixels of the screen per unit of length.
    scale: f32,
}

struct Known {
    look: Look,
    bytes: usize,
    used: u64,
}

#[derive(Clone)]
pub enum Look {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

impl Pictures {
    pub fn new(bridge: Bridge, scale: f32) -> Self {
        Self {
            bridge,
            inner: Rc::new(RefCell::new(Inner {
                scale,
                ..Inner::default()
            })),
        }
    }

    /// Call before anything is drawn.
    pub fn start_frame(&self, scale: f32) {
        let mut inner = self.inner.borrow_mut();
        inner.frame += 1;
        inner.scale = scale;
    }

    /// The picture for a box of this size. Asks for it if it is not here yet.
    pub fn get(&self, url: &str, size: Size<Pixels>) -> Look {
        let mut inner = self.inner.borrow_mut();
        let pixels = |length: Pixels| (f32::from(length) * inner.scale).ceil().max(1.) as u32;
        let id = PictureId {
            url: url.into(),
            width: pixels(size.width),
            height: pixels(size.height),
        };
        let frame = inner.frame;
        if let Some(known) = inner.known.get_mut(&id) {
            known.used = frame;
            return known.look.clone();
        }
        let known = Known {
            look: Look::Loading,
            bytes: 0,
            used: frame,
        };
        inner.known.insert(id.clone(), known);
        self.bridge.send(Command::LoadPicture(id));
        Look::Loading
    }

    pub fn loaded(
        &self,
        id: &PictureId,
        result: Result<Bitmap, PictureError>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let mut inner = self.inner.borrow_mut();
        if matches!(result, Err(PictureError::Dropped)) {
            // Asked for again if it is still visible.
            inner.known.remove(id);
            return;
        }
        let Some(known) = inner.known.get_mut(id) else {
            return;
        };
        let bytes = result.as_ref().map_or(0, |bitmap| bitmap.pixels.len());
        known.look = result
            .ok()
            .and_then(render_image)
            .map_or(Look::Failed, Look::Ready);
        known.bytes = bytes;
        inner.bytes += bytes;
        for image in inner.forget_unused() {
            cx.drop_image(image, Some(window));
        }
    }

    /// Pictures that could not be loaded get another chance.
    pub fn retry_failed(&self) {
        let mut inner = self.inner.borrow_mut();
        inner
            .known
            .retain(|_, known| !matches!(known.look, Look::Failed));
    }

    /// Frees the memory. The graphics card does not notice otherwise.
    pub fn clear(&self, cx: &mut App) {
        let mut inner = self.inner.borrow_mut();
        inner.bytes = 0;
        for (_, known) in inner.known.drain() {
            if let Look::Ready(image) = known.look {
                cx.drop_image(image, None);
            }
        }
    }

    /// A round picture, or the first letters of the name without one.
    pub fn avatar(&self, url: Option<&str>, name: &str, side: Pixels, tokens: &Tokens) -> Div {
        let place = div().size(side).flex_none().rounded_full();
        match url.map(|url| self.get(url, size(side, side))) {
            Some(Look::Ready(image)) => place.child(
                img(image)
                    .size_full()
                    .rounded_full()
                    .object_fit(ObjectFit::Cover),
            ),
            _ => place
                .flex()
                .items_center()
                .justify_center()
                .bg(tokens.colors.selected)
                .text_color(tokens.colors.text)
                .child(format::initials(name)),
        }
    }
}

impl Inner {
    /// Forgets the pictures that were not drawn for the longest time, but none
    /// that is visible now.
    fn forget_unused(&mut self) -> Vec<Arc<RenderImage>> {
        if self.bytes <= MEMORY_LIMIT {
            return Vec::new();
        }
        let mut unused: Vec<_> = self
            .known
            .iter()
            .filter(|(_, known)| known.bytes > 0 && known.used < self.frame)
            .map(|(id, known)| (known.used, id.clone()))
            .collect();
        unused.sort_by_key(|(used, _)| *used);
        let mut images = Vec::new();
        for (_, id) in unused {
            if self.bytes <= MEMORY_LIMIT {
                break;
            }
            if let Some(known) = self.known.remove(&id) {
                self.bytes -= known.bytes;
                if let Look::Ready(image) = known.look {
                    images.push(image);
                }
            }
        }
        images
    }
}

fn render_image(bitmap: Bitmap) -> Option<Arc<RenderImage>> {
    let image = RgbaImage::from_raw(bitmap.width, bitmap.height, bitmap.pixels)?;
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

#[cfg(test)]
mod tests {
    // No `super::*`: GPUI has a `test` of its own.
    use super::{Inner, Known, Look, MEMORY_LIMIT};
    use crate::PictureId;

    #[test]
    fn memory_is_limited_but_visible_pictures_stay() {
        let mut inner = Inner {
            frame: 3,
            ..Inner::default()
        };
        let half = MEMORY_LIMIT / 2;
        for (name, used) in [("old", 1), ("older", 0), ("visible", 3)] {
            let id = PictureId {
                url: name.into(),
                width: 1,
                height: 1,
            };
            let known = Known {
                look: Look::Loading,
                bytes: half,
                used,
            };
            inner.known.insert(id, known);
            inner.bytes += half;
        }
        inner.forget_unused();
        let mut left: Vec<_> = inner.known.keys().map(|id| id.url.to_string()).collect();
        left.sort();
        assert_eq!(left, ["old", "visible"]);
        assert_eq!(inner.bytes, MEMORY_LIMIT);
    }
}
