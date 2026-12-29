use nsh_core::prelude::*;

/// Semantic color palette matching Paws Graphite Lime (`theme.json` light + dark).
pub struct Palette;

impl Palette {
    pub const BACKGROUND: AdaptiveColor = AdaptiveColor::rgb(0xf6f6f9, 0x16191f);
    pub const PANEL: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x1f2228);
    pub const QR_CANVAS: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0xffffff);
    pub const TEXT: AdaptiveColor = AdaptiveColor::rgb(0x101319, 0xeeeff1);
    pub const MUTED: AdaptiveColor = AdaptiveColor::rgb(0x5f636a, 0x9a9ea5);
    pub const FAINT: AdaptiveColor = AdaptiveColor::rgb(0x9a9da3, 0x6b6f76);
    pub const BORDER: AdaptiveColor = AdaptiveColor::rgb(0xcacbcd, 0x31343a);
    pub const ACCENT: AdaptiveColor = AdaptiveColor::rgb(0x4a840a, 0xc8f26d);
    pub const PRIMARY_TEXT: AdaptiveColor = AdaptiveColor::rgb(0x13160c, 0x13160c);
    pub const BRAND_FILL: AdaptiveColor = AdaptiveColor::rgb(0xc6ef6a, 0xc4ec6a);
    pub const BRAND_HOVER: AdaptiveColor = AdaptiveColor::rgb(0xcef27a, 0xccf079);
    pub const BRAND_PRESSED: AdaptiveColor = AdaptiveColor::rgb(0xb6e058, 0xb5de5a);
    pub const BRAND_BORDER: AdaptiveColor = AdaptiveColor::rgb(0x9cc43a, 0x6b8f22);
    pub const STOP_FILL: AdaptiveColor = AdaptiveColor::rgb(0xd43a4a, 0xe04352);
    pub const STOP_HOVER: AdaptiveColor = AdaptiveColor::rgb(0xdb4353, 0xe6505e);
    pub const STOP_PRESSED: AdaptiveColor = AdaptiveColor::rgb(0xc33140, 0xcc3644);
    pub const STOP_BORDER: AdaptiveColor = AdaptiveColor::rgb(0xb32837, 0x8f202b);
    pub const ON_STOP: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0xffffff);
    pub const SOFT: AdaptiveColor = AdaptiveColor::rgb(0xeeeff2, 0x2a2d33);
    pub const FIELD: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x16191f);
    pub const FIELD_BORDER: AdaptiveColor = AdaptiveColor::rgb(0xc1c2c4, 0x393c42);
    pub const RAISED: AdaptiveColor = AdaptiveColor::rgb(0xf3f4f7, 0x33353b);
    pub const RAISED_HOVER: AdaptiveColor = AdaptiveColor::rgb(0xf8f8fb, 0x383a40);
    pub const RAISED_PRESSED: AdaptiveColor = AdaptiveColor::rgb(0xedeef1, 0x2e3036);
    pub const TRACK: AdaptiveColor = AdaptiveColor::rgb(0xe9eaed, 0x33363c);
    pub const TRACK_BORDER: AdaptiveColor = AdaptiveColor::rgb(0xcacbcd, 0x3d4046);
    pub const KNOB: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0xe4e5e8);
    pub const CODE: AdaptiveColor = AdaptiveColor::rgb(0x2a2d33, 0xd9dde3);
    pub const INFO: AdaptiveColor = AdaptiveColor::rgb(0x3d63d1, 0x7ea8ff);
    pub const DANGER: AdaptiveColor = AdaptiveColor::rgb(0xd43a4a, 0xff6170);
    pub const DANGER_TEXT: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x13160c);
    pub const SUCCESS: AdaptiveColor = AdaptiveColor::rgb(0x138a5a, 0x45d49a);
    pub const WARNING: AdaptiveColor = AdaptiveColor::rgb(0xb26a00, 0xffb547);
    pub const VIOLET: AdaptiveColor = AdaptiveColor::rgb(0x6e56c4, 0xb9a2ff);
    pub const RING: AdaptiveColor = AdaptiveColor::rgb(0x4a840a, 0xc8f26d);
    pub const SIDEBAR: AdaptiveColor = AdaptiveColor::rgb(0xecedf0, 0x101319);
    pub const SIDEBAR_ACCENT: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x25282e);
    pub const SIDEBAR_BORDER: AdaptiveColor = AdaptiveColor::rgb(0xdedee1, 0x24272d);
    pub const INSET: AdaptiveColor = AdaptiveColor::rgb(0xf1f2f5, 0x1a1d23);
    pub const LINE: AdaptiveColor = AdaptiveColor::rgb(0xe4e4e7, 0x2d3036);
    pub const POPOVER: AdaptiveColor = AdaptiveColor::rgb(0xf8f8fb, 0x1f2228);
    pub const TOAST: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x252830);
    pub const SELECTED_CONTROL: AdaptiveColor = AdaptiveColor::rgb(0xffffff, 0x4b4f57);
    pub const CHART_DOWNLOAD: AdaptiveColor = Self::ACCENT;
    pub const CHART_UPLOAD: AdaptiveColor = Self::INFO;

    pub fn hover() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0x1013190d), rgba(0xeeeff10d))
    }

    pub fn accent_fill() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0x8cc01d29), rgba(0xc8f26d24))
    }

    pub fn info_fill() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0x3d63d11a), rgba(0x7ea8ff29))
    }

    pub fn warning_fill() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0xb26a001c), rgba(0xffb54729))
    }

    pub fn danger_fill() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0xd43a4a1a), rgba(0xff617029))
    }

    pub fn success_fill() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0x138a5a1a), rgba(0x45d49a29))
    }

    pub fn violet_fill() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0x6e56c41a), rgba(0xb9a2ff29))
    }

    pub fn scrim() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0x00000073), rgba(0x00000099))
    }

    pub fn toast_border() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0x10131914), rgba(0xffffff1c))
    }

    pub fn danger_border() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0xd43a4a33), rgba(0xff61703d))
    }

    pub fn ring_halo() -> AdaptiveColor {
        AdaptiveColor::new(rgba(0x4a840a2e), rgba(0xc8f26d33))
    }
}

