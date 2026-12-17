//! Design tokens: the only place where colors, spacing and font sizes are
//! written as numbers. Views read them through [`ActiveTokens`], so that a
//! user theme can replace all of them later.

use gpui_kit::{
    App, Global, Hsla, Pixels, Size,
    component::{ActiveTheme, Theme, ThemeMode},
    font, px, rgb, rgba, size,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub colors: Colors,
    pub spacing: Spacing,
    pub text: TextSizes,
    pub radius: Radius,
    pub size: Sizes,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    /// Window background, behind everything else.
    pub background: Hsla,
    /// Panels and cards on the background.
    pub surface: Hsla,
    /// The bar with servers, the darkest part of the window.
    pub sidebar: Hsla,
    /// Rows under the pointer.
    pub hover: Hsla,
    /// The open server or channel.
    pub selected: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    /// Behind names of people, roles and channels in a text.
    pub mention: Hsla,
    /// Behind a message that calls the user.
    pub calls_me: Hsla,
    /// Behind code.
    pub code: Hsla,
    /// Covers a spoiler until it is clicked.
    pub spoiler: Hsla,
    /// Covers the window behind an opened picture.
    pub backdrop: Hsla,
    /// Text and icons drawn on the accent color.
    pub on_accent: Hsla,
    /// Errors and failed messages.
    pub danger: Hsla,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spacing {
    pub tiny: Pixels,
    pub small: Pixels,
    pub medium: Pixels,
    pub large: Pixels,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextSizes {
    pub small: Pixels,
    pub body: Pixels,
    /// Code on lines of its own.
    pub code: Pixels,
    pub heading: Pixels,
    /// Biggest headings in messages.
    pub heading_1: Pixels,
    pub heading_2: Pixels,
    /// A message of nothing but emoji.
    pub emoji: Pixels,
    pub title: Pixels,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Radius {
    pub control: Pixels,
    pub panel: Pixels,
}

/// Fixed sizes of the parts of the window.
#[derive(Clone, Debug, PartialEq)]
pub struct Sizes {
    pub server_bar: Pixels,
    pub server_button: Pixels,
    pub channel_list: Pixels,
    pub channel_row: Pixels,
    /// A thread or a post in a list of them.
    pub thread_row: Pixels,
    pub header: Pixels,
    pub avatar: Pixels,
    /// In the list to choose from.
    pub emoji: Pixels,
    pub emoji_choice: Pixels,
    /// The largest sticker.
    pub sticker: Size<Pixels>,
    /// Next to the author of an embed, and an emoji in a reaction.
    pub icon: Pixels,
    /// The largest picture in a message.
    pub picture: Size<Pixels>,
    /// The largest picture in the corner of an embed.
    pub thumbnail: Size<Pixels>,
    /// The widest embed.
    pub embed: Pixels,
    /// The narrowest field that stands next to another one.
    pub embed_field: Pixels,
    pub unread_mark: Pixels,
    pub login_form: Pixels,
    /// The tallest quote of a message in a question about it.
    pub quote: Pixels,
    /// Usual height of a message, for the scrollbar before all are measured.
    pub message_estimate: Pixels,
}

impl Global for Tokens {}

impl Tokens {
    /// The default theme: warm dark neutrals with an ember accent.
    pub fn dark() -> Self {
        Self {
            colors: Colors {
                background: rgb(0x17141a).into(),
                surface: rgb(0x211c25).into(),
                sidebar: rgb(0x100e13).into(),
                hover: rgb(0x2a2430).into(),
                selected: rgb(0x372f3e).into(),
                border: rgb(0x3a3340).into(),
                text: rgb(0xf2edf4).into(),
                text_muted: rgb(0xa79dae).into(),
                accent: rgb(0xff7a3d).into(),
                mention: rgba(0xff7a3d26).into(),
                calls_me: rgba(0xff7a3d14).into(),
                code: rgb(0x100e13).into(),
                spoiler: rgb(0x4a4152).into(),
                backdrop: rgba(0x08070aeb).into(),
                on_accent: rgb(0x1b0e06).into(),
                danger: rgb(0xff6b6b).into(),
            },
            spacing: Spacing {
                tiny: px(4.),
                small: px(8.),
                medium: px(16.),
                large: px(32.),
            },
            text: TextSizes {
                small: px(12.),
                body: px(15.),
                code: px(13.),
                heading: px(17.),
                heading_1: px(23.),
                heading_2: px(20.),
                emoji: px(32.),
                title: px(28.),
            },
            radius: Radius {
                control: px(6.),
                panel: px(12.),
            },
            size: Sizes {
                server_bar: px(72.),
                server_button: px(48.),
                channel_list: px(240.),
                channel_row: px(32.),
                thread_row: px(56.),
                header: px(48.),
                avatar: px(40.),
                emoji: px(26.),
                emoji_choice: px(36.),
                sticker: size(px(160.), px(160.)),
                icon: px(20.),
                picture: size(px(400.), px(300.)),
                thumbnail: size(px(80.), px(80.)),
                embed: px(520.),
                embed_field: px(140.),
                unread_mark: px(8.),
                login_form: px(420.),
                quote: px(96.),
                message_estimate: px(56.),
            },
        }
    }
}

/// Fonts to take when the one of the system has no bold letters.
const FONTS_WITH_BOLD: [&str; 5] = [
    "IBM Plex Sans",
    "Noto Sans",
    "Open Sans",
    "Liberation Sans",
    "DejaVu Sans",
];

/// GPUI 0.3.0 does not make bold letters out of a variable font on Linux, and
/// that is what GNOME's Adwaita Sans is. Such a font is replaced with an
/// installed one that has a bold file of its own.
pub fn choose_font(cx: &mut App) {
    let fonts = cx.text_system();
    let has_bold = |family: &str| {
        let font = font(family.to_owned());
        fonts.resolve_font(&font) != fonts.resolve_font(&font.bold())
    };
    let current = cx.theme().font_family.clone();
    if has_bold(&current) {
        return;
    }
    let installed = fonts.all_font_names();
    let better = FONTS_WITH_BOLD
        .into_iter()
        .find(|family| installed.iter().any(|it| it == family) && has_bold(family));
    if let Some(family) = better {
        Theme::update(cx, |theme| theme.font_family = family.into());
    }
}

/// Short access to the active tokens from any GPUI context.
pub trait ActiveTokens {
    fn tokens(&self) -> &Tokens;
}

impl ActiveTokens for App {
    fn tokens(&self) -> &Tokens {
        self.global::<Tokens>()
    }
}

/// Makes `tokens` active and passes them on to the component library, so that
/// library widgets match our own views.
pub fn apply(tokens: Tokens, cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |theme| {
        let colors = &tokens.colors;
        theme.colors.background = colors.background;
        theme.colors.foreground = colors.text;
        theme.colors.muted_foreground = colors.text_muted;
        theme.colors.border = colors.border;
        theme.colors.input = colors.border;
        theme.colors.ring = colors.accent;
        theme.colors.caret = colors.text;
        theme.colors.danger = colors.danger;
        theme.colors.link = colors.accent;
        theme.colors.secondary = colors.selected;
        theme.colors.secondary_foreground = colors.text;
        theme.colors.accent = colors.hover;
        theme.colors.accent_foreground = colors.text;
        theme.colors.popover = colors.surface;
        theme.colors.popover_foreground = colors.text;
        theme.colors.primary = colors.accent;
        theme.colors.primary_foreground = colors.on_accent;
        theme.colors.primary_hover = colors.accent.opacity(0.9);
        theme.colors.primary_active = colors.accent.opacity(0.8);
        theme.colors.button_primary = theme.colors.primary;
        theme.colors.button_primary_foreground = theme.colors.primary_foreground;
        theme.colors.button_primary_hover = theme.colors.primary_hover;
        theme.colors.button_primary_active = theme.colors.primary_active;
        theme.font_size = tokens.text.body;
        theme.radius = tokens.radius.control;
        theme.radius_lg = tokens.radius.panel;
    });
    cx.set_global(tokens);
}
