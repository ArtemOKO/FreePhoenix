//! Draws message texts with their markdown.

use std::{collections::HashSet, ops::Range, rc::Rc};

use freephoenix_model::{
    ChannelId, Message, MessageId, Permissions, RoleId, UserId,
    markup::{self, Block, Span, SpanKind, Style},
};
use freephoenix_store::State;
use gpui_kit::{component::tooltip::Tooltip, prelude::*, *};
use jiff::tz::TimeZone;

use crate::{format, theme::Tokens};

/// Stands for the letters of a hidden spoiler, so that neither the colors of
/// emoji nor a screen reader give them away.
const HIDDEN_LETTER: char = 'n';

/// What the user clicked in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Click {
    Link(SharedString),
    Spoiler(u32),
    Channel(ChannelId),
}

/// Where the names of people, roles and channels come from.
#[derive(Clone, Copy)]
pub struct Names<'a> {
    pub state: &'a State,
    /// The message that the text belongs to.
    pub message: Option<&'a Message>,
    pub zone: &'a TimeZone,
}

impl Names<'_> {
    fn user(&self, id: UserId) -> String {
        let mention = self
            .message
            .and_then(|message| message.mentions.iter().find(|it| it.user == id));
        let name = mention
            .and_then(|mention| mention.nick.as_deref())
            .or_else(|| {
                let me = self.state.me().filter(|me| me.id == id)?;
                Some(me.display_name())
            })
            .or(mention.map(|mention| mention.user_name.as_str()));
        format!("@{}", name.unwrap_or("unknown-user"))
    }

    fn role(&self, id: RoleId) -> String {
        let role = self
            .state
            .guilds()
            .iter()
            .flat_map(|guild| &guild.roles)
            .find(|role| role.id == id);
        match role {
            // The role that everybody has is already called "@everyone".
            Some(role) => format!("@{}", role.name.trim_start_matches('@')),
            None => "@deleted-role".to_owned(),
        }
    }

    /// The name and whether the channel can be opened.
    fn channel(&self, id: ChannelId) -> (String, bool) {
        let Some(channel) = self.state.channel(id) else {
            return ("#unknown".to_owned(), false);
        };
        // Discord tells bots about channels that they may not see.
        if !self
            .state
            .permissions(id)
            .contains(Permissions::VIEW_CHANNEL)
        {
            return ("#no-access".to_owned(), false);
        }
        (format!("#{}", channel.name), channel.kind.has_timeline())
    }

    /// The text of a span without its looks, and what a click on it does.
    fn resolve(&self, kind: &SpanKind) -> (String, Option<Click>) {
        match kind {
            SpanKind::Text(text) | SpanKind::Code(text) => (text.clone(), None),
            SpanKind::Link { text, url } => (text.clone(), Some(Click::Link(url.clone().into()))),
            SpanKind::User(id) => (self.user(*id), None),
            SpanKind::Role(id) => (self.role(*id), None),
            SpanKind::Channel(id) => {
                let (name, can_open) = self.channel(*id);
                (name, can_open.then_some(Click::Channel(*id)))
            }
            SpanKind::Everyone(text) => ((*text).to_owned(), None),
            SpanKind::Emoji(name) => (format!(":{name}:"), None),
            SpanKind::Time { seconds, format } => {
                (format::discord_time(*seconds, *format, self.zone), None)
            }
        }
    }
}

/// One line without any looks, for the quote above a reply.
pub fn plain_line(text: &str, names: &Names<'_>) -> String {
    // A long message would be cut off on the screen anyway.
    let start: String = text.chars().take(300).collect();
    let mut line = String::new();
    plain_blocks(&markup::parse(&start), names, &mut line);
    line
}

fn plain_blocks(blocks: &[Block], names: &Names<'_>, line: &mut String) {
    for block in blocks {
        if !line.is_empty() {
            line.push(' ');
        }
        match block {
            Block::Text(spans)
            | Block::Small(spans)
            | Block::Heading { text: spans, .. }
            | Block::ListItem { text: spans, .. } => {
                for span in spans {
                    let text = names.resolve(&span.kind).0.replace('\n', " ");
                    match span.spoiler {
                        Some(_) => line.extend(text.chars().map(|_| '▪')),
                        None => line.push_str(&text),
                    }
                }
            }
            Block::Quote(blocks) => plain_blocks(blocks, names, line),
            Block::Code(code) => line.push_str(&code.replace('\n', " ")),
        }
    }
}

pub type ClickListener = Rc<dyn Fn(&Click, &mut Window, &mut App)>;

pub struct RichText<'a> {
    pub names: Names<'a>,
    pub tokens: &'a Tokens,
    pub mono_font: SharedString,
    /// Spoilers that the user opened.
    pub revealed: &'a HashSet<(MessageId, u32)>,
    /// Added to the numbers of the spoilers in this text.
    pub first_spoiler: u32,
    pub on_click: ClickListener,
}

