//! Colors, fonts and the style of egui.
//!
//! By day the ground is porcelain in soft light, and all text is ink on it. At night both change
//! places. Either way the only colors are red and blue, for where a price goes and for buying and
//! selling, and a green dot for a connection that works. Real money is told by words and by the
//! strongest surface there is, never by a color of its own.

mod palette;

use std::sync::Arc;

use eframe::egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Margin,
    Shadow, Stroke, Style, TextStyle, Theme, Vec2, Visuals,
    style::{ScrollAnimation, ScrollStyle, WidgetVisuals},
    vec2,
};

pub use palette::*;

/// Of fields and rows. Buttons are round.
pub const RADIUS: f32 = 12.0;
pub const CONTROL_HEIGHT: f32 = 34.0;

/// The averages over 5, 20, 60 and 120 candles. The longer one is paler and thicker.
pub fn average(index: usize) -> (Color32, f32) {
    const WIDTHS: [f32; 4] = [1.0, 1.3, 1.7, 2.2];
    (averages()[index], WIDTHS[index])
}

pub fn regular(size: f32) -> FontId {
    FontId::proportional(size)
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

pub fn apply(ctx: &Context) {
    ctx.set_fonts(fonts());
    // Both styles of egui are the same, and have the colors of the palette in use.
    ctx.set_theme(Theme::Light);
    wear(ctx, LIGHT);
    ctx.all_styles_mut(|style| {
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

/// Uses this palette from now on, also for what egui draws by itself.
pub fn wear(ctx: &Context, palette: Palette) {
    choose(palette);
    let id = Id::new("palette");
    if ctx.data(|data| data.get_temp(id)) != Some(palette) {
        ctx.data_mut(|data| data.insert_temp(id, palette));
        ctx.all_styles_mut(|style| style.visuals = visuals());
    }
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
    let mut v = if night() < 0.5 {
        Visuals::light()
    } else {
        Visuals::dark()
    };
    v.override_text_color = None;
    v.panel_fill = canvas()[1];
    v.window_fill = sheet().tint;
    v.hyperlink_color = text();
    v.window_stroke = Stroke::new(1.0, rim());
    v.window_corner_radius = round;
    v.menu_corner_radius = round;
    v.window_shadow = Shadow::NONE;
    v.popup_shadow = Shadow {
        offset: [0, 6],
        blur: 22,
        spread: 0,
        color: shadow(0x30),
    };
    v.extreme_bg_color = well();
    v.text_edit_bg_color = Some(well());
    v.selection.bg_fill = thin(0x30);
    // For the selected letters only. What has the focus gets a ring.
    v.selection.stroke = Stroke::new(0.0, text());
    v.text_cursor.stroke = Stroke::new(2.0, text());
    v.widgets.noninteractive = widget(sheet().tint, text());
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, line());
    v.widgets.inactive = widget(fill(), text());
    v.widgets.hovered = widget(fill_hover(), text());
    v.widgets.active = widget(fill_pressed(), text());
    v.widgets.open = widget(fill_hover(), text());
    v
}
