use ratatui::style::Color;

/// Gruvbox dark, mapped onto the roles the UI actually needs. `accent` (focus,
/// selection text, progress fill) lives separately on `AppState` since it stays
/// user-configurable via `accent_color`; everything here is fixed.
#[derive(Clone, Copy)]
pub struct Theme {
    /// app-wide background, painted once behind everything else
    pub bg: Color,
    /// background of the selected row in a focused list
    pub selection_bg: Color,
    /// primary text
    pub fg: Color,
    /// secondary/placeholder text: hints, inactive toggles, unfocused borders
    pub fg_dim: Color,
    /// unfocused border
    pub border: Color,
    /// the row that's actually playing, when it isn't also the selected one
    pub playing: Color,
    pub error: Color,
    pub info: Color,
}

/// <https://github.com/morhetz/gruvbox> dark palette, bright variants for the
/// colors meant to stand out against `bg`
impl Theme {
    pub const fn gruvbox() -> Self {
        Self {
            bg: Color::Rgb(0x28, 0x28, 0x28),
            selection_bg: Color::Rgb(0x50, 0x49, 0x45),
            fg: Color::Rgb(0xeb, 0xdb, 0xb2),
            fg_dim: Color::Rgb(0xa8, 0x99, 0x84),
            border: Color::Rgb(0x66, 0x5c, 0x54),
            playing: Color::Rgb(0xb8, 0xbb, 0x26),
            error: Color::Rgb(0xfb, 0x49, 0x34),
            info: Color::Rgb(0x83, 0xa5, 0x98),
        }
    }

    /// the default accent (`accent_color` in the config): gruvbox's bright orange
    pub const fn default_accent() -> Color {
        Color::Rgb(0xfe, 0x80, 0x19)
    }
}

pub const THEME: Theme = Theme::gruvbox();

/// blends two RGB colors; `t` is clamped to 0.0 (`a`) ..= 1.0 (`b`)
pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    let Color::Rgb(ar, ag, ab) = a else { return a };
    let Color::Rgb(br, bg, bb) = b else { return a };
    let t = t.clamp(0.0, 1.0);
    let lerp = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color::Rgb(lerp(ar, br), lerp(ag, bg), lerp(ab, bb))
}

/// the visualizer's color for a bar at frequency position `t` (0.0 = bass, 1.0 =
/// treble). `level` (that bar's own height, 0.0..=1.0) does two things: quiet bars
/// fade toward the background rather than showing full-brightness color at zero
/// height, and loud ones flash toward a hot highlight on top of their frequency
/// hue, so a popping bar visibly changes color rather than just getting brighter
pub fn frequency_color(t: f32, level: f32) -> Color {
    const BASS: Color = Color::Rgb(0xfe, 0x80, 0x19);
    const MID: Color = Color::Rgb(0xfa, 0xbd, 0x2f);
    const TREBLE: Color = Color::Rgb(0x8e, 0xc0, 0x7c);
    /// what a bar flashes toward as it pops: gruvbox's brightest, warmest fg
    const HOT: Color = Color::Rgb(0xfb, 0xf1, 0xc7);
    /// level above which a bar starts flashing hot; below it, pure frequency hue
    const POP_THRESHOLD: f32 = 0.6;

    let t = t.clamp(0.0, 1.0);
    let hue = if t < 0.5 {
        lerp_color(BASS, MID, t * 2.0)
    } else {
        lerp_color(MID, TREBLE, (t - 0.5) * 2.0)
    };
    let level = level.clamp(0.0, 1.0);
    let pop = ((level - POP_THRESHOLD) / (1.0 - POP_THRESHOLD)).clamp(0.0, 1.0);
    let hue = lerp_color(hue, HOT, pop);
    lerp_color(THEME.bg, hue, level.max(0.15))
}