impl RichText<'_> {
    pub fn render(&self, text: &str) -> Div {
        let mut next_id = 0;
        self.blocks(&markup::parse(text), &mut next_id)
    }

    fn blocks(&self, blocks: &[Block], next_id: &mut usize) -> Div {
        let tokens = self.tokens;
        div()
            .flex()
            .flex_col()
            .gap(tokens.spacing.tiny)
            .children(blocks.iter().map(|block| {
                match block {
                    Block::Text(spans) => self.spans(spans, next_id),
                    Block::Heading { level, text } => self
                        .spans(text, next_id)
                        .font_weight(FontWeight::BOLD)
                        .text_size(match level {
                            1 => tokens.text.heading_1,
                            2 => tokens.text.heading_2,
                            _ => tokens.text.heading,
                        }),
                    Block::Small(spans) => self
                        .spans(spans, next_id)
                        .text_size(tokens.text.small)
                        .text_color(tokens.colors.text_muted),
                    Block::ListItem {
                        depth,
                        number,
                        text,
                    } => div()
                        .flex()
                        .gap(tokens.spacing.small)
                        .pl(tokens.spacing.medium * f32::from(*depth))
                        .child(div().flex_none().child(match number {
                            Some(number) => format!("{number}."),
                            None => "•".to_owned(),
                        }))
                        .child(self.spans(text, next_id).flex_1().min_w_0()),
                    Block::Quote(blocks) => div()
                        .border_l_4()
                        .border_color(tokens.colors.border)
                        .pl(tokens.spacing.small)
                        .child(self.blocks(blocks, next_id)),
                    Block::Code(code) => div()
                        .p(tokens.spacing.small)
                        .rounded(tokens.radius.control)
                        .border_1()
                        .border_color(tokens.colors.border)
                        .bg(tokens.colors.code)
                        .font_family(self.mono_font.clone())
                        .text_size(tokens.text.code)
                        .child(code.clone()),
                }
            }))
    }

    fn spans(&self, spans: &[Span], next_id: &mut usize) -> Div {
        let line = self.line(spans);
        let id = *next_id;
        *next_id += 1;
        let text = StyledText::new(line.text)
            .with_highlights(line.highlights)
            .with_font_family_overrides(
                line.mono
                    .into_iter()
                    .map(|range| (range, self.mono_font.clone())),
            );
        let (ranges, clicks): (Vec<_>, Vec<_>) = line.clicks.into_iter().unzip();
        if ranges.is_empty() {
            return div().child(text);
        }
        let on_click = self.on_click.clone();
        let links: Vec<_> = ranges
            .iter()
            .cloned()
            .zip(&clicks)
            .filter_map(|(range, click)| match click {
                Click::Link(url) => Some((range, url.clone())),
                _ => None,
            })
            .collect();
        div().child(
            InteractiveText::new(("text", id), text)
                .on_click(ranges, move |index, window, cx| {
                    if let Some(click) = clicks.get(index) {
                        on_click(click, window, cx);
                    }
                })
                // The text of a link can promise something else.
                .tooltip(move |index, window, cx| {
                    let (_, url) = links.iter().find(|(range, _)| range.contains(&index))?;
                    Some(Tooltip::new(url.clone()).build(window, cx))
                }),
        )
    }

    fn line(&self, spans: &[Span]) -> Line {
        let colors = &self.tokens.colors;
        let mut line = Line::default();
        for span in spans {
            let start = line.text.len();
            let spoiler = span.spoiler.map(|number| self.first_spoiler + number);
            let hidden = spoiler.filter(|number| {
                self.names
                    .message
                    .is_none_or(|message| !self.revealed.contains(&(message.id, *number)))
            });
            let (text, click) = self.names.resolve(&span.kind);
            if let Some(number) = hidden {
                line.text.extend(text.chars().map(|letter| {
                    if letter.is_whitespace() {
                        letter
                    } else {
                        HIDDEN_LETTER
                    }
                }));
                let range = start..line.text.len();
                let style = HighlightStyle {
                    color: Some(colors.spoiler),
                    background_color: Some(colors.spoiler),
                    ..Default::default()
                };
                line.highlights.push((range.clone(), style));
                line.clicks.push((range, Click::Spoiler(number)));
                continue;
            }

            line.text.push_str(&text);
            let range = start..line.text.len();
            let mut style = HighlightStyle {
                font_weight: span.style.contains(Style::BOLD).then_some(FontWeight::BOLD),
                font_style: span
                    .style
                    .contains(Style::ITALIC)
                    .then_some(FontStyle::Italic),
                underline: span
                    .style
                    .contains(Style::UNDERLINE)
                    .then(|| UnderlineStyle {
                        thickness: px(1.),
                        ..Default::default()
                    }),
                strikethrough: span
                    .style
                    .contains(Style::STRIKE)
                    .then(|| StrikethroughStyle {
                        thickness: px(1.),
                        ..Default::default()
                    }),
                background_color: span.spoiler.map(|_| colors.selected),
                ..Default::default()
            };
            match span.kind {
                SpanKind::Text(_) | SpanKind::Emoji(_) => {}
                SpanKind::Code(_) => {
                    style.background_color = Some(colors.code);
                    line.mono.push(range.clone());
                }
                SpanKind::Link { .. } => style.color = Some(colors.accent),
                SpanKind::User(_)
                | SpanKind::Role(_)
                | SpanKind::Channel(_)
                | SpanKind::Everyone(_) => {
                    style.color = Some(colors.accent);
                    style.background_color = Some(colors.mention);
                }
                SpanKind::Time { .. } => style.background_color = Some(colors.selected),
            }
            if style != HighlightStyle::default() {
                line.highlights.push((range.clone(), style));
            }
            if let Some(click) = click {
                line.clicks.push((range, click));
            }
        }
        line
    }
}

#[derive(Default)]
struct Line {
    text: String,
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    mono: Vec<Range<usize>>,
    clicks: Vec<(Range<usize>, Click)>,
}
