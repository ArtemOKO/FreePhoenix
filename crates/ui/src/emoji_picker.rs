//! The list to choose an emoji from.

use std::ops::Range;

use freephoenix_model::Emoji;
use gpui_kit::{
    component::{
        Sizable,
        input::{Escape, Input, InputEvent, InputState},
        tooltip::Tooltip,
    },
    prelude::*,
    *,
};

use crate::{
    pictures::{Look, Pictures},
    theme::{ActiveTokens, Tokens},
};

const PER_LINE: usize = 9;

/// The user chose an emoji, or closed the list with `None`.
pub struct Picked(pub Option<Emoji>);

impl EventEmitter<Picked> for EmojiPicker {}

pub struct EmojiPicker {
    pictures: Pictures,
    search: Entity<InputState>,
    /// The name of the server and its emoji.
    guild: (SharedString, Vec<Emoji>),
    found: Vec<Choice>,
    lines: Vec<Line>,
    scroll: UniformListScrollHandle,
    _events: Subscription,
}

#[derive(Clone, Debug, PartialEq)]
struct Choice {
    emoji: Emoji,
    name: SharedString,
}

#[derive(Debug, PartialEq)]
enum Line {
    Title(SharedString),
    Choices(Range<usize>),
}

impl EmojiPicker {
    pub fn new(
        pictures: Pictures,
        guild: (SharedString, Vec<Emoji>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("Search emoji"));
        search.update(cx, |search, cx| search.focus(window, cx));
        let events = cx.subscribe(&search, |this, search, event, cx| match event {
            InputEvent::Change => {
                let text = search.read(cx).value();
                (this.found, this.lines) = find(&this.guild, &text);
                this.scroll.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                let text = search.read(cx).value().to_lowercase();
                let exact = this.found.iter().find(|it| it.name.as_ref() == text.trim());
                if let Some(best) = exact.or(this.found.first()) {
                    cx.emit(Picked(Some(best.emoji.clone())));
                }
            }
            _ => {}
        });
        let (found, lines) = find(&guild, "");
        Self {
            pictures,
            search,
            guild,
            found,
            lines,
            scroll: UniformListScrollHandle::new(),
            _events: events,
        }
    }

    fn render_line(&self, index: usize, tokens: &Tokens, cx: &Context<Self>) -> Div {
        let line = div()
            .h(tokens.size.emoji_choice)
            .flex()
            .items_center()
            .px(tokens.spacing.small);
        let range = match self.lines.get(index) {
            Some(Line::Title(title)) => {
                return line
                    .text_size(tokens.text.small)
                    .text_color(tokens.colors.text_muted)
                    .child(div().truncate().child(title.clone()));
            }
            Some(Line::Choices(range)) => range.clone(),
            None => return line,
        };
        let first = range.start;
        let choices = self.found.get(range).unwrap_or_default();
        line.children(choices.iter().enumerate().map(|(offset, choice)| {
            let emoji = choice.emoji.clone();
            let name = choice.name.clone();
            div()
                .id(("emoji", first + offset))
                .size(tokens.size.emoji_choice)
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(tokens.radius.control)
                .cursor_pointer()
                .hover(|choice| choice.bg(tokens.colors.selected))
                .tooltip(move |window, cx| Tooltip::new(name.clone()).build(window, cx))
                .child(render_emoji(
                    &choice.emoji,
                    tokens.size.emoji,
                    &self.pictures,
                    tokens,
                ))
                .on_click(cx.listener(move |_, _, _, cx| cx.emit(Picked(Some(emoji.clone())))))
        }))
    }
}

impl Render for EmojiPicker {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = cx.tokens().clone();
        let side = tokens.size.emoji_choice;
        div()
            .id("emoji-picker")
            .occlude()
            .w(side * PER_LINE as f32 + tokens.spacing.small * 2.)
            .p(tokens.spacing.tiny)
            .flex()
            .flex_col()
            .gap(tokens.spacing.tiny)
            .rounded(tokens.radius.control)
            .border_1()
            .border_color(tokens.colors.border)
            .bg(tokens.colors.surface)
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(Picked(None))))
            .capture_action(cx.listener(|_, _: &Escape, _, cx| {
                cx.stop_propagation();
                cx.emit(Picked(None));
            }))
            .child(Input::new(&self.search).small().aria_label("Search emoji"))
            .child(if self.lines.is_empty() {
                div()
                    .h(side * 8.)
                    .p(tokens.spacing.small)
                    .text_color(tokens.colors.text_muted)
                    .child("Nothing was found. The names are in English.")
                    .into_any_element()
            } else {
                let lines = cx.processor(|this, range: Range<usize>, _, cx| {
                    let tokens = cx.tokens().clone();
                    range
                        .map(|index| this.render_line(index, &tokens, cx))
                        .collect::<Vec<_>>()
                });
                uniform_list("emoji-lines", self.lines.len(), lines)
                    .track_scroll(&self.scroll)
                    .h(side * 8.)
                    .into_any_element()
            })
    }
}

