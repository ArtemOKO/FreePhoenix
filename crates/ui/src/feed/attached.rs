//! Pictures, files and embeds under the text of a message.

use freephoenix_model::{Attachment, Embed, EmbedLine, Message, Picture, PictureKind, Sticker};
use gpui_kit::{component::tooltip::Tooltip, prelude::*, *};

use super::{Feed, OpenPicture, small_note};
use crate::{format, pictures::Look, theme::Tokens};

/// Spoilers are numbered in every text. This keeps the texts of one message
/// apart.
const SPOILERS_PER_TEXT: u32 = 1_000;

/// Discord shows up to 25 fields.
const TEXTS_PER_EMBED: u32 = 32;

impl Feed {
    pub(super) fn render_attachments(
        &self,
        message: &Message,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if message.attachments.is_empty() {
            return None;
        }
        let files = message.attachments.iter().enumerate().map(|(index, file)| {
            let is_hidden = file.spoiler && !self.revealed_files.contains(&(message.id, index));
            if is_hidden {
                let id = (message.id, index);
                self.render_hidden_file(index, file, tokens)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.revealed_files.insert(id);
                        cx.notify();
                    }))
                    .into_any_element()
            } else if let Some(picture) = &file.picture {
                let tip = file.description.as_ref().unwrap_or(&file.file_name);
                self.render_picture(index, picture, &file.url, tip, tokens, cx)
                    .into_any_element()
            } else {
                render_file(index, file, tokens).into_any_element()
            }
        });
        Some(
            div()
                .flex()
                .flex_wrap()
                .items_start()
                .gap(tokens.spacing.small)
                .py(tokens.spacing.tiny)
                .children(files),
        )
    }

    fn render_hidden_file(
        &self,
        index: usize,
        file: &Attachment,
        tokens: &Tokens,
    ) -> Stateful<Div> {
        let place = match &file.picture {
            Some(picture) => picture_place(picture, tokens.size.picture, tokens),
            None => div().p(tokens.spacing.small),
        };
        place
            .debug_selector(|| format!("file-{index}"))
            .id(("file", index))
            .flex()
            .items_center()
            .justify_center()
            .rounded(tokens.radius.control)
            .cursor_pointer()
            .bg(tokens.colors.spoiler)
            .child("Spoiler")
    }

    /// `url` is where the picture came from.
    fn render_picture(
        &self,
        index: usize,
        picture: &Picture,
        url: &str,
        tip: &str,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let tip = SharedString::from(tip.to_owned());
        let open = OpenPicture {
            picture: picture.clone(),
            url: url.to_owned(),
            name: tip.clone(),
        };
        let label = match picture.kind {
            PictureKind::Still => None,
            PictureKind::Animated => Some("GIF"),
            PictureKind::Video => Some("Video"),
        };
        self.picture(picture, tokens.size.picture, tokens)
            .id(("picture", index))
            .relative()
            .cursor_pointer()
            .children(label.map(|label| {
                div()
                    .absolute()
                    .left(tokens.spacing.small)
                    .bottom(tokens.spacing.small)
                    .px(tokens.spacing.tiny)
                    .rounded(tokens.radius.control)
                    .bg(tokens.colors.background)
                    .text_size(tokens.text.small)
                    .child(label)
            }))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .on_click(cx.listener(move |_, _, _, cx| match open.picture.kind {
                PictureKind::Video => cx.open_url(&open.url),
                _ => cx.emit(open.clone()),
            }))
    }

    pub(super) fn render_sticker(
        &self,
        index: usize,
        sticker: &Sticker,
        tokens: &Tokens,
    ) -> AnyElement {
        let Some(url) = &sticker.picture else {
            return small_note(format!("Sticker: {}", sticker.name), tokens).into_any_element();
        };
        // Discord draws all stickers in squares of this size.
        let picture = Picture {
            url: url.clone(),
            width: 320,
            height: 320,
            kind: PictureKind::Still,
        };
        let tip = SharedString::from(sticker.name.clone());
        self.picture(&picture, tokens.size.sticker, tokens)
            .id(("sticker", index))
            .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
            .into_any_element()
    }

    /// The place has its final size before the picture is loaded, so that the
    /// messages do not jump.
    fn picture(&self, picture: &Picture, limit: Size<Pixels>, tokens: &Tokens) -> Div {
        let place = picture_place(picture, limit, tokens);
        match self.pictures.get(&picture.url, fit(picture, limit)) {
            Look::Ready(image) => place.child(
                img(image)
                    .size_full()
                    .rounded(tokens.radius.control)
                    .object_fit(ObjectFit::Contain),
            ),
            Look::Loading => place.bg(tokens.colors.hover),
            Look::Failed => place
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .bg(tokens.colors.hover)
                .child(small_note("No picture", tokens)),
        }
    }

    pub(super) fn render_embeds(
        &self,
        message: &Message,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if message.embeds.is_empty() {
            return None;
        }
        let embeds = message.embeds.iter().zip(0_u32..).map(|(embed, index)| {
            div().id(("embed", index)).child(match &embed.picture {
                Some(picture) if embed.is_picture => {
                    let url = embed.url.as_ref().unwrap_or(&picture.url);
                    self.render_picture(0, picture, url, url, tokens, cx)
                        .into_any_element()
                }
                _ => {
                    let first_text = index * TEXTS_PER_EMBED + 1;
                    self.render_embed(embed, message, first_text, tokens, cx)
                        .into_any_element()
                }
            })
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(tokens.spacing.small)
                .py(tokens.spacing.tiny)
                .children(embeds),
        )
    }

    fn render_embed(
        &self,
        embed: &Embed,
        message: &Message,
        first_text: u32,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Div {
        let text = |index: u32, text: &str| {
            div().id(("text", index)).child(self.rich_text(
                text,
                Some(message),
                (first_text + index) * SPOILERS_PER_TEXT,
                tokens,
                cx,
            ))
        };
        let names = self.names(Some(message));
        let title = embed.title.as_ref().map(|title| {
            let title = crate::rich_text::plain_line(title, &names);
            let line = div().font_weight(FontWeight::BOLD);
            match &embed.url {
                Some(url) => line.child(link("title", title, url, tokens)),
                None => line.child(title),
            }
        });
        let fields = embed.fields.iter().zip(1_u32..).map(|(field, index)| {
            div()
                .map(|place| match field.inline {
                    true => place.flex_1().min_w(tokens.size.embed_field),
                    false => place.w_full(),
                })
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .child(crate::rich_text::plain_line(&field.name, &names)),
                )
                .child(text(index, &field.value))
        });
        let time = embed.sent_at_ms.map(|time| {
            let time = format::local_time(time, &self.zone);
            format!("{} {}", time.strftime("%-d %B %Y"), format::clock(&time))
        });
        let footer = embed.footer.as_ref().map(|footer| footer.text.clone());
        let last_line = [footer, time]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" • ");
        let last_icon = embed.footer.as_ref().and_then(|footer| {
            let icon = footer.icon.as_deref()?;
            Some(self.icon(icon, tokens))
        });

        let texts = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(tokens.spacing.tiny)
            .children(
                embed
                    .provider
                    .as_ref()
                    .map(|provider| small_note(provider.clone(), tokens)),
            )
            .children(
                embed
                    .author
                    .as_ref()
                    .map(|author| self.render_embed_author(author, tokens)),
            )
            .children(title)
            .children(embed.description.as_ref().map(|it| text(0, it)))
            .when(!embed.fields.is_empty(), |texts| {
                texts.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(tokens.spacing.small)
                        .children(fields),
                )
            });
        let color = embed
            .color
            .map_or(tokens.colors.border, |it| rgb(it).into());
        div()
            .max_w(tokens.size.embed)
            .flex()
            .flex_col()
            .gap(tokens.spacing.small)
            .p(tokens.spacing.small)
            .border_l_4()
            .border_color(color)
            .rounded(tokens.radius.control)
            .bg(tokens.colors.surface)
            .child(
                div()
                    .flex()
                    .gap(tokens.spacing.small)
                    .child(texts)
                    .children(
                        embed
                            .thumbnail
                            .as_ref()
                            .map(|it| self.picture(it, tokens.size.thumbnail, tokens).flex_none()),
                    ),
            )
            .children(embed.picture.as_ref().map(|picture| {
                let url = embed.url.as_ref().unwrap_or(&picture.url);
                self.render_picture(0, picture, url, url, tokens, cx)
            }))
            .when(!last_line.is_empty(), |card| {
                card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(tokens.spacing.small)
                        .children(last_icon)
                        .child(small_note(last_line, tokens).min_w_0()),
                )
            })
    }

    fn render_embed_author(&self, author: &EmbedLine, tokens: &Tokens) -> Div {
        let icon = author.icon.as_deref();
        div()
            .flex()
            .items_center()
            .gap(tokens.spacing.small)
            .children(icon.map(|icon| self.icon(icon, tokens)))
            .child(match &author.url {
                Some(url) => link("author", author.text.clone(), url, tokens).into_any_element(),
                None => div().child(author.text.clone()).into_any_element(),
            })
    }

    fn icon(&self, url: &str, tokens: &Tokens) -> Div {
        self.pictures
            .avatar(Some(url), "", tokens.size.icon, tokens)
    }
}

