//! Choosing a person, a role or a channel after `@` or `#`.

use std::{ops::Range, time::Duration};

use freephoenix_model::{Emoji, GuildId, Member, Message, Permissions, User, UserId};
use freephoenix_store::{ChannelRow, Row};
use gpui_kit::{
    component::input::{InlineToken, InputContent},
    prelude::*,
    *,
};

use super::Feed;
use crate::{Command, theme::Tokens};

/// How long to wait for the next letter before the server is asked.
const SEARCH_PAUSE: Duration = Duration::from_millis(300);
/// Newest messages whose authors are offered.
const RECENT_MESSAGES: usize = 200;
const MAX_PEOPLE: usize = 6;
const MAX_ROLES: usize = 3;
const MAX_CHANNELS: usize = 9;
/// A longer word is not a name.
const MAX_WORD: usize = 32;

/// The open list.
pub(super) struct Choosing {
    word: Word,
    choices: Vec<Choice>,
    selected: usize,
}

struct Choice {
    /// What the message gets, for example `<@123>`.
    text: String,
    /// What the field shows instead, with the sign.
    label: String,
    /// The other name of a person.
    note: Option<String>,
    user: Option<UserId>,
}

/// The beginning of a name in the field.
#[derive(Clone, Debug, PartialEq)]
struct Word {
    sign: char,
    /// Where it is, with the sign.
    range: Range<usize>,
    /// In small letters, without the sign.
    text: String,
}

impl Word {
    fn at(text: &str, cursor: usize) -> Option<Self> {
        let before = text.get(..cursor)?;
        let start = before
            .char_indices()
            .rev()
            .take(MAX_WORD + 1)
            .take_while(|(_, letter)| !letter.is_whitespace())
            .find(|(_, letter)| matches!(letter, '@' | '#'))?
            .0;
        // Not inside an address or a mention that is already there.
        let is_free = before[..start]
            .chars()
            .next_back()
            .is_none_or(|it| it.is_whitespace() || matches!(it, '(' | '"' | '«' | '*' | '_' | '|'));
        // The second one in a row is a heading.
        let word = &before[start..];
        let sign = word.chars().next().filter(|_| is_free)?;
        Some(Self {
            sign,
            range: start..cursor,
            text: word[sign.len_utf8()..].to_lowercase(),
        })
    }

    /// The smaller, the better. `None` does not match.
    fn rank(&self, names: &[&str]) -> Option<u8> {
        names
            .iter()
            .filter_map(|name| {
                let at = name.to_lowercase().find(&self.text)?;
                Some(u8::from(at > 0))
            })
            .min()
    }
}

impl Feed {
    /// Opens, changes or closes the list after a change of the text.
    pub(super) fn look_for_mention(&mut self, cx: &mut Context<Self>) {
        let composer = self.composer.read(cx);
        let word = Word::at(&composer.value(), composer.cursor());
        self.choosing = word.map(|word| Choosing {
            choices: self.choices(&word),
            word,
            selected: 0,
        });
        self.search_members(cx);
        cx.notify();
    }

    /// The list belongs to the word at the cursor.
    pub(super) fn cursor_moved(&mut self, cx: &mut Context<Self>) {
        let cursor = self.composer.read(cx).cursor();
        let is_away = |it: &Choosing| it.word.range.end != cursor;
        if self.choosing.as_ref().is_some_and(is_away) {
            self.choosing = None;
            cx.notify();
        }
    }