/// One emoji in a square, as a picture or as a letter of the font.
pub fn render_emoji(emoji: &Emoji, side: Pixels, pictures: &Pictures, tokens: &Tokens) -> Div {
    let place = div()
        .size(side)
        .flex_none()
        .flex()
        .items_center()
        .justify_center();
    let url = match emoji {
        Emoji::Unicode(text) => {
            return place
                .text_size(side * 0.85)
                .line_height(side)
                .child(text.clone());
        }
        Emoji::Custom { id, .. } => Emoji::picture_url(*id),
    };
    match pictures.get(&url, size(side, side)) {
        Look::Ready(image) => place.child(img(image).size_full().object_fit(ObjectFit::Contain)),
        Look::Loading => place.rounded_full().bg(tokens.colors.hover),
        Look::Failed => place
            .rounded_full()
            .bg(tokens.colors.hover)
            .text_size(tokens.text.small)
            .text_color(tokens.colors.text_muted)
            .child("?"),
    }
}

/// Emoji with this in their names, the ones of the server first.
fn find(guild: &(SharedString, Vec<Emoji>), text: &str) -> (Vec<Choice>, Vec<Line>) {
    let text = text.trim().trim_matches(':').to_lowercase();
    let matches = |name: &str| text.is_empty() || name.to_lowercase().contains(&text);
    let (mut found, mut lines) = (Vec::new(), Vec::new());
    let mut add = |title: SharedString, choices: &mut dyn Iterator<Item = Choice>| {
        let start = found.len();
        found.extend(choices);
        if found.len() > start {
            lines.push(Line::Title(title));
            let ends = (start..found.len()).step_by(PER_LINE);
            lines.extend(ends.map(|at| Line::Choices(at..(at + PER_LINE).min(found.len()))));
        }
    };
    let custom = guild.1.iter().filter_map(|emoji| match emoji {
        Emoji::Custom { name, .. } if matches(name) => Some(Choice {
            emoji: emoji.clone(),
            name: format!(":{name}:").into(),
        }),
        _ => None,
    });
    add(guild.0.clone(), &mut { custom });
    for group in emojis::Group::iter() {
        let unicode = group
            .emojis()
            .filter(|emoji| matches(emoji.name()) || emoji.shortcodes().any(matches))
            .map(|emoji| Choice {
                emoji: Emoji::Unicode(emoji.as_str().to_owned()),
                name: emoji.name().into(),
            });
        add(group_name(group).into(), &mut { unicode });
    }
    (found, lines)
}

fn group_name(group: emojis::Group) -> &'static str {
    match group {
        emojis::Group::SmileysAndEmotion => "Smileys and emotion",
        emojis::Group::PeopleAndBody => "People",
        emojis::Group::AnimalsAndNature => "Animals and nature",
        emojis::Group::FoodAndDrink => "Food and drink",
        emojis::Group::TravelAndPlaces => "Travel and places",
        emojis::Group::Activities => "Activities",
        emojis::Group::Objects => "Objects",
        emojis::Group::Symbols => "Symbols",
        emojis::Group::Flags => "Flags",
    }
}

#[cfg(test)]
mod tests {
    use freephoenix_model::{Emoji, EmojiId};

    use super::{Line, find};

    #[test]
    fn finds_by_name_with_the_server_first() {
        let custom = |id, name: &str| Emoji::Custom {
            id: EmojiId::new(id).unwrap(),
            name: name.to_owned(),
            animated: false,
        };
        let fire = custom(1, "MyFire");
        let guild = ("Server".into(), vec![fire.clone(), custom(2, "cat")]);
        let (found, lines) = find(&guild, " :fire ");
        assert_eq!(found[0].emoji, fire);
        assert!(
            found
                .iter()
                .any(|it| it.emoji == Emoji::Unicode("🔥".to_owned()))
        );
        assert!(found.iter().all(|it| it.emoji != guild.1[1]));
        assert_eq!(
            lines[..2],
            [Line::Title("Server".into()), Line::Choices(0..1)]
        );
        assert_eq!(find(&guild, "no such thing"), (Vec::new(), Vec::new()));
        assert!(find(&guild, "").0.len() > 1500);
    }
}
