//! Design tokens: the only place where colors, spacing and font sizes are
//! written as numbers. Views read them through [`ActiveTokens`], so that a
//! user theme can replace all of them later.

use gpui_kit::{
    App, Global, Hsla, Pixels,
    component::{Theme, ThemeMode},
    px, rgb,
};

#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub colors: Colors,
    pub spacing: Spacing,
    pub text: TextSizes,
    pub radius: Radius,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Colors {
    /// Window background, behind everything else.
    pub background: Hsla,
    /// Panels and cards on the background.
    pub surface: Hsla,
    pub border: Hsla,
    pub text: Hsla,
    pub text_muted: Hsla,
    pub accent: Hsla,
    /// Text and icons drawn on the accent color.
    pub on_accent: Hsla,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Spacing {
    pub small: Pixels,
    pub medium: Pixels,
    pub large: Pixels,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TextSizes {
    pub body: Pixels,
    pub title: Pixels,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Radius {
    pub control: Pixels,
    pub panel: Pixels,
}

impl Global for Tokens {}

impl Tokens {
    /// The default theme: warm dark neutrals with an ember accent.
    pub fn dark() -> Self {
        Self {
            colors: Colors {
                background: rgb(0x17141a).into(),
                surface: rgb(0x211c25).into(),
                border: rgb(0x3a3340).into(),
                text: rgb(0xf2edf4).into(),
                text_muted: rgb(0xa79dae).into(),
                accent: rgb(0xff7a3d).into(),
                on_accent: rgb(0x1b0e06).into(),
            },
            spacing: Spacing {
                small: px(8.),
                medium: px(16.),
                large: px(32.),
            },
            text: TextSizes {
                body: px(15.),
                title: px(28.),
            },
            radius: Radius {
                control: px(6.),
                panel: px(12.),
            },
        }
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
        theme.colors.popover = colors.surface;
        theme.colors.popover_foreground = colors.text;
        theme.colors.primary = colors.accent;
        theme.colors.primary_foreground = colors.on_accent;
        theme.font_size = tokens.text.body;
        theme.radius = tokens.radius.control;
        theme.radius_lg = tokens.radius.panel;
    });
    cx.set_global(tokens);
}
