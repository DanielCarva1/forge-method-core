//! Presentation choices only. Layout and work/session state are independent.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Obsidian,
    Painting,
    Tide,
}
impl Style {
    pub const ALL: [Self; 3] = [Self::Obsidian, Self::Painting, Self::Tide];
    pub fn read(preferences: &serde_json::Value) -> Self {
        match preferences["style"].as_str() {
            Some("pintura" | "tinta") => Self::Painting,
            Some("mare") => Self::Tide,
            _ => Self::Obsidian,
        }
    }
    pub fn id(self) -> &'static str {
        match self {
            Self::Obsidian => "obsidiana",
            Self::Painting => "pintura",
            Self::Tide => "mare",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Obsidian => tr!("Obsidian", "Obsidiana"),
            Self::Painting => tr!("Painting", "Pintura"),
            Self::Tide => tr!("Tide", "Maré"),
        }
    }
    pub fn title_font(self) -> &'static str {
        if self == Self::Painting {
            "Georgia"
        } else {
            "Segoe UI"
        }
    }
    pub fn canvas(self, dark: bool) -> Hsla {
        rgb(match (self, dark) {
            (Self::Obsidian, true) => 0x111313,
            (Self::Obsidian, false) => 0xd4d3cf,
            (Self::Painting, true) => 0x071e23,
            (Self::Painting, false) => 0xa8c5c2,
            (Self::Tide, true) => 0x061f26,
            (Self::Tide, false) => 0xc5d9d7,
        })
        .into()
    }
    pub fn material(self) -> usize {
        usize::from(self != Self::Obsidian)
    }
    pub fn chrome(self) -> Hsla {
        rgb(if self == Self::Obsidian {
            0xe7c6a0
        } else {
            0xd7eddf
        })
        .into()
    }
}
pub fn is_dark(preferences: &serde_json::Value, cx: &App) -> bool {
    match preferences["theme"].as_str() {
        Some("dark") => true,
        Some("light") => false,
        _ => cx.window_appearance() != WindowAppearance::Light,
    }
}
pub fn apply(preferences: &serde_json::Value, cx: &mut App) {
    let style = Style::read(preferences);
    let dark = is_dark(preferences, cx);
    // Pintura uses paper reading surfaces inside an ink workspace.
    let paper = style == Style::Painting || !dark;
    Theme::change(
        if paper {
            ThemeMode::Light
        } else {
            ThemeMode::Dark
        },
        None,
        cx,
    );
    Theme::update(cx, |theme| {
        theme.font_family = if cfg!(windows) {
            "Segoe UI"
        } else {
            ".SystemUIFont"
        }
        .into();
        theme.radius = px(6.);
        theme.radius_lg = px(10.);
        theme.font_size = px(18.);
        let (surface, foreground, muted, secondary, border, accent, hover, active) =
            match (style, dark) {
                (Style::Obsidian, true) => (
                    0x1e2121, 0xf0eee7, 0xb1b4ae, 0x2a2e2e, 0x454b49, 0xe7a775, 0xf6bb8e, 0xc38a5f,
                ),
                (Style::Obsidian, false) => (
                    0xf3f1ec, 0x242724, 0x60665e, 0xe4e1da, 0xa1a69e, 0x8a461c, 0x733711, 0x613113,
                ),
                (Style::Painting, _) => (
                    0xf3e9db, 0x35222a, 0x75616a, 0xe7d9ca, 0xb7a298, 0x71374c, 0x8a455e, 0x59293a,
                ),
                (Style::Tide, true) => (
                    0x10323a, 0xe9f2eb, 0xb1cbc9, 0x1a4148, 0x3a6066, 0xe4e99c, 0xf1f4b2, 0xbcc775,
                ),
                (Style::Tide, false) => (
                    0xe7f0e9, 0x153b40, 0x496a69, 0xd3e3dc, 0x88aaa7, 0x315c38, 0x244a2a, 0x1a3b21,
                ),
            };
        let c = &mut theme.colors;
        c.background = rgb(surface).into();
        c.foreground = rgb(foreground).into();
        c.muted = rgb(secondary).into();
        c.muted_foreground = rgb(muted).into();
        c.border = rgb(border).into();
        c.input = c.border;
        c.primary = rgb(accent).into();
        c.primary_hover = rgb(hover).into();
        c.primary_active = rgb(active).into();
        c.primary_foreground = rgb(if paper { 0xfffaf0 } else { 0x182522 }).into();
        if preferences["contrast"] == true {
            c.foreground = rgb(if paper { 0x151515 } else { 0xffffff }).into();
            c.muted_foreground = c.foreground;
            c.border = c.foreground.opacity(0.65);
        }
        c.button_primary = c.primary;
        c.button_primary_hover = c.primary_hover;
        c.button_primary_active = c.primary_active;
        c.button_primary_foreground = c.primary_foreground;
        c.secondary = c.muted;
        c.secondary_foreground = c.foreground;
        c.secondary_hover = c.border.opacity(0.3);
        c.secondary_active = c.border.opacity(0.45);
        c.button_secondary = c.secondary;
        c.button_secondary_hover = c.secondary_hover;
        c.button_secondary_active = c.secondary_active;
        c.button_secondary_foreground = c.foreground;
        c.button = c.background;
        c.button_foreground = c.foreground;
        c.button_hover = c.secondary_hover;
        c.button_active = c.secondary_active;
        c.accent = c.secondary;
        c.accent_foreground = c.foreground;
        c.ring = c.primary;
        c.caret = c.primary;
        c.link = c.primary;
        c.link_hover = c.primary_hover;
        c.link_active = c.primary_active;
        c.selection = c.primary.opacity(0.2);
        c.popover = c.background;
        c.popover_foreground = c.foreground;
        c.list = c.background;
        c.list_hover = c.secondary_hover;
        c.list_active = c.muted;
        c.list_active_border = c.primary;
        c.scrollbar_thumb = c.border;
        c.scrollbar_thumb_hover = c.primary;
        c.drag_border = c.primary;
        c.drop_target = c.primary.opacity(0.15);
    });
}
