//! Discord's dialect of markdown.
//!
//! Message texts come from strangers and are parsed on the interface thread,
//! so the work grows linearly with the length of the text, whatever is in it.

use std::ops::{BitOr, BitOrAssign};

use crate::{ChannelId, Emoji, EmojiId, RoleId, Snowflake, UserId};

/// A part of a message that stands on its own lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Text(Vec<Span>),
    /// Level 1 is the biggest, 3 the smallest.
    Heading {
        level: u8,
        text: Vec<Span>,
    },
    /// The small gray text after `-#`.
    Small(Vec<Span>),
    ListItem {
        /// 0 for the outer list.
        depth: u8,
        /// `None` for a bullet.
        number: Option<u32>,
        text: Vec<Span>,
    },
    Quote(Vec<Block>),
    Code(String),
}

/// A piece of text that looks the same from start to end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub kind: SpanKind,
    pub style: Style,
    /// Number of the spoiler that hides the text, counted from the start of
    /// the message.
    pub spoiler: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpanKind {
    Text(String),
    Code(String),
    /// The address always starts with `http://` or `https://`.
    Link {
        text: String,
        url: String,
    },
    User(UserId),
    Role(RoleId),
    Channel(ChannelId),
    /// `@everyone` or `@here`, with the sign.
    Everyone(&'static str),
    /// An emoji of some server, never one of a font.
    Emoji(Emoji),
    /// Seconds since the Unix epoch and the letter that chooses the format.
    Time {
        seconds: i64,
        format: char,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style(u8);

impl Style {
    pub const PLAIN: Self = Self(0);
    pub const BOLD: Self = Self(1);
    pub const ITALIC: Self = Self(1 << 1);
    pub const UNDERLINE: Self = Self(1 << 2);
    pub const STRIKE: Self = Self(1 << 3);

    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

impl BitOr for Style {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl BitOrAssign for Style {
    fn bitor_assign(&mut self, other: Self) {
        self.0 |= other.0;
    }
}

const FENCE: &str = "```";

/// Styles inside styles are followed this deep.
const MAX_DEPTH: u8 = 8;

pub fn parse(text: &str) -> Vec<Block> {
    let mut spoilers = 0;
    blocks(text, true, &mut spoilers)
}

fn blocks(text: &str, may_quote: bool, spoilers: &mut u32) -> Vec<Block> {
    let mut found = Vec::new();
    // The lines of a paragraph that is not finished yet.
    let mut paragraph = 0..0;
    let mut at = 0;
    // Where the current line ends, with the line break. One line can hold many
    // pieces of code, so it is not searched for after each of them.
    let mut line_end = 0;
    let mut may_have_code = true;

    let flush = |range: std::ops::Range<usize>, found: &mut Vec<Block>, spoilers: &mut u32| {
        let text = text[range].trim_matches('\n');
        if !text.trim().is_empty() {
            found.push(Block::Text(spans(text, spoilers)));
        }
    };

    while at < text.len() {
        let rest = &text[at..];
        if may_quote && let Some(quote) = rest.strip_prefix(">>> ") {
            flush(paragraph, &mut found, spoilers);
            found.push(Block::Quote(blocks(quote, false, spoilers)));
            return found;
        }
        if may_quote && rest.starts_with("> ") {
            flush(paragraph, &mut found, spoilers);
            let mut quote = String::new();
            while let Some(line) = text[at..].strip_prefix("> ") {
                let line = first_line(line);
                quote.push_str(line);
                at += 2 + line.len();
            }
            found.push(Block::Quote(blocks(&quote, false, spoilers)));
            paragraph = at..at;
            continue;
        }

        if line_end <= at {
            line_end = at + first_line(rest).len();
        }
        let line = &text[at..line_end];
        if may_have_code && let Some(start) = line.find(FENCE) {
            let code_start = at + start + FENCE.len();
            match text[code_start..].find(FENCE) {
                Some(length) if !text[code_start..][..length].trim().is_empty() => {
                    flush(paragraph.start..at + start, &mut found, spoilers);
                    found.push(Block::Code(code(&text[code_start..][..length])));
                    at = code_start + length + FENCE.len();
                    at += usize::from(text[at..].starts_with('\n'));
                    paragraph = at..at;
                    continue;
                }
                Some(_) => {}
                None => may_have_code = false,
            }
        }
        if let Some(block) = line_block(line, spoilers) {
            flush(paragraph, &mut found, spoilers);
            found.push(block);
            at += line.len();
            paragraph = at..at;
        } else {
            at += line.len();
            paragraph.end = at;
        }
    }
    flush(paragraph, &mut found, spoilers);
    found
}

/// With the line break.
fn first_line(text: &str) -> &str {
    match text.find('\n') {
        Some(end) => &text[..=end],
        None => text,
    }
}

/// Drops the name of the language and the empty lines around the code.
fn code(text: &str) -> String {
    let text = match text.split_once('\n') {
        Some((language, code))
            if !code.trim().is_empty()
                && language
                    .chars()
                    .all(|it| it.is_ascii_alphanumeric() || "+-_.#".contains(it)) =>
        {
            code
        }
        _ => text,
    };
    text.trim_start_matches('\n').trim_end().to_owned()
}

fn line_block(line: &str, spoilers: &mut u32) -> Option<Block> {
    let line = line.trim_end();
    for (prefix, level) in [("# ", 1), ("## ", 2), ("### ", 3)] {
        if let Some(text) = line.strip_prefix(prefix) {
            let text = spans(text.trim_start(), spoilers);
            return Some(Block::Heading { level, text });
        }
    }
    if let Some(text) = line.strip_prefix("-# ") {
        return Some(Block::Small(spans(text.trim_start(), spoilers)));
    }

    let item = line.trim_start_matches(' ');
    let depth = ((line.len() - item.len()).div_ceil(2)).min(10) as u8;
    let (number, text) = if let Some(text) = item.strip_prefix("- ").or(item.strip_prefix("* ")) {
        (None, text)
    } else {
        let (number, text) = item.split_once(". ")?;
        if number.len() > 9 || !number.bytes().all(|it| it.is_ascii_digit()) {
            return None;
        }
        (Some(number.parse().ok()?), text)
    };
    let text = text.trim_start();
    (!text.is_empty()).then(|| Block::ListItem {
        depth,
        number,
        text: spans(text, spoilers),
    })
}

fn spans(text: &str, spoilers: &mut u32) -> Vec<Span> {
    let mut output = Output {
        spans: Vec::new(),
        spoilers,
    };
    inline(text, Style::PLAIN, None, 0, &mut output);
    output.spans
}

struct Output<'a> {
    spans: Vec<Span>,
    spoilers: &'a mut u32,
}

impl Output<'_> {
    fn push(&mut self, kind: SpanKind, style: Style, spoiler: Option<u32>) {
        if let SpanKind::Text(text) = &kind {
            if text.is_empty() {
                return;
            }
            if let Some(Span {
                kind: SpanKind::Text(last),
                style: last_style,
                spoiler: last_spoiler,
            }) = self.spans.last_mut()
                && (*last_style, *last_spoiler) == (style, spoiler)
            {
                last.push_str(text);
                return;
            }
        }
        self.spans.push(Span {
            kind,
            style,
            spoiler,
        });
    }
}

/// What is known to be absent from the rest of the text, so that it is not
/// searched for again at every sign.
#[derive(Default)]
struct Absent {
    /// Pairs of `*`, `_`, `~` and `|`.
    pairs: Vec<u8>,
    /// Lengths of rows of backticks.
    ticks: Vec<usize>,
    link: bool,
}

fn inline(text: &str, style: Style, spoiler: Option<u32>, depth: u8, output: &mut Output<'_>) {
    let bytes = text.as_bytes();
    let mut absent = Absent::default();
    let mut plain = 0;
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let rest = &text[at..];
        // Every branch that finds something says where it ends.
        let end = match byte {
            b'\\' => {
                let escaped = bytes.get(at + 1).is_some_and(u8::is_ascii_punctuation);
                if escaped {
                    output.push(SpanKind::Text(text[plain..at].into()), style, spoiler);
                    plain = at + 1;
                }
                at += 1 + usize::from(escaped);
                continue;
            }
            b'*' | b'_' | b'~' | b'|' => {
                let run = run_length(rest, byte);
                let found = (run <= 3 && depth < MAX_DEPTH)
                    .then(|| styled(text, at, byte, run, &mut absent))
                    .flatten();
                let Some((inner, added)) = found else {
                    // A part of a long row means nothing either, but `**` can
                    // be closed even where `***` cannot.
                    at += if run > 3 { run } else { 1 };
                    continue;
                };
                output.push(SpanKind::Text(text[plain..at].into()), style, spoiler);
                let inner_spoiler = if byte == b'|' && spoiler.is_none() {
                    *output.spoilers += 1;
                    Some(*output.spoilers - 1)
                } else {
                    spoiler
                };
                let width = inner.start - at;
                inline(
                    &text[inner.clone()],
                    style | added,
                    inner_spoiler,
                    depth + 1,
                    output,
                );
                at = inner.end + width;
                plain = at;
                continue;
            }
            b'`' => {
                let run = run_length(rest, b'`');
                match inline_code(rest, run, &mut absent) {
                    Some((code, length)) => Some((SpanKind::Code(code), length)),
                    None => {
                        at += run;
                        continue;
                    }
                }
            }
            b'<' => angle(rest),
            b'[' if !absent.link => masked_link(rest, &mut absent),
            b'h' => bare_link(rest).map(|url| {
                let kind = SpanKind::Link {
                    text: url.to_owned(),
                    url: url.to_owned(),
                };
                (kind, url.len())
            }),
            b'@' => ["@everyone", "@here"]
                .into_iter()
                .find(|it| rest.starts_with(it))
                .map(|it| (SpanKind::Everyone(it), it.len())),
            _ => None,
        };
        match end {
            Some((kind, length)) => {
                output.push(SpanKind::Text(text[plain..at].into()), style, spoiler);
                output.push(kind, style, spoiler);
                at += length;
                plain = at;
            }
            // Only ASCII starts anything, so this may stop inside a letter,
            // and the next step passes over it.
            None => {
                at += 1;
                while !text.is_char_boundary(at) {
                    at += 1;
                }
            }
        }
    }
    output.push(SpanKind::Text(text[plain..].into()), style, spoiler);
}

fn run_length(text: &str, byte: u8) -> usize {
    text.bytes().take_while(|it| *it == byte).count()
}

/// Finds the end of `**bold**` and the like. Returns the text inside.
fn styled(
    text: &str,
    at: usize,
    sign: u8,
    run: usize,
    absent: &mut Absent,
) -> Option<(std::ops::Range<usize>, Style)> {
    if matches!(sign, b'*' | b'_')
        && let Some(end) = single_end(text, at, sign)
    {
        return Some((at + 1..end, Style::ITALIC));
    }
    if run < 2 || absent.pairs.contains(&sign) {
        return None;
    }
    let Some(end) = pair_end(text, at + 2, sign) else {
        absent.pairs.push(sign);
        return None;
    };
    let style = match sign {
        b'*' => Style::BOLD,
        b'_' => Style::UNDERLINE,
        b'~' => Style::STRIKE,
        _ => Style::PLAIN,
    };
    Some((at + 2..end, style))
}

/// The end of `*italic*`. Pairs of the sign inside belong to other styles.
fn single_end(text: &str, at: usize, sign: u8) -> Option<usize> {
    let bytes = text.as_bytes();
    let is_word = |it: Option<char>| it.is_some_and(|it| it.is_alphanumeric() || it == '_');
    let start = at + 1;
    let opens = if sign == b'_' {
        !is_word(text[..at].chars().next_back())
    } else {
        !text[start..].starts_with(char::is_whitespace)
    };
    if !opens {
        return None;
    }
    let mut end = start;
    while let Some(&byte) = bytes.get(end) {
        if byte == b'\\' {
            end += 2;
        } else if byte != sign {
            end += 1;
        } else if bytes.get(end + 1) == Some(&sign) {
            end += 2;
        } else {
            let closes = if sign == b'_' {
                !is_word(text[end + 1..].chars().next())
            } else {
                !bytes[end - 1].is_ascii_whitespace()
            };
            return (closes && end > start).then_some(end);
        }
    }
    None
}

fn pair_end(text: &str, start: usize, sign: u8) -> Option<usize> {
    let bytes = text.as_bytes();
    let mut end = start;
    while end + 1 < bytes.len() {
        if bytes[end] == b'\\' {
            end += 2;
            continue;
        }
        let is_pair = bytes[end] == sign && bytes[end + 1] == sign;
        // In `**bold *both***` the last two signs close the outer style.
        let is_last = !matches!(sign, b'*' | b'_') || bytes.get(end + 2) != Some(&sign);
        if is_pair && is_last && end > start {
            return Some(end);
        }
        end += 1;
    }
    None
}

/// `text` starts with `run` backticks; the code ends at the next row of the
/// same length.
fn inline_code(text: &str, run: usize, absent: &mut Absent) -> Option<(String, usize)> {
    if absent.ticks.contains(&run) {
        return None;
    }
    let mut at = run;
    while let Some(next) = text[at..].find('`') {
        let end = at + next;
        let length = run_length(&text[end..], b'`');
        if length == run {
            let code = &text[run..end];
            // The spaces in `` `a` `` only keep the signs apart.
            let code = code
                .strip_prefix(' ')
                .and_then(|it| it.strip_suffix(' '))
                .filter(|it| it.starts_with('`') || it.ends_with('`'))
                .unwrap_or(code);
            return Some((code.to_owned(), end + run));
        }
        at = end + length;
    }
    absent.ticks.push(run);
    None
}

/// Everything that Discord writes as `<...>`.
fn angle(text: &str) -> Option<(SpanKind, usize)> {
    if text[1..].starts_with("http") {
        let end = 1 + text[1..].find(|it| it == '>' || ends_address(it))?;
        if !text[end..].starts_with('>') {
            return None;
        }
        let url = web_address(&text[1..end])?.to_owned();
        let text = url.clone();
        return Some((SpanKind::Link { text, url }, end + 1));
    }
    // Names of emoji have up to 32 letters and identifiers up to 20 digits.
    let end = text.bytes().take(80).position(|it| it == b'>')?;
    let id = |text: &str| text.parse::<Snowflake>().ok();
    let inside = &text[1..end];
    let kind = if let Some(it) = inside.strip_prefix("@&") {
        SpanKind::Role(RoleId(id(it)?))
    } else if let Some(it) = inside.strip_prefix("@!").or(inside.strip_prefix('@')) {
        SpanKind::User(UserId(id(it)?))
    } else if let Some(it) = inside.strip_prefix('#') {
        SpanKind::Channel(ChannelId(id(it)?))
    } else if let Some(it) = inside.strip_prefix("t:") {
        let (seconds, format) = it.split_once(':').unwrap_or((it, "f"));
        let mut letters = format.chars();
        let format = letters.next().filter(|it| "tTdDfFR".contains(*it))?;
        if letters.next().is_some() {
            return None;
        }
        SpanKind::Time {
            seconds: seconds.parse().ok()?,
            format,
        }
    } else {
        let animated = inside.starts_with('a');
        let it = inside.strip_prefix('a').unwrap_or(inside);
        let (name, emoji) = it.strip_prefix(':')?.split_once(':')?;
        let id = EmojiId(id(emoji)?);
        let is_name = |it: char| it.is_ascii_alphanumeric() || it == '_';
        if name.is_empty() || !name.chars().all(is_name) {
            return None;
        }
        SpanKind::Emoji(Emoji::Custom {
            id,
            name: name.to_owned(),
            animated,
        })
    };
    Some((kind, end + 1))
}

fn ends_address(sign: char) -> bool {
    sign == '<' || sign.is_whitespace() || sign.is_control()
}

fn starts_address(text: &str) -> bool {
    text.strip_prefix("https://")
        .or(text.strip_prefix("http://"))
        .is_some_and(|host| host.starts_with(|it: char| it.is_alphanumeric() || it == '['))
}

/// Only addresses for a browser: anything else could start a program.
fn web_address(text: &str) -> Option<&str> {
    (starts_address(text) && !text.contains(ends_address)).then_some(text)
}

fn bare_link(text: &str) -> Option<&str> {
    if !starts_address(text) {
        return None;
    }
    let end = text.find(ends_address).unwrap_or(text.len());
    let mut url = &text[..end];
    // How many `)` at the end belong to the sentence around the address.
    let count = |sign: char| url.matches(sign).count();
    let mut extra = count(')').saturating_sub(count('('));
    loop {
        if url.ends_with(['.', ',', ':', ';', '"', '\'', ']', '!', '?']) {
            url = &url[..url.len() - 1];
        } else if extra > 0 && url.ends_with(')') {
            url = &url[..url.len() - 1];
            extra -= 1;
        } else {
            return web_address(url);
        }
    }
}

/// `[text](address)`, also with `<address>` or a title after the address.
fn masked_link(text: &str, absent: &mut Absent) -> Option<(SpanKind, usize)> {
    let middle = text[1..].find(['[', ']', '\n']).map(|it| it + 1);
    let Some(middle) = middle else {
        absent.link = true;
        return None;
    };
    let target = text[middle..].strip_prefix("](")?;
    let target_start = middle + 2;
    let mut open = 1;
    let mut end = None;
    for (index, sign) in target.char_indices() {
        match sign {
            '(' => open += 1,
            ')' => open -= 1,
            // The next link: this one was never finished.
            '[' | '\n' => return None,
            _ => {}
        }
        if open == 0 {
            end = Some(index);
            break;
        }
    }
    let inside = &target[..end?];
    let address = inside.split(char::is_whitespace).next()?;
    let address = address
        .strip_prefix('<')
        .and_then(|it| it.strip_suffix('>'))
        .unwrap_or(address);
    let url = web_address(address)?;
    let label = text[1..middle].trim();
    // A text that looks like another address is a way to deceive.
    if label.is_empty() || label.contains("://") {
        return None;
    }
    let kind = SpanKind::Link {
        text: label.to_owned(),
        url: url.to_owned(),
    };
    Some((kind, target_start + inside.len() + 1))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// Writes spans in a short form: `b(...)` for bold and so on.
    fn show(spans: &[Span]) -> String {
        spans
            .iter()
            .map(|span| {
                let text = match &span.kind {
                    SpanKind::Text(text) => text.clone(),
                    SpanKind::Code(code) => format!("code<{code}>"),
                    SpanKind::Link { text, url } if text == url => format!("link<{url}>"),
                    SpanKind::Link { text, url } => format!("link<{text}|{url}>"),
                    SpanKind::User(id) => format!("user<{}>", id.get()),
                    SpanKind::Role(id) => format!("role<{}>", id.get()),
                    SpanKind::Channel(id) => format!("channel<{}>", id.get()),
                    SpanKind::Everyone(text) => format!("all<{text}>"),
                    SpanKind::Emoji(emoji) => format!("emoji{emoji}"),
                    SpanKind::Time { seconds, format } => format!("time<{seconds}{format}>"),
                };
                let marks: String = [
                    (Style::BOLD, 'b'),
                    (Style::ITALIC, 'i'),
                    (Style::UNDERLINE, 'u'),
                    (Style::STRIKE, 's'),
                ]
                .iter()
                .filter(|(style, _)| span.style.contains(*style))
                .map(|(_, mark)| *mark)
                .chain(span.spoiler.and_then(|it| char::from_digit(it, 10)))
                .collect();
                if marks.is_empty() {
                    text
                } else {
                    format!("{marks}({text})")
                }
            })
            .collect()
    }

    fn line(text: &str) -> String {
        match &parse(text)[..] {
            [Block::Text(spans)] => show(spans),
            other => panic!("{text:?} became {other:?}"),
        }
    }

    #[test]
    fn styles() {
        for (text, expected) in [
            ("a **b** c", "a b(b) c"),
            ("*a* _b_", "i(a) i(b)"),
            ("__a__ ~~b~~", "u(a) s(b)"),
            ("***a***", "bi(a)"),
            ("**a *b***", "b(a )bi(b)"),
            ("***a** b*", "bi(a)i( b)"),
            ("__**a**__", "bu(a)"),
            ("**два\nслова**", "b(два\nслова)"),
            ("snake_case_name", "snake_case_name"),
            ("2 * 3 * 4", "2 * 3 * 4"),
            ("**not closed", "**not closed"),
            ("**** ____ ||||", "**** ____ ||||"),
            (r"\*a\* \\ \a", r"*a* \ \a"),
            (r"**a\** b", r"*i(a*) b"),
        ] {
            assert_eq!(line(text), expected, "{text}");
        }
    }

    #[test]
    fn spoilers_are_numbered() {
        assert_eq!(line("||a|| b ||**c** d||"), "0(a) b b1(c)1( d)");
    }

    #[test]
    fn code_keeps_its_signs() {
        assert_eq!(line("`**a**` b"), "code<**a**> b");
        assert_eq!(line("`` `a` ``"), "code<`a`>");
        assert_eq!(line("a ` b"), "a ` b");
        let code = |text: &str| vec![Block::Code(text.to_owned())];
        assert_eq!(parse("```rust\nfn main() {}\n```"), code("fn main() {}"));
        assert_eq!(parse("```\n  a\n\n  b\n```"), code("  a\n\n  b"));
        assert_eq!(parse("```one line```"), code("one line"));
        assert_eq!(parse("```rust```"), code("rust"));
        assert_eq!(parse("a ```b``` c").len(), 3);
        assert_eq!(line("``` not closed"), "``` not closed");
    }

    #[test]
    fn links() {
        for (text, expected) in [
            ("see https://a.b/c_d_e.", "see link<https://a.b/c_d_e>."),
            ("(https://a.b/c)", "(link<https://a.b/c>)"),
            ("https://a.b/c_(d)", "link<https://a.b/c_(d)>"),
            ("**https://a.b**", "b(link<https://a.b>)"),
            ("<https://a.b>", "link<https://a.b>"),
            ("[a b](https://a.b)", "link<a b|https://a.b>"),
            ("[a](<https://a.b> \"title\")", "link<a|https://a.b>"),
            ("[a](javascript:alert)", "[a](javascript:alert)"),
            ("[a](file:///etc)", "[a](file:///etc)"),
            ("http:// https://", "http:// https://"),
        ] {
            assert_eq!(line(text), expected, "{text}");
        }
        assert_eq!(
            line("[https://good.com](https://bad.com)"),
            "[link<https://good.com](https://bad.com)>",
            "the real address stays visible"
        );
    }

    #[test]
    fn mentions_and_other_tags() {
        for (text, expected) in [
            (
                "<@1> <@!2> <@&3> <#4>",
                "user<1> user<2> role<3> channel<4>",
            ),
            ("<:fire:5> <a:wave:6>", "emoji<:fire:5> emoji<a:wave:6>"),
            ("<t:100> <t:-5:R>", "time<100f> time<-5R>"),
            ("@everyone and @here", "all<@everyone> and all<@here>"),
            ("<@x> <t:1:z> <:a b:1> <", "<@x> <t:1:z> <:a b:1> <"),
            ("`<@1>`", "code<<@1>>"),
        ] {
            assert_eq!(line(text), expected, "{text}");
        }
    }

    #[test]
    fn blocks_of_lines() {
        let shown: Vec<String> = parse(
            "# Title\n### Small *title*\n-# note\ntext\nmore\n\n- one\n  - two\n12. three\n\
             > quote\n> **more**\nafter\n>>> all\n# the\n> rest",
        )
        .iter()
        .map(show_block)
        .collect();
        assert_eq!(
            shown,
            [
                "h1 Title",
                "h3 Small i(title)",
                "small note",
                "text\nmore",
                "0- one",
                "1- two",
                "0:12 three",
                "quote[quote\nb(more)]",
                "after",
                "quote[all;h1 the;> rest]",
            ]
        );
        assert_eq!(line("#no space"), "#no space");
        assert_eq!(line("1.5 and 2"), "1.5 and 2");
        assert!(parse(" \n\n ").is_empty());
    }

    fn show_block(block: &Block) -> String {
        match block {
            Block::Text(text) => show(text),
            Block::Heading { level, text } => format!("h{level} {}", show(text)),
            Block::Small(text) => format!("small {}", show(text)),
            Block::ListItem {
                depth,
                number: None,
                text,
            } => format!("{depth}- {}", show(text)),
            Block::ListItem {
                depth,
                number: Some(number),
                text,
            } => format!("{depth}:{number} {}", show(text)),
            Block::Quote(blocks) => {
                let inner: Vec<_> = blocks.iter().map(show_block).collect();
                format!("quote[{}]", inner.join(";"))
            }
            Block::Code(code) => format!("code {code}"),
        }
    }

    /// Nothing may crash or take long. The texts are ten times longer than
    /// Discord allows, so a quadratic search would show.
    #[test]
    fn strange_texts_are_fast() {
        let pieces = [
            "*",
            "**",
            "***",
            "_",
            "__",
            "~~",
            "||",
            "`",
            "``",
            "```",
            "[",
            "[a](",
            "](",
            "<",
            "<@",
            "<http",
            "\\",
            "> ",
            ">>> ",
            "- ",
            "# ",
            "\n",
            "a",
            "é",
            "🔥",
            " ",
            "https://a(",
            "http://",
            "@everyone",
            "*a **b",
            "_a __b",
            "`a ``b ",
            "**a",
            "[a](b",
            "(",
            ")",
        ];
        let mut slowest = (Duration::ZERO, String::new());
        let mut check = |text: String| {
            let started = Instant::now();
            parse(&text);
            let time = started.elapsed();
            if time > slowest.0 {
                slowest = (time, text.chars().take(40).collect());
            }
        };
        for first in pieces {
            for second in pieces {
                check(format!("{first}{second}").repeat(40_000 / (first.len() + second.len())));
                check(first.repeat(20_000 / first.len()) + &second.repeat(20_000 / second.len()));
            }
        }
        assert!(slowest.0 < Duration::from_secs(2), "{slowest:?}");
    }
}
