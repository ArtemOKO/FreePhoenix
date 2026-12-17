//! Files that wait to be sent with the next message.

use std::{fs, path::PathBuf, sync::Arc};

use freephoenix_media::to_png;
use freephoenix_model::{Permissions, Upload, UploadSource};
use gpui_kit::{
    component::{
        Sizable,
        button::{Button, ButtonVariants},
    },
    prelude::*,
    *,
};

use super::{Feed, Writing, small_note};
use crate::{format, theme::Tokens};

impl Feed {
    pub(super) fn can_attach(&self) -> bool {
        self.can_send()
            && !matches!(self.writing, Writing::Edit { .. } | Writing::Thread(_))
            && !self.shows_threads()
            && self.state.open_channel().is_some_and(|channel| {
                self.state
                    .permissions(channel)
                    .contains(Permissions::ATTACH_FILES)
            })
    }

    pub(super) fn choose_files(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach".into()),
        });
        cx.spawn(async move |this, cx| {
            let Ok(answer) = answer.await else { return };
            let _ = this.update(cx, |this, cx| match answer {
                Ok(Some(paths)) => this.attach_paths(paths, cx),
                Ok(None) => {}
                Err(_) => {
                    this.files_note = Some("The system has no window to choose files.".into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(super) fn attach_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        // More would be refused anyway.
        let paths = paths.into_iter().take(Upload::MAX_COUNT + 1);
        self.attach_later(move || paths.map(look_at).collect(), cx);
    }

    /// Prepares files away from the interface thread.
    fn attach_later(
        &mut self,
        prepare: impl FnOnce() -> Vec<Result<Upload, String>> + Send + 'static,
        cx: &mut Context<Self>,
    ) {
        let channel = self.state.open_channel();
        let files = cx.background_spawn(async move { prepare() });
        cx.spawn(async move |this, cx| {
            let files = files.await;
            let _ = this.update(cx, |this, cx| {
                // The user may have opened another channel meanwhile.
                if this.state.open_channel() == channel {
                    this.attach(files, cx);
                }
            });
        })
        .detach();
    }

    /// Takes files and pictures from the clipboard. `false` leaves the text in
    /// it to the field.
    pub(super) fn paste(&mut self, item: &ClipboardItem, cx: &mut Context<Self>) -> bool {
        if !self.can_attach() {
            return false;
        }
        let mut paths = Vec::new();
        let mut pictures = Vec::new();
        let mut has_text = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::ExternalPaths(list) => paths.extend_from_slice(list.paths()),
                ClipboardEntry::Image(image) => pictures.push(image.clone()),
                ClipboardEntry::String(_) => has_text = true,
            }
        }
        if !paths.is_empty() {
            self.attach_paths(paths, cx);
        } else if !pictures.is_empty() && !has_text {
            self.attach_later(
                move || pictures.iter().map(|image| Ok(pasted(image))).collect(),
                cx,
            );
        } else {
            return false;
        }
        true
    }

    fn attach(&mut self, files: Vec<Result<Upload, String>>, cx: &mut Context<Self>) {
        if !self.can_attach() {
            return;
        }
        let limit = self
            .open_guild()
            .and_then(|guild| self.state.guild(guild))
            .map_or(0, |guild| guild.upload_limit);
        self.files_note = None;
        for file in files {
            let note = match file {
                Ok(file) if file.size > limit => format!(
                    "{} is too large: this server takes up to {}.",
                    file.name,
                    format::file_size(limit)
                ),
                Ok(_) if self.files.len() >= Upload::MAX_COUNT => {
                    format!("One message holds up to {} files.", Upload::MAX_COUNT)
                }
                Ok(file) => {
                    self.files.push(file);
                    continue;
                }
                Err(note) => note,
            };
            self.files_note = Some(note.into());
        }
        cx.notify();
    }

    pub(super) fn render_uploads(&self, tokens: &Tokens, cx: &Context<Self>) -> Option<Div> {
        let is_editing = matches!(self.writing, Writing::Edit { .. });
        if is_editing || (self.files.is_empty() && self.files_note.is_none()) {
            return None;
        }
        let files = self.files.iter().enumerate().map(|(index, file)| {
            div()
                .id(("upload", index))
                .max_w_full()
                .flex()
                .items_center()
                .gap(tokens.spacing.small)
                .pl(tokens.spacing.small)
                .rounded(tokens.radius.control)
                .border_1()
                .border_color(tokens.colors.border)
                .bg(tokens.colors.surface)
                .child(div().min_w_0().truncate().child(file.name.clone()))
                .child(small_note(format::file_size(file.size), tokens).flex_none())
                .child(
                    Button::new("remove")
                        .label("Remove")
                        .ghost()
                        .xsmall()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if index < this.files.len() {
                                this.files.remove(index);
                            }
                            this.files_note = None;
                            cx.notify();
                        })),
                )
        });
        let note = self.files_note.clone().map(|note| {
            div()
                .w_full()
                .text_size(tokens.text.small)
                .text_color(tokens.colors.danger)
                .child(note)
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap(tokens.spacing.small)
                .pb(tokens.spacing.small)
                .children(files)
                .children(note),
        )
    }
}

/// Windows gives pictures as bitmap files. They are large, and Discord shows
/// them as files.
fn pasted(image: &Image) -> Upload {
    let png = (image.format == ImageFormat::Bmp)
        .then(|| to_png(&image.bytes).ok())
        .flatten();
    let (extension, bytes): (_, Arc<[u8]>) = match png {
        Some(png) => (ImageFormat::Png.extension(), png.into()),
        None => (image.format.extension(), image.bytes.as_slice().into()),
    };
    Upload {
        name: format!("picture.{extension}"),
        size: bytes.len() as u64,
        source: UploadSource::Bytes(bytes),
    }
}

/// Reads the disk. Errors are texts for the user.
fn look_at(path: PathBuf) -> Result<Upload, String> {
    let name = match path.file_name() {
        Some(name) => name.to_string_lossy().into_owned(),
        None => path.to_string_lossy().into_owned(),
    };
    match fs::metadata(&path) {
        Ok(data) if data.is_file() => Ok(Upload {
            name,
            size: data.len(),
            source: UploadSource::File(path),
        }),
        Ok(_) => Err(format!("{name} is not a file.")),
        Err(error) => Err(format!("Cannot read {name}: {error}.")),
    }
}