    fn choices(&self, word: &Word) -> Vec<Choice> {
        let Some(guild) = self.open_guild().and_then(|id| self.state.guild(id)) else {
            return Vec::new();
        };
        if word.sign == '#' {
            let rows = self.state.channel_rows(guild.id).into_iter();
            let channels = rows.filter_map(|row| match row {
                ChannelRow::Category(_) => None,
                ChannelRow::Channel(it) | ChannelRow::Thread(it) => {
                    let choice = Choice {
                        text: format!("<#{}>", it.id),
                        label: format!("#{}", it.name),
                        note: None,
                        user: None,
                    };
                    Some((word.rank(&[&it.name])?, choice))
                }
            });
            return best(channels.collect(), MAX_CHANNELS);
        }

        let mut seen = Vec::new();
        let mut people = Vec::new();
        let mut add = |user: &User, nick: Option<&str>| {
            if seen.contains(&user.id) {
                return;
            }
            seen.push(user.id);
            let name = nick.unwrap_or_else(|| user.display_name());
            if let Some(rank) = word.rank(&[name, user.display_name(), &user.name]) {
                let choice = Choice {
                    text: format!("<@{}>", user.id),
                    label: format!("@{name}"),
                    note: (name != user.name).then(|| user.name.clone()),
                    user: Some(user.id),
                };
                people.push((rank, choice));
            }
        };
        for member in self.members.get(&guild.id).into_iter().flatten() {
            if member.nick.is_some() {
                // The history has no nicknames.
                add(&member.user, member.nick.as_deref());
            }
        }
        if let Some(timeline) = self.open_timeline() {
            for index in (0..timeline.len()).rev().take(RECENT_MESSAGES) {
                if let Some(Row::Message(message)) = timeline.row(index) {
                    add(&message.author, message.nick.as_deref());
                }
            }
        }
        for member in self.members.get(&guild.id).into_iter().flatten() {
            add(&member.user, None);
        }

        let can_call_all = self.state.open_channel().is_some_and(|channel| {
            let permissions = self.state.permissions(channel);
            permissions.contains(Permissions::MENTION_EVERYONE)
        });
        let roles = guild
            .roles
            .iter()
            .filter(|role| role.id != guild.id.everyone_role())
            .filter(|role| role.mentionable || can_call_all)
            .filter_map(|role| {
                let choice = Choice {
                    text: format!("<@&{}>", role.id),
                    label: format!("@{}", role.name),
                    note: Some("role".to_owned()),
                    user: None,
                };
                Some((word.rank(&[&role.name])?, choice))
            });
        let all = ["everyone", "here"]
            .into_iter()
            .filter(|name| can_call_all && name.starts_with(&word.text))
            .map(|name| Choice {
                text: format!("@{name}"),
                label: format!("@{name}"),
                note: None,
                user: None,
            });
        let mut choices = best(people, MAX_PEOPLE);
        choices.extend(best(roles.collect(), MAX_ROLES));
        choices.extend(all);
        choices
    }

