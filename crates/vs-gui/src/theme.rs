//! Colors, fonts and the style of egui.
//!
//! The surfaces are graphite, lighter than most dark themes and without a tint. On grays from 90 to 148 no color of text
//! reaches a contrast of 7:1, so the brightest surface stays right below that gap, and what
//! has to be read lies in trays that are a little deeper.
//!
//! Everything is neutral unless a color tells something: where a price goes, buying and
//! selling, the open page and the main action of a place, real money, or a failure.

use std::sync::Arc;

use eframe::egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow,
    Stroke, Style, TextStyle, Theme, Vec2, Visuals,
    style::{ScrollAnimation, ScrollStyle, WidgetVisuals},
    vec2,
};

/// Behind everything, from the upper to the lower edge. Light falls in from above.
pub const CANVAS_TOP: Color32 = Color32::from_rgb(0x41, 0x42, 0x45);
pub const CANVAS: Color32 = Color32::from_rgb(0x3f, 0x40, 0x42);
pub const CANVAS_LOW: Color32 = Color32::from_rgb(0x3d, 0x3d, 0x40);
/// The title bar of Windows continues the canvas.
#[cfg(windows)]
pub const TITLE_BAR: Color32 = CANVAS_TOP;

/// Trays are pressed into the canvas and hold what is read.
pub const TRAY: Color32 = Color32::from_rgb(0x38, 0x39, 0x3b);
/// Their upper edge lies in the shade, the lower one catches light.
pub const TRAY_SHADE: Color32 = Color32::from_rgb(0x33, 0x34, 0x36);
pub const TRAY_LIP: Color32 = Color32::from_rgb(0x4d, 0x4e, 0x51);
/// What is written into is deeper still.
pub const WELL: Color32 = black(0x30);

/// Glass takes the color of what is behind it, too.
pub const GLASS: Color32 = Color32::from_rgb(0x3d, 0x3d, 0x40);
pub const GLASS_SHEET: Color32 = Color32::from_rgb(0x34, 0x35, 0x37);
/// The edge of glass where the shaders do not work.
pub const RIM: Color32 = white(0x30);

/// Controls lighten what is below them, be it glass or a tray.
pub const FILL: Color32 = white(0x13);
pub const FILL_HOVER: Color32 = white(0x1f);
pub const FILL_PRESSED: Color32 = white(0x2c);
/// Rows of text sink a little under the pointer instead, as small text would be harder to
/// read on something lighter.
pub const SUNK: Color32 = black(0x22);
pub const LINE: Color32 = white(0x12);
pub const TRACK: Color32 = black(0x38);
pub const KNOB: Color32 = Color32::from_rgb(0xf3, 0xf7, 0xf8);
/// Behind a number on the scale of a chart.
pub const CHIP: Color32 = Color32::from_rgb(0x29, 0x2a, 0x2b);

/// Reads with 7:1 on everything.
pub const TEXT: Color32 = Color32::from_rgb(0xfc, 0xfe, 0xfe);
/// Reads with 4.5:1 on everything.
pub const MUTED: Color32 = Color32::from_rgb(0xd4, 0xd6, 0xdb);
/// Reads with 4.5:1 in trays only.
pub const QUIET: Color32 = Color32::from_rgb(0xc1, 0xc3, 0xc7);
/// Too dark for text that somebody has to read.
pub const FAINT: Color32 = Color32::from_rgb(0x93, 0x95, 0x98);

/// Bars, small lines and marks. They are as neutral as the text.
pub const DATA: Color32 = Color32::from_rgb(0xc8, 0xc9, 0xce);

/// Sea glass: the open page, and the main action of a place. Nothing else.
pub const ACCENT: Color32 = Color32::from_rgb(0xa8, 0xe8, 0xd8);
pub const ON_ACCENT: Color32 = Color32::from_rgb(0x10, 0x20, 0x1c);

/// Where a price goes, and buying and selling, as everywhere in Korea. Text in trays and on
/// glass.
pub const UP: Color32 = Color32::from_rgb(0xff, 0xa8, 0x9f);
pub const DOWN: Color32 = Color32::from_rgb(0x9f, 0xc6, 0xff);
/// Candles and bars.
pub const UP_MARK: Color32 = Color32::from_rgb(0xea, 0x7e, 0x75);
pub const DOWN_MARK: Color32 = Color32::from_rgb(0x74, 0xa2, 0xe8);
/// Surfaces with white text.
pub const UP_FILL: Color32 = Color32::from_rgb(0xb5, 0x44, 0x3e);
pub const DOWN_FILL: Color32 = Color32::from_rgb(0x37, 0x66, 0xb5);

/// Real money. Only the sign of the mode, the first line of the order panel and the slider
/// that moves the money have it, so it is always noticed.
pub const LIVE: Color32 = Color32::from_rgb(0xff, 0xb0, 0x4d);
pub const ON_LIVE: Color32 = Color32::from_rgb(0x24, 0x15, 0x03);
/// Something has failed or can't be done. An icon or a word, never a surface.
pub const CAUTION: Color32 = Color32::from_rgb(0xf3, 0xdc, 0x86);

/// Averages over 5, 20, 60 and 120 candles. Muted, so the candles stay what is seen first.
/// The longer ones are thicker as well.
pub const AVERAGES: [(Color32, f32); 4] = [
    (Color32::from_rgb(0xd9, 0xd6, 0xc8), 1.2),
    (Color32::from_rgb(0xc4, 0xb2, 0x8a), 1.5),
    (Color32::from_rgb(0xa9, 0xa3, 0xc6), 1.8),
    (Color32::from_rgb(0x8c, 0x9a, 0xa4), 2.1),
];

pub const TRAY_RADIUS: f32 = 20.0;
/// Of fields and rows. Buttons are round.
pub const RADIUS: f32 = 11.0;
pub const CONTROL_HEIGHT: f32 = 34.0;

/// White that lets most of what is below through.
const fn white(alpha: u8) -> Color32 {
    Color32::from_rgba_premultiplied(alpha, alpha, alpha, alpha)
}

const fn black(alpha: u8) -> Color32 {
    Color32::from_rgba_premultiplied(0, 0, 0, alpha)
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn apply(ctx: &Context) {
    ctx.set_fonts(fonts());
    ctx.set_theme(Theme::Dark);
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
    let mut v = Visuals::dark();
    v.override_text_color = None;
    v.panel_fill = CANVAS;
    v.window_fill = GLASS_SHEET;
    v.hyperlink_color = TEXT;
    v.window_stroke = Stroke::new(1.0, RIM);
    v.window_corner_radius = round;
    v.menu_corner_radius = round;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: Color32::from_black_alpha(90),
    };
    v.extreme_bg_color = WELL;
    v.text_edit_bg_color = Some(WELL);
    v.selection.bg_fill = white(0x34);
    // For the selected letters only. What has the focus gets a ring.
    v.selection.stroke = Stroke::new(0.0, TEXT);
    v.text_cursor.stroke = Stroke::new(2.0, TEXT);
    v.widgets.noninteractive = widget(TRAY, TEXT);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    v.widgets.inactive = widget(FILL, TEXT);
    v.widgets.hovered = widget(FILL_HOVER, TEXT);
    v.widgets.active = widget(FILL_PRESSED, TEXT);
    v.widgets.open = widget(FILL_HOVER, TEXT);
    v
}
