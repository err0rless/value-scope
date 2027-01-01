//! Colors, fonts and the style of egui.
//!
//! The ground is porcelain in soft light: brighter than gray, darker than paper, so it neither
//! glares at night nor sinks in daylight. All text is ink on it, and everything else is ink that
//! was thinned. The only colors are red and blue, for where a price goes and for buying and
//! selling. Real money is told by words and by solid ink, never by a color of its own.

use std::sync::Arc;

use eframe::egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, Style, TextStyle, Theme, Vec2, Visuals,
    style::{ScrollAnimation, ScrollStyle, WidgetVisuals},
    vec2,
};

/// Behind everything, from where the light falls in to the corner that is farthest from it.
pub const CANVAS: [Color32; 3] = [
    Color32::from_rgb(0xdd, 0xdc, 0xd9),
    Color32::from_rgb(0xd0, 0xcf, 0xcc),
    Color32::from_rgb(0xc1, 0xc0, 0xbe),
];
/// Its upper edge. The title bar of Windows goes on with it.
pub const CANVAS_TOP: Color32 = Color32::from_rgb(0xd4, 0xd3, 0xd0);

/// Glass takes the color of what is behind it, too.
pub const GLASS: Color32 = Color32::from_rgb(0xeb, 0xea, 0xe7);
pub const GLASS_SHEET: Color32 = Color32::from_rgb(0xe2, 0xe1, 0xde);
/// The edge of glass where the shaders do not work.
pub const RIM: Color32 = white(0x90);

/// Reads with 7:1 on everything.
pub const TEXT: Color32 = Color32::from_rgb(INK[0], INK[1], INK[2]);
/// Reads with 4.5:1 on everything.
pub const MUTED: Color32 = Color32::from_rgb(0x45, 0x46, 0x4a);
/// Too pale for text that somebody has to read.
pub const FAINT: Color32 = Color32::from_rgb(0x86, 0x87, 0x8b);
/// On surfaces of solid ink.
pub const ON_INK: Color32 = Color32::from_rgb(0xf4, 0xf3, 0xf0);

/// Surfaces of solid ink: the main action of a place, and what stands for real money.
pub const SOLID: Color32 = Color32::from_rgb(0x26, 0x26, 0x29);

/// Controls on those surfaces.
pub const INK_FILL: Color32 = white(0x20);
pub const INK_FILL_HOVER: Color32 = white(0x34);

/// What is written into, and the ground of a few choices.
pub const WELL: Color32 = ink(0x11);
/// Controls are a shade on what is below them, be it glass or the page.
pub const FILL: Color32 = ink(0x13);
pub const FILL_HOVER: Color32 = ink(0x1f);
pub const FILL_PRESSED: Color32 = ink(0x2c);
/// Rows of text get lighter under the pointer, as small text would be harder to read on
/// something darker.
pub const LIT: Color32 = white(0x3c);
pub const LINE: Color32 = ink(0x1c);
pub const TRACK: Color32 = ink(0x26);
pub const KNOB: Color32 = Color32::from_rgb(0xf0, 0xef, 0xec);

/// Bars, small lines and marks. They are as neutral as the text.
pub const DATA: Color32 = Color32::from_rgb(0x66, 0x67, 0x6c);

/// Where a price goes, and buying and selling, as everywhere in Korea. Text.
pub const UP: Color32 = Color32::from_rgb(0x8f, 0x1e, 0x14);
pub const DOWN: Color32 = Color32::from_rgb(0x16, 0x3f, 0x94);
/// Candles and bars.
pub const UP_MARK: Color32 = Color32::from_rgb(0xc4, 0x3a, 0x2c);
pub const DOWN_MARK: Color32 = Color32::from_rgb(0x2c, 0x5f, 0xc0);
/// Surfaces with light text.
pub const UP_FILL: Color32 = Color32::from_rgb(0xb0, 0x2f, 0x1f);
pub const DOWN_FILL: Color32 = Color32::from_rgb(0x24, 0x52, 0xa8);

/// Averages over 5, 20, 60 and 120 candles. The longer one is paler and thicker.
pub const AVERAGES: [(Color32, f32); 4] = [
    (ink(0xc0), 1.0),
    (ink(0x8c), 1.3),
    (ink(0x58), 1.7),
    (ink(0x38), 2.2),
];

/// Of fields and rows. Buttons are round.
pub const RADIUS: f32 = 12.0;
pub const CONTROL_HEIGHT: f32 = 34.0;

const INK: [u8; 3] = [0x1c, 0x1c, 0x1e];

