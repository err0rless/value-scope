//! The colors of the light and of the dark mode.
//!
//! Everything that is drawn asks the functions here, which answer with the palette in use. So
//! nothing has to know the mode, and one palette can flow into the other.

use std::cell::Cell;

use eframe::egui::{Color32, lerp};

/// What is in between two of something while one takes the place of the other.
trait Mix: Copy {
    fn mix(self, other: Self, t: f32) -> Self;
}

impl Mix for f32 {
    fn mix(self, other: Self, t: f32) -> Self {
        lerp(self..=other, t)
    }
}

impl Mix for Color32 {
    fn mix(self, other: Self, t: f32) -> Self {
        self.lerp_to_gamma(other, t)
    }
}

impl<T: Mix, const N: usize> Mix for [T; N] {
    fn mix(self, other: Self, t: f32) -> Self {
        std::array::from_fn(|i| self[i].mix(other[i], t))
    }
}

/// Makes a struct of such things, which is one as well. If a name follows it, there is also a
/// function for each of them, which takes it from the palette in use.
macro_rules! mixed {
    (
        $(#[$about:meta])*
        struct $Name:ident $(with functions from $present:ident)? {
            $($(#[$note:meta])* $part:ident: $kind:ty,)*
        }
    ) => {
        $(#[$about])*
        #[derive(Clone, Copy, PartialEq)]
        pub struct $Name {
            $($(#[$note])* pub $part: $kind,)*
        }

        impl Mix for $Name {
            fn mix(self, other: Self, t: f32) -> Self {
                Self { $($part: self.$part.mix(other.$part, t),)* }
            }
        }

        mixed!(@functions $($present)? { $($(#[$note])* $part: $kind,)* });
    };
    (@functions { $($any:tt)* }) => {};
    (@functions $present:ident { $($(#[$note:meta])* $part:ident: $kind:ty,)* }) => {
        $(
            $(#[$note])*
            pub fn $part() -> $kind {
                $present.with(|palette| palette.get().$part)
            }
        )*
    };
}

mixed! {
    /// What glass is made of.
    struct Material {
        tint: Color32,
        /// Share of the tint, 0 to 1.
        cover: f32,
        /// What shines through is at most this far from white, so ink stays readable on it. At
        /// night it is at most this far from black.
        limit: f32,
        /// Which one of the two, 0 or 1.
        night: f32,
        /// Strength of the light on the edges.
        rim: f32,
        /// Opacity of the shadow.
        shadow: f32,
    }
}

mixed! {
    struct Palette with functions from PRESENT {
        /// 1 in the dark.
        night: f32,

        /// Behind everything, from where the light falls in to the corner that is farthest from
        /// it.
        canvas: [Color32; 3],
        /// Its upper edge. The title bar of Windows goes on with it.
        canvas_top: Color32,
        /// What takes the light from everything behind a sheet.
        dim: Color32,

        /// Bars that float above the page.
        bar: Material,
        /// The same for real money.
        solid_bar: Material,
        /// Larger ones, which hold more text.
        panel: Material,
        sheet: Material,
        menu: Material,
        /// A knob under the finger.
        lens: Material,
        /// The edge of glass where the shaders do not work.
        rim: Color32,

        /// Reads with 7:1 on everything.
        text: Color32,
        /// Reads with 4.5:1 on everything.
        muted: Color32,
        /// Too pale for text that somebody has to read.
        faint: Color32,

        /// The strongest surface there is: the main action of a place, and what stands for real
        /// money.
        solid: Color32,
        on_solid: Color32,
        /// Controls on it.
        solid_fill: Color32,
        solid_fill_hover: Color32,
        /// All of it under the pointer.
        solid_veil: Color32,

        /// What is written into, and the ground of a few choices.
        well: Color32,
        /// Controls are a shade on what is below them, be it glass or the page.
        fill: Color32,
        fill_hover: Color32,
        fill_pressed: Color32,
        /// Rows of text under the pointer.
        lit: Color32,
        line: Color32,
        track: Color32,
        /// What is raised out of a well, or lies on a chart. Text can be on it.
        knob: Color32,
        /// The knob of a switch that is off, and of one that is on.
        switch: [Color32; 2],
        /// The knobs of a slider, on a line with the color of the text.
        slider: Color32,

        /// Bars, small lines and marks. They are as neutral as the text.
        data: Color32,
        /// What something consists of, from the first to the last part.
        parts: [Color32; 4],
        /// Averages over 5, 20, 60 and 120 candles. The longer one is paler.
        averages: [Color32; 4],

        /// Where a price goes, and buying and selling, as everywhere in Korea. Text.
        up: Color32,
        down: Color32,
        /// Candles and bars.
        up_mark: Color32,
        down_mark: Color32,
        /// Surfaces with light text.
        up_fill: Color32,
        down_fill: Color32,
        on_color: Color32,

        /// The dot of a connection that works. Never for a price, and never text.
        works: Color32,

        /// What marks and lines are thinned from, see [`thin`].
        ink: Color32,
        /// What shadows are made of, and how strong they have to be to be seen.
        shade: Color32,
        shade_strength: f32,
        /// The same below glass.
        glass_shade: [f32; 3],
    }
}

thread_local! {
    /// The one that is in use. What paints runs on a single thread, and every frame begins with
    /// choosing it.
    static PRESENT: Cell<Palette> = const { Cell::new(LIGHT) };
}

/// Uses this palette for everything that is painted from now on.
pub(super) fn choose(palette: Palette) {
    PRESENT.set(palette);
}

/// From the light palette, which is 0, to the dark one, which is 1.
pub fn between(night: f32) -> Palette {
    match night {
        ..=0.0 => LIGHT,
        1.0.. => DARK,
        t => LIGHT.mix(DARK, t),
    }
}

/// A line or a mark that lets most of what is below through.
pub fn thin(alpha: u8) -> Color32 {
    thinned(ink(), alpha)
}

/// The shadow of something small.
pub fn shadow(alpha: u8) -> Color32 {
    thinned(
        shade(),
        (f32::from(alpha) * shade_strength()).min(255.0) as u8,
    )
}

const fn rgb(hex: u32) -> Color32 {
    let [_, r, g, b] = hex.to_be_bytes();
    Color32::from_rgb(r, g, b)
}

/// Lets what is below through, except for that share of 255.
pub const fn thinned(color: Color32, alpha: u8) -> Color32 {
    const fn part(channel: u8, alpha: u8) -> u8 {
        (channel as u16 * alpha as u16 / 255) as u8
    }
    let [r, g, b, _] = color.to_array();
    Color32::from_rgba_premultiplied(part(r, alpha), part(g, alpha), part(b, alpha), alpha)
}

const INK: Color32 = rgb(0x1c1c1e);

/// Porcelain in soft light: brighter than gray, darker than paper. All text is ink on it, and
/// everything else is ink that was thinned.
pub const LIGHT: Palette = Palette {
    night: 0.0,

    canvas: [rgb(0xdddcd9), rgb(0xd0cfcc), rgb(0xc1c0be)],
    canvas_top: rgb(0xd4d3d0),
    dim: thinned(INK, 34),

    // Glass takes the color of what is behind it, too.
    bar: Material {
        tint: rgb(0xebeae7),
        cover: 0.50,
        limit: 0.45,
        night: 0.0,
        rim: 1.0,
        shadow: 0.15,
    },
    solid_bar: Material {
        tint: rgb(0x262629),
        cover: 0.88,
        limit: 0.45,
        night: 0.0,
        rim: 0.7,
        shadow: 0.15,
    },
    panel: Material {
        tint: rgb(0xe2e1de),
        cover: 0.74,
        limit: 0.45,
        night: 0.0,
        rim: 1.0,
        shadow: 0.16,
    },
    sheet: Material {
        tint: rgb(0xe2e1de),
        cover: 0.84,
        limit: 0.45,
        night: 0.0,
        rim: 1.0,
        shadow: 0.26,
    },
    menu: Material {
        tint: rgb(0xe2e1de),
        cover: 0.84,
        limit: 0.45,
        night: 0.0,
        rim: 1.0,
        shadow: 0.20,
    },
    lens: Material {
        tint: Color32::WHITE,
        cover: 0.10,
        limit: 4.0,
        night: 0.0,
        rim: 1.25,
        shadow: 0.24,
    },
    rim: thinned(Color32::WHITE, 0x90),

    text: INK,
    muted: rgb(0x45464a),
    faint: rgb(0x86878b),

    solid: rgb(0x262629),
    on_solid: rgb(0xf4f3f0),
    solid_fill: thinned(Color32::WHITE, 0x20),
    solid_fill_hover: thinned(Color32::WHITE, 0x34),
    solid_veil: thinned(Color32::WHITE, 0x1c),

    well: thinned(INK, 0x11),
    fill: thinned(INK, 0x13),
    fill_hover: thinned(INK, 0x1f),
    fill_pressed: thinned(INK, 0x2c),
    // Small text would be harder to read on something darker.
    lit: thinned(Color32::WHITE, 0x3c),
    line: thinned(INK, 0x1c),
    track: thinned(INK, 0x26),
    knob: rgb(0xf0efec),
    switch: [rgb(0xf0efec); 2],
    slider: rgb(0xf0efec),

    data: rgb(0x66676c),
    parts: [rgb(0x303135), rgb(0x707177), rgb(0x9c9ca1), rgb(0xeeedea)],
    averages: [
        thinned(INK, 0xc0),
        thinned(INK, 0x8c),
        thinned(INK, 0x58),
        thinned(INK, 0x38),
    ],

    up: rgb(0x8f1e14),
    down: rgb(0x163f94),
    up_mark: rgb(0xc43a2c),
    down_mark: rgb(0x2c5fc0),
    up_fill: rgb(0xb02f1f),
    down_fill: rgb(0x2452a8),
    on_color: rgb(0xf4f3f0),

    works: rgb(0x2b8049),

    ink: INK,
    shade: INK,
    shade_strength: 1.0,
    glass_shade: [0.16, 0.15, 0.13],
};

/// What is written in the dark.
const CHALK: Color32 = rgb(0xe5e3df);
/// The ground of the light mode.
const PORCELAIN: Color32 = rgb(0xd2d1ce);

/// At night both change places. The ground is dry ink, a warm charcoal that is far from black,
/// and the writing has the color of porcelain. What floats is lighter than the ground, as a
/// shadow alone can hardly be seen on it.
pub const DARK: Palette = Palette {
    night: 1.0,

    canvas: [rgb(0x2d2c2b), rgb(0x272625), rgb(0x201f1e)],
    canvas_top: rgb(0x292827),
    dim: thinned(Color32::BLACK, 0x42),

    bar: Material {
        tint: rgb(0x3b3a39),
        cover: 0.55,
        limit: 0.26,
        night: 1.0,
        rim: 0.6,
        shadow: 0.50,
    },
    solid_bar: Material {
        tint: PORCELAIN,
        cover: 0.90,
        limit: 0.45,
        night: 0.0,
        rim: 0.9,
        shadow: 0.50,
    },
    panel: Material {
        tint: rgb(0x2d2c2b),
        cover: 0.78,
        limit: 0.26,
        night: 1.0,
        rim: 0.55,
        shadow: 0.45,
    },
    sheet: Material {
        tint: rgb(0x2d2c2b),
        cover: 0.88,
        limit: 0.26,
        night: 1.0,
        rim: 0.55,
        shadow: 0.60,
    },
    menu: Material {
        tint: rgb(0x2d2c2b),
        cover: 0.88,
        limit: 0.26,
        night: 1.0,
        rim: 0.55,
        shadow: 0.55,
    },
    lens: Material {
        tint: Color32::WHITE,
        cover: 0.05,
        limit: 4.0,
        night: 1.0,
        rim: 0.75,
        shadow: 0.45,
    },
    rim: thinned(Color32::WHITE, 0x24),

    text: CHALK,
    muted: rgb(0xb0aea9),
    faint: rgb(0x6e6c6a),

    solid: PORCELAIN,
    on_solid: rgb(0x1b1a19),
    solid_fill: thinned(INK, 0x1e),
    solid_fill_hover: thinned(INK, 0x30),
    solid_veil: thinned(INK, 0x14),

    well: thinned(Color32::BLACK, 0x40),
    fill: thinned(CHALK, 0x12),
    fill_hover: thinned(CHALK, 0x1e),
    fill_pressed: thinned(CHALK, 0x2a),
    lit: thinned(CHALK, 0x0c),
    line: thinned(CHALK, 0x16),
    track: thinned(CHALK, 0x26),
    knob: rgb(0x373635),
    switch: [rgb(0xb0aea9), rgb(0x2d2c2b)],
    slider: PORCELAIN,

    data: rgb(0x8f8d8a),
    parts: [rgb(0xdad8d5), rgb(0x9e9c99), rgb(0x706e6c), rgb(0x4f4d4b)],
    averages: [
        thinned(CHALK, 0xc8),
        thinned(CHALK, 0x94),
        thinned(CHALK, 0x60),
        thinned(CHALK, 0x3c),
    ],

    up: rgb(0xf47b6c),
    down: rgb(0x7fa7ee),
    up_mark: rgb(0xdb5748),
    down_mark: rgb(0x4f82dc),
    up_fill: rgb(0xa4392c),
    down_fill: rgb(0x2d59ad),
    on_color: rgb(0xf4f1ed),

    works: rgb(0x55b878),

    ink: CHALK,
    shade: Color32::BLACK,
    shade_strength: 1.7,
    glass_shade: [0.02, 0.018, 0.015],
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_palette_begins_and_ends_as_it_is() {
        assert!(between(0.0) == LIGHT && between(1.0) == DARK);
        assert!(between(-0.1) == LIGHT && between(1.1) == DARK);
        // Nothing jumps at the ends.
        let close = |a: Color32, b: Color32| {
            let pairs = a.to_array().into_iter().zip(b.to_array());
            pairs.fold(0, |most, (a, b)| most.max(a.abs_diff(b))) <= 2
        };
        assert!(close(between(0.005).text, LIGHT.text));
        assert!(close(between(0.995).text, DARK.text));
    }
}
