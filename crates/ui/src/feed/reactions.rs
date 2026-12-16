//! Reactions, choosing an emoji and who is writing.

use std::time::{Duration, Instant};

use freephoenix_model::{ChannelId, Emoji, Message, MessageId, Permissions, UserId};
use gpui_kit::{component::tooltip::Tooltip, prelude::*, *};

use super::{Feed, Writing};
use crate::{
    Command,
    emoji_picker::{EmojiPicker, Picked, render_emoji},
    theme::Tokens,
};

/// Discord shows a writing person for this long, unless they go on.
const TYPING_TIME: Duration = Duration::from_secs(10);
/// How often to say that the user is still writing.
const TYPING_PAUSE: Duration = Duration::from_secs(8);

/// Somebody who is writing.
pub(super) struct Typist {
    channel: ChannelId,
    user: UserId,
    name: String,
    /// Tells a later report by the same person apart.
    report: u64,
}

/// What happens with the chosen emoji.
#[derive(Clone, Copy)]
pub(super) enum EmojiUse {
    Write,
    React(MessageId),
}

pub(super) struct Picking {
    picker: Entity<EmojiPicker>,
    at: Point<Pixels>,
    _events: Subscription,
}

impl Feed {
    /// Says whether the user may put a new emoji under messages.
    pub(super) fn can_react(&self) -> bool {
        let needed = Permissions::ADD_REACTIONS;
        self.state
            .open_channel()
            .is_some_and(|channel| self.state.permissions(channel).contains(needed))
    }

    pub(super) fn pick_emoji(
        &mut self,
        purpose: EmojiUse,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let guild = self
            .open_guild()
            .and_then(|id| self.state.guild(id))
            .map(|guild| (guild.name.clone().into(), guild.emojis.clone()))
            .unwrap_or_default();
        let picker = cx.new(|cx| EmojiPicker::new(self.pictures.clone(), guild, window, cx));
        let events = cx.subscribe_in(&picker, window, move |this, _, picked, window, cx| {
            this.picking = None;
            let Picked(emoji) = picked;
            match (emoji, purpose) {
                (Some(emoji), EmojiUse::React(message)) => this.react(message, emoji, true),
                (Some(emoji), EmojiUse::Write) => this.composer.update(cx, |composer, cx| {
                    composer.insert(emoji.to_string(), window, cx);
                }),
                (None, _) => {}
            }
            this.focus(window, cx);
            cx.notify();
        });
        self.picking = Some(Picking {
            picker,
            at,
            _events: events,
        });
        cx.notify();
    }

    pub(super) fn render_picking(&self, tokens: &Tokens) -> Option<Deferred> {
        let picking = self.picking.as_ref()?;
        Some(deferred(
            anchored()
                .anchor(Anchor::BottomRight)
                .position(picking.at)
                .snap_to_window_with_margin(tokens.spacing.small)
                .child(picking.picker.clone()),
        ))
    }

    fn react(&self, message: MessageId, emoji: &Emoji, add: bool) {
        let Some(shown) = self.message(message) else {
            return;
        };
        let is_there = shown
            .reactions
            .iter()
            .any(|it| it.by_me && it.emoji.is_same(emoji));
        if is_there != add {
            self.bridge.send(Command::React {
                channel: shown.channel,
                message,
                emoji: emoji.clone(),
                add,
            });
        }
    }

    pub(super) fn render_reactions(
        &self,
        message: &Message,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Option<Div> {
        if message.reactions.is_empty() {
            return None;
        }
        let id = message.id;
        let chips = message
            .reactions
            .iter()
            .enumerate()
            .map(|(index, reaction)| {
                let emoji = reaction.emoji.clone();
                let add = !reaction.by_me;
                let tip: SharedString = match &reaction.emoji {
                    Emoji::Custom { name, .. } => format!(":{name}:").into(),
                    Emoji::Unicode(text) => emojis::get(text)
                        .map_or_else(|| text.clone(), |emoji| emoji.name().to_owned())
                        .into(),
                };
                div()
                    .id(("reaction", index))
                    .debug_selector(|| format!("reaction-{}-{index}", id.get()))
                    .flex()
                    .items_center()
                    .gap(tokens.spacing.tiny)
                    .px(tokens.spacing.small)
                    .rounded(tokens.radius.control)
                    .border_1()
                    .map(|chip| match reaction.by_me {
                        true => chip
                            .border_color(tokens.colors.accent)
                            .bg(tokens.colors.mention),
                        false => chip
                            .border_color(tokens.colors.border)
                            .bg(tokens.colors.surface),
                    })
                    .hover(|chip| chip.bg(tokens.colors.selected))
                    .cursor_pointer()
                    .child(render_emoji(
                        &reaction.emoji,
                        tokens.size.icon,
                        &self.pictures,
                        tokens,
                    ))
                    .child(
                        div()
                            .text_size(tokens.text.small)
                            .child(reaction.count.to_string()),
                    )
                    .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
                    .on_click(cx.listener(move |this, _, _, _| this.react(id, &emoji, add)))
            });
        Some(
            div()
                .flex()
                .flex_wrap()
                .gap(tokens.spacing.tiny)
                .py(tokens.spacing.tiny)
                .children(chips),
        )
    }

    pub(super) fn started_typing(
        &mut self,
        channel: ChannelId,
        user: UserId,
        name: String,
        cx: &mut Context<Self>,
    ) {
        self.typing_reports += 1;
        let report = self.typing_reports;
        self.typists
            .retain(|it| (it.channel, it.user) != (channel, user));
        self.typists.push(Typist {
            channel,
            user,
            name,
            report,
        });
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TYPING_TIME).await;
            let _ = this.update(cx, |this, cx| {
                this.typists.retain(|it| it.report != report);
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// A message means that the person is done.
    pub(super) fn stopped_typing(&mut self, channel: ChannelId, user: UserId) {
        self.typists
            .retain(|it| (it.channel, it.user) != (channel, user));
    }

    pub(super) fn typing_text(&self) -> Option<String> {
        let open = self.state.open_channel()?;
        let names: Vec<_> = self
            .typists
            .iter()
            .filter(|it| it.channel == open)
            .map(|it| it.name.as_str())
            .collect();
        match names[..] {
            [] => None,
            [one] => Some(format!("{one} is typing…")),
            [one, two] => Some(format!("{one} and {two} are typing…")),
            _ => Some("Several people are typing…".to_owned()),
        }
    }

    /// Tells the others that the user is writing, but not on every letter.
    pub(super) fn report_typing(&mut self, cx: &App) {
        let Some(channel) = self.state.open_channel() else {
            return;
        };
        if matches!(self.writing, Writing::Edit { .. })
            || self.composer.read(cx).value().trim().is_empty()
        {
            return;
        }
        let now = Instant::now();
        let is_known = self
            .typing_told
            .is_some_and(|(told, at)| told == channel && now - at < TYPING_PAUSE);
        if !is_known {
            self.typing_told = Some((channel, now));
            self.bridge.send(Command::Typing(channel));
        }
    }
}