/// Ink that lets most of what is below through.
pub const fn ink(alpha: u8) -> Color32 {
    const fn part(channel: u8, alpha: u8) -> u8 {
        (channel as u16 * alpha as u16 / 255) as u8
    }
    let [r, g, b] = INK;
    Color32::from_rgba_premultiplied(part(r, alpha), part(g, alpha), part(b, alpha), alpha)
}

/// Light on what is below.
pub const fn white(alpha: u8) -> Color32 {
    Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn apply(ctx: &Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(Theme::Light);
    ctx.all_styles_mut(|style| {
        style.visuals = visuals();
        style.text_styles = [
            (TextStyle::Heading, semibold(20.0)),
            (TextStyle::Body, regular(14.0)),
            (TextStyle::Button, regular(14.0)),
            (TextStyle::Small, regular(12.0)),
            (TextStyle::Monospace, regular(14.0)),
        ]
        .into();
        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(8.0, 8.0);
        spacing.button_padding = vec2(12.0, 6.0);
        spacing.interact_size = Vec2::new(40.0, CONTROL_HEIGHT);
        spacing.menu_margin = Margin::symmetric(12, 8);
        spacing.tooltip_width = 340.0;
        spacing.scroll = ScrollStyle {
            bar_width: 5.0,
            floating_width: 3.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 4.0,
            // The color of text, made faint.
            foreground_color: true,
            active_handle_opacity: 0.3,
            interact_handle_opacity: 0.5,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            ..ScrollStyle::floating()
        };
        animate(style, true);
        style.interaction.selectable_labels = false;
        style.interaction.tooltip_delay = 0.3;
    });
}

/// Whether egui moves what it draws by itself: tooltips and lists that scroll.
pub fn animate(style: &mut Style, moves: bool) {
    style.animation_time = if moves { 0.1 } else { 0.0 };
    style.scroll_animation = if moves {
        ScrollAnimation::default()
    } else {
        ScrollAnimation::none()
    };
}

fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    let mut add = |name: &str, bytes: &'static [u8], families: &[FontFamily]| {
        fonts
            .font_data
            .insert(name.into(), Arc::new(FontData::from_static(bytes)));
        for family in families {
            fonts
                .families
                .entry(family.clone())
                .or_default()
                .push(name.into());
        }
    };
    add(
        "regular",
        include_bytes!("../assets/fonts/Pretendard-Regular.otf"),
        &[FontFamily::Proportional, FontFamily::Monospace],
    );
    add(
        "semibold",
        include_bytes!("../assets/fonts/Pretendard-SemiBold.otf"),
        &[FontFamily::Name("semibold".into())],
    );
    // Headlines write countries and companies with Chinese characters, which Pretendard lacks.
    #[cfg(windows)]
    for (name, file, family) in [
        ("others", "malgun.ttf", FontFamily::Proportional),
        (
            "others bold",
            "malgunbd.ttf",
            FontFamily::Name("semibold".into()),
        ),
    ] {
        let windows = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
        let path = std::path::Path::new(&windows).join("Fonts").join(file);
        if let Ok(bytes) = std::fs::read(path) {
            let data = Arc::new(FontData::from_owned(bytes));
            fonts.font_data.insert(name.into(), data);
            fonts.families.entry(family).or_default().push(name.into());
        }
    }
    fonts
}

fn visuals() -> Visuals {
    let round = CornerRadius::from(RADIUS);
    let widget = |fill: Color32, text: Color32| WidgetVisuals {
        bg_fill: fill,
        weak_bg_fill: fill,
        bg_stroke: Stroke::NONE,
        corner_radius: round,
        fg_stroke: Stroke::new(1.0, text),
        expansion: 0.0,
    };
    let mut v = Visuals::light();
    v.override_text_color = None;
    v.panel_fill = CANVAS[1];
    v.window_fill = GLASS_SHEET;
    v.hyperlink_color = TEXT;
    v.window_stroke = Stroke::new(1.0, RIM);
    v.window_corner_radius = round;
    v.menu_corner_radius = round;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 22,
        spread: 0,
        color: ink(0x30),
    };
    v.extreme_bg_color = WELL;
    v.text_edit_bg_color = Some(WELL);
    v.selection.bg_fill = ink(0x30);
    // For the selected letters only. What has the focus gets a ring.
    v.selection.stroke = Stroke::new(0.0, TEXT);
    v.text_cursor.stroke = Stroke::new(2.0, TEXT);
    v.widgets.noninteractive = widget(GLASS_SHEET, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive = widget(FILL, TEXT);
    v.widgets.hovered = widget(FILL_HOVER, TEXT);
    v.widgets.active = widget(FILL_PRESSED, TEXT);
    v.widgets.open = widget(FILL_HOVER, TEXT);
    v
}