pub fn color_with_alpha(c: AdaptiveColor, alpha: f32) -> AdaptiveColor {
    let a = alpha.clamp(0.0, 1.0);
    AdaptiveColor {
        light: Hsla { a, ..c.light },
        dark: Hsla { a, ..c.dark },
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum StatusTone {
    #[default]
    Neutral,
    Info,
    Brand,
    Success,
    Warning,
    Danger,
}

impl StatusTone {
    pub fn text_color(self) -> AdaptiveColor {
        match self {
            Self::Brand => Palette::ACCENT,
            Self::Info => Palette::INFO,
            Self::Success => Palette::SUCCESS,
            Self::Warning => Palette::WARNING,
            Self::Danger => Palette::DANGER,
            Self::Neutral => Palette::MUTED,
        }
    }

    pub fn badge_text_color(self) -> AdaptiveColor {
        match self {
            Self::Neutral => Palette::TEXT,
            other => other.text_color(),
        }
    }

    pub fn background(self) -> AdaptiveColor {
        match self {
            Self::Brand => Palette::accent_fill(),
            Self::Info => Palette::info_fill(),
            Self::Success => Palette::success_fill(),
            Self::Warning => Palette::warning_fill(),
            Self::Danger => Palette::danger_fill(),
            Self::Neutral => Palette::SOFT,
        }
    }

    pub fn dot_color(self) -> AdaptiveColor {
        match self {
            Self::Neutral => Palette::FAINT,
            other => other.text_color(),
        }
    }
}

pub struct StatusColors {
    pub text: AdaptiveColor,
    pub background: AdaptiveColor,
    pub border: AdaptiveColor,
}

pub fn status_colors(tone: StatusTone) -> StatusColors {
    StatusColors {
        text: tone.text_color(),
        background: tone.background(),
        border: Palette::BORDER,
    }
}

pub mod motion {
    use nsh_core::prelude::{KeyframeAnimation, Keyframes};

    pub const SPINNER: KeyframeAnimation = KeyframeAnimation::new(Keyframes::Spin)
        .duration(800.0)
        .frame_rate(30.0);

    pub fn feedback() -> f32 {
        if nsh_core::prelude::reduce_motion() {
            0.0
        } else {
            120.0
        }
    }
}

pub mod spacing {
    pub const XXS: f32 = 2.0;
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 24.0;
    pub const XXL: f32 = 32.0;
    pub const SECTION: f32 = 24.0;
    pub const REGION: f32 = 32.0;
}

pub mod radius {
    pub const DIALOG: f32 = 16.0;
    pub const SHEET: f32 = 20.0;
    pub const FULL: f32 = 999.0;
}

pub fn radius_sm() -> f32 {
    radius_small()
}

pub fn radius_md() -> f32 {
    radius_control()
}

pub mod chrome {
    pub const HEADER: f32 = 52.0;
    pub const TOOLBAR: f32 = 48.0;
    pub const BOTTOM: f32 = 52.0;
}

pub fn pointer() -> bool {
    is_desktop()
}

pub fn radius_small() -> f32 {
    if pointer() { 5.0 } else { 6.0 }
}

pub fn radius_control() -> f32 {
    if pointer() { 7.0 } else { 10.0 }
}

pub fn radius_lg() -> f32 {
    if pointer() { 10.0 } else { 12.0 }
}

pub fn radius_card() -> f32 {
    if pointer() { 10.0 } else { 16.0 }
}

pub fn control_height() -> f32 {
    if pointer() { 28.0 } else { 40.0 }
}

pub fn control_small() -> f32 {
    if pointer() { 24.0 } else { 36.0 }
}

pub fn control_large() -> f32 {
    if pointer() { 34.0 } else { 48.0 }
}

pub fn control_icon() -> f32 {
    if pointer() { 28.0 } else { 40.0 }
}

pub fn control_field() -> f32 {
    if pointer() { 32.0 } else { 46.0 }
}

pub fn control_select() -> f32 {
    if pointer() { 32.0 } else { 44.0 }
}

pub fn control_segment() -> f32 {
    if pointer() { 30.0 } else { 40.0 }
}

pub fn control_segment_small() -> f32 {
    if pointer() { 24.0 } else { 32.0 }
}

pub fn control_compact() -> f32 {
    if pointer() { 24.0 } else { 32.0 }
}

pub fn control_box() -> f32 {
    if pointer() { 16.0 } else { 22.0 }
}

pub fn control_menu_row() -> f32 {
    if pointer() { 26.0 } else { 46.0 }
}

pub fn control_menu_radius() -> f32 {
    if pointer() { 6.0 } else { 10.0 }
}

pub fn control_row_padding() -> f32 {
    if pointer() { 6.0 } else { 12.0 }
}

pub fn control_row() -> f32 {
    let base: f32 = if pointer() { 40.0 } else { 56.0 };
    base.max(20.0 * font_scale().max(1.0) + if pointer() { 16.0 } else { 24.0 })
}

pub fn hit_slop(size: f32) -> f32 {
    if pointer() {
        0.0
    } else {
        ((48.0 - size) / 2.0).max(0.0)
    }
}

pub fn font_xs() -> f32 {
    12.0
}

pub fn font_note() -> f32 {
    if pointer() { 12.0 } else { 13.0 }
}

pub fn font_sm() -> f32 {
    if pointer() { 14.0 } else { 15.0 }
}

pub fn font_section() -> f32 {
    if pointer() { 13.0 } else { 15.0 }
}

pub fn font_md() -> f32 {
    17.0
}

pub fn font_lg() -> f32 {
    18.0
}

pub fn font_xl() -> f32 {
    20.0
}

pub fn font_xxl() -> f32 {
    24.0
}

pub fn use_wide_popover() -> bool {
    idiom() == nsh_core::platform::Idiom::Pad && window().width.0 >= 768.0
}

/// Paws theme tokens registered into `Root::new` so `nsh_base` components
/// (like `Editor`) inherit exact Graphite Lime colors in both light and dark modes.
pub fn paws_tokens() -> Tokens {
    let mut t = Tokens::default();
    for (name, color) in [
        ("background", Palette::BACKGROUND),
        ("foreground", Palette::TEXT),
        ("card", Palette::PANEL),
        ("card-foreground", Palette::TEXT),
        ("popover", Palette::POPOVER),
        ("popover-foreground", Palette::TEXT),
        ("primary", Palette::BRAND_FILL),
        ("primary-foreground", Palette::PRIMARY_TEXT),
        ("secondary", Palette::RAISED),
        ("secondary-foreground", Palette::TEXT),
        ("muted", Palette::SOFT),
        ("muted-foreground", Palette::MUTED),
        ("accent", Palette::BRAND_FILL),
        ("accent-foreground", Palette::PRIMARY_TEXT),
        ("destructive", Palette::DANGER),
        ("destructive-foreground", Palette::DANGER_TEXT),
        ("border", Palette::BORDER),
        ("input", Palette::FIELD_BORDER),
        ("ring", Palette::RING),
        ("chart-1", Palette::CHART_DOWNLOAD),
        ("chart-2", Palette::CHART_UPLOAD),
        ("chart-3", Palette::INFO),
        ("chart-4", Palette::WARNING),
        ("chart-5", Palette::DANGER),
        ("sidebar", Palette::SIDEBAR),
        ("sidebar-foreground", Palette::TEXT),
        ("sidebar-primary", Palette::BRAND_FILL),
        ("sidebar-primary-foreground", Palette::PRIMARY_TEXT),
        ("sidebar-accent", Palette::SIDEBAR_ACCENT),
        ("sidebar-accent-foreground", Palette::TEXT),
        ("sidebar-border", Palette::SIDEBAR_BORDER),
        ("sidebar-ring", Palette::RING),
    ] {
        t.set_color(name, color);
    }
    t.set_number("radius", 12.0);
    t
}