fn render_file(index: usize, file: &Attachment, tokens: &Tokens) -> Stateful<Div> {
    let url = file.url.clone();
    div()
        .id(("file", index))
        .max_w_full()
        .p(tokens.spacing.small)
        .rounded(tokens.radius.control)
        .border_1()
        .border_color(tokens.colors.border)
        .bg(tokens.colors.surface)
        .cursor_pointer()
        .hover(|style| style.bg(tokens.colors.hover))
        .child(
            div()
                .truncate()
                .text_color(tokens.colors.accent)
                .child(file.file_name.clone()),
        )
        .child(small_note(format::file_size(file.size), tokens))
        .tooltip(|window, cx| Tooltip::new("Download with the browser").build(window, cx))
        .on_click(move |_, _, cx| {
            if url.starts_with("https://") {
                cx.open_url(&url);
            }
        })
}

/// `url` is a web address.
fn link(id: &'static str, text: String, url: &str, tokens: &Tokens) -> Stateful<Div> {
    let url = SharedString::from(url.to_owned());
    let tip = url.clone();
    div()
        .id(id)
        .cursor_pointer()
        .text_color(tokens.colors.accent)
        .child(text)
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
        .on_click(move |_, _, cx| cx.open_url(&url))
}

pub(super) fn fit(picture: &Picture, limit: Size<Pixels>) -> Size<Pixels> {
    let (width, height) = picture.fit(limit.width.into(), limit.height.into());
    size(px(width), px(height))
}

fn picture_place(picture: &Picture, limit: Size<Pixels>, tokens: &Tokens) -> Div {
    let size = fit(picture, limit);
    div()
        .w(size.width)
        .h(size.height)
        .max_w_full()
        .rounded(tokens.radius.control)
}