    fn search_members(&self, cx: &Context<Self>) {
        let (Some(guild), Some(choosing)) = (self.open_guild(), &self.choosing) else {
            return;
        };
        let text = choosing.word.text.clone();
        if choosing.word.sign != '@'
            || text.is_empty()
            || self.searched.contains(&(guild, text.clone()))
        {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SEARCH_PAUSE).await;
            let _ = this.update(cx, |this, _| {
                let is_wanted = |it: &Choosing| it.word.sign == '@' && it.word.text == text;
                if this.open_guild() == Some(guild)
                    && this.choosing.as_ref().is_some_and(is_wanted)
                    && this.searched.insert((guild, text.clone()))
                {
                    this.bridge.send(Command::FindMembers { guild, name: text });
                }
            });
        })
        .detach();
    }

    pub fn members_found(
        &mut self,
        guild: GuildId,
        name: String,
        members: Vec<Member>,
        cx: &mut Context<Self>,
    ) {
        if members.is_empty() {
            // It may have been an error, so ask again next time.
            self.searched.remove(&(guild, name));
            return;
        }
        let known = self.members.entry(guild).or_default();
        known.retain(|old| members.iter().all(|new| new.user.id != old.user.id));
        known.extend(members);
        if self.open_guild() == Some(guild)
            && let Some(mut choosing) = self.choosing.take()
        {
            let selected = choosing.choices.get(choosing.selected);
            let selected = selected.map(|it| it.text.clone());
            choosing.choices = self.choices(&choosing.word);
            choosing.selected = choosing
                .choices
                .iter()
                .position(|it| Some(&it.text) == selected.as_ref())
                .unwrap_or_default();
            self.choosing = Some(choosing);
            cx.notify();
        }
    }

    /// Says whether there was a list with something in it.
    pub(super) fn move_choice(&mut self, down: bool, cx: &mut Context<Self>) -> bool {
        let Some(choosing) = &mut self.choosing else {
            return false;
        };
        let count = choosing.choices.len();
        if count == 0 {
            return false;
        }
        let step = if down { 1 } else { count - 1 };
        choosing.selected = (choosing.selected + step) % count;
        cx.notify();
        true
    }

    pub(super) fn close_choices(&mut self, cx: &mut Context<Self>) -> bool {
        cx.notify();
        self.choosing
            .take()
            .is_some_and(|it| !it.choices.is_empty())
    }

    /// Puts the selected name into the text. Says whether there was one.
    pub(super) fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(mut choosing) = self.choosing.take() else {
            return false;
        };
        if choosing.selected >= choosing.choices.len() {
            return false;
        }
        let choice = choosing.choices.swap_remove(choosing.selected);
        if let Some(user) = choice.user {
            let name = choice.label.trim_start_matches('@').to_owned();
            self.people.insert(user, name);
        }
        self.insert_token(choosing.word.range, &choice.text, &choice.label, window, cx);
        self.composer.update(cx, |composer, cx| {
            composer.insert(" ", window, cx);
            composer.focus(window, cx);
        });
        cx.notify();
        true
    }

    pub(super) fn insert_emoji(&self, emoji: &Emoji, window: &mut Window, cx: &mut Context<Self>) {
        match emoji {
            Emoji::Unicode(text) => self.composer.update(cx, |composer, cx| {
                composer.insert(text.clone(), window, cx);
            }),
            Emoji::Custom { name, .. } => {
                let place = self.composer.read(cx).selected_range();
                let label = format!(":{name}:");
                self.insert_token(place, &emoji.to_string(), &label, window, cx);
            }
        }
    }

    /// Inserts `text`, which the field shows as one thing named `label`.
    fn insert_token(
        &self,
        place: Range<usize>,
        text: &str,
        label: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let token = InlineToken::new(text.to_owned(), text.to_owned()).with_label(label.to_owned());
        self.composer.update(cx, |composer, cx| {
            let result = composer.replace_range_with_token(place.clone(), token, window, cx);
            // The same message, only less pretty in the field.
            if result.is_err() {
                composer.set_selected_range(place, cx);
                composer.insert(text.to_owned(), window, cx);
            }
        });
    }

    /// A written text with names instead of the codes in it.
    pub(super) fn with_names(&self, text: &str, message: Option<&Message>) -> InputContent {
        let names = self.names(message);
        let mut content = InputContent::new(text.to_owned());
        let mut start = 0;
        while let Some(open) = text[start..].find('<').map(|at| start + at) {
            start = open + 1;
            let Some(close) = text[start..].find(['>', '<', '\n']).map(|at| start + at) else {
                break;
            };
            let range = open..close + 1;
            if !text[close..].starts_with('>') {
                continue;
            }
            if let Some(label) = names.of_code(&text[range.clone()]) {
                let code = text[range.clone()].to_owned();
                let token = InlineToken::new(code.clone(), code).with_label(label);
                if let Ok(named) = content.clone().with_token(range.clone(), token) {
                    content = named;
                }
            }
            start = range.end;
        }
        content
    }

    pub(super) fn render_choices(
        &self,
        tokens: &Tokens,
        cx: &Context<Self>,
    ) -> Option<impl IntoElement> {
        let choosing = self.choosing.as_ref()?;
        if choosing.choices.is_empty() {
            return None;
        }
        let rows = choosing.choices.iter().enumerate().map(|(index, choice)| {
            div()
                .id(("mention", index))
                .debug_selector(|| format!("mention-{index}"))
                .h(tokens.size.channel_row)
                .flex()
                .items_center()
                .gap(tokens.spacing.small)
                .px(tokens.spacing.small)
                .rounded(tokens.radius.control)
                .cursor_pointer()
                .map(|row| match index == choosing.selected {
                    true => row.bg(tokens.colors.selected),
                    false => row.hover(|row| row.bg(tokens.colors.hover)),
                })
                .child(div().min_w_0().truncate().child(choice.label.clone()))
                .children(choice.note.as_ref().map(|note| {
                    div()
                        .flex_none()
                        .text_size(tokens.text.small)
                        .text_color(tokens.colors.text_muted)
                        .child(note.clone())
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if let Some(choosing) = &mut this.choosing {
                        choosing.selected = index;
                    }
                    this.choose(window, cx);
                }))
        });
        let list = div()
            .occlude()
            .absolute()
            .bottom_full()
            .left(tokens.spacing.medium)
            .w(tokens.size.login_form)
            .max_w_full()
            .p(tokens.spacing.tiny)
            .rounded(tokens.radius.control)
            .border_1()
            .border_color(tokens.colors.border)
            .bg(tokens.colors.surface)
            .shadow_lg()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                this.close_choices(cx);
            }))
            .children(rows);
        Some(deferred(list))
    }
}

/// The order stays the same among equally good ones.
fn best(mut found: Vec<(u8, Choice)>, count: usize) -> Vec<Choice> {
    found.sort_by_key(|(rank, _)| *rank);
    found.truncate(count);
    found.into_iter().map(|(_, choice)| choice).collect()
}

#[cfg(test)]
mod tests {
    use super::Word;

    #[test]
    fn finds_the_word_at_the_cursor() {
        let word = |text: &str| Word::at(text, text.len()).map(|it| (it.sign, it.text));
        assert_eq!(word("привет @Ан"), Some(('@', "ан".to_owned())));
        assert_eq!(word("#"), Some(('#', String::new())));
        assert_eq!(word("(@x"), Some(('@', "x".to_owned())));
        for text in ["", "a@b", "<@12", "<#12>", "@anna hello", "##", "x\n"] {
            assert_eq!(word(text), None, "{text}");
        }
        assert_eq!(Word::at("@anna", 3).map(|it| it.range), Some(0..3));
    }
}
