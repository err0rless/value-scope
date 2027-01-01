//! Panels of glass: what lies behind them shines through, blurred and bent at the edges.
//!
//! [`capture`] keeps what has been painted up to that point, every [`panel`] after it
//! shows it. Where the shaders do not work a panel is a plain surface instead.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{
    Context, CornerRadius, Id, LayerId, PaintCallback, PaintCallbackInfo, Painter, Rect, Shadow,
    Shape, Stroke, StrokeKind, ViewportId, layers::ShapeIdx, lerp,
};
use eframe::egui_glow::{self, CallbackFn, ShaderVersion};
use eframe::glow::{self, HasContext};

use crate::lock;
use crate::theme::{self, Material};

/// The shape of a panel, and how it bends the light. Lengths are points.
#[derive(Clone, Copy)]
pub struct Look {
    pub radius: f32,
    /// What it is made of in the palette that is in use.
    material: fn() -> Material,
    /// How much of what lies behind stays sharp.
    clear: f32,
    /// How far the edges bend it.
    bend: f32,
    /// How far the edges reach into the panel.
    band: f32,
    /// Magnifies it.
    zoom: f32,
    /// Its colors glow through more than they would by themselves.
    glow: f32,
    /// How soft its shadow is, and how far that lies below it.
    blur: f32,
    offset: f32,
}

impl Look {
    /// Bars that float above the page. What scrolls by stays recognizable in them.
    pub const BAR: Self = Self {
        radius: 28.0,
        material: theme::bar,
        clear: 0.0,
        bend: 30.0,
        band: 22.0,
        zoom: 1.0,
        glow: 1.3,
        blur: 26.0,
        offset: 8.0,
    };
    /// Real money: the same glass, but full.
    pub const SOLID: Self = Self {
        material: theme::solid_bar,
        ..Self::BAR
    };
    /// Larger ones hold more text and cover more.
    pub const PANEL: Self = Self {
        material: theme::panel,
        glow: 1.2,
        blur: 44.0,
        offset: 16.0,
        ..Self::BAR
    };
    /// Dialogs, menus and messages lie above everything else.
    pub const SHEET: Self = Self {
        material: theme::sheet,
        blur: 52.0,
        offset: 22.0,
        ..Self::PANEL
    };
    pub const MENU: Self = Self {
        radius: 18.0,
        material: theme::menu,
        blur: 32.0,
        offset: 10.0,
        ..Self::SHEET
    };
    /// A knob under the finger. It only bends what it covers.
    const LENS: Self = Self {
        radius: 0.0,
        material: theme::lens,
        clear: 1.0,
        bend: 7.0,
        band: 16.0,
        zoom: 0.86,
        glow: 1.2,
        blur: 9.0,
        offset: 2.0,
    };

    /// A ruler on a chart. What lies under it has to stay at its height, so only the edges
    /// bend.
    const RULER: Self = Self {
        bend: 5.0,
        zoom: 1.0,
        ..Self::LENS
    };

    pub const fn radius(self, radius: f32) -> Self {
        Self { radius, ..self }
    }

    /// How far it reaches beyond its edges.
    fn margin(&self) -> f32 {
        self.blur * 1.3 + self.offset + 2.0
    }
}

/// Everything that the shader has to know about a panel.
#[derive(Clone, Copy)]
struct Pane {
    look: Look,
    made_of: Material,
    shade: [f32; 3],
    opacity: f32,
}

impl Pane {
    fn new(look: Look, opacity: f32) -> Self {
        Self {
            look,
            made_of: (look.material)(),
            shade: theme::glass_shade(),
            opacity,
        }
    }

    /// A weak one is flat and leaves what lies below it as it is.
    fn strength(self, strength: f32) -> Self {
        let (look, made_of) = (self.look, self.made_of);
        Self {
            look: Look {
                bend: look.bend * strength,
                zoom: lerp(1.0..=look.zoom, strength),
                glow: lerp(1.0..=look.glow, strength),
                ..look
            },
            made_of: Material {
                cover: made_of.cover * strength,
                limit: made_of.limit / strength,
                rim: made_of.rim * strength,
                shadow: made_of.shadow * strength,
                ..made_of
            },
            ..self
        }
    }
}

/// Keeps what has been painted so far, for the panels that follow.
pub fn capture(painter: &Painter) {
    if let Some(glass) = find(painter.ctx()) {
        painter.add(PaintCallback {
            // The whole window. A callback without a size would not run.
            rect: painter.ctx().content_rect(),
            callback: Arc::new(CallbackFn::new(move |info, painter| {
                glass.run(&info, |parts| parts.capture(&info, painter));
            })),
        });
    }
}

/// Paints a panel. Its content comes on top.
pub fn panel(painter: &Painter, rect: Rect, look: Look) {
    let slot = painter.add(Shape::Noop);
    fill(painter, slot, rect, look);
}

/// Paints a panel below everything that came after the shape at `slot`.
pub fn fill(painter: &Painter, slot: ShapeIdx, rect: Rect, look: Look) {
    let opacity = painter.opacity();
    if !rect.is_positive() || opacity <= 0.0 {
        return;
    }
    painter.set(
        slot,
        match find(painter.ctx()) {
            Some(glass) => glass.shape(rect, Pane::new(look, opacity), false),
            None => plain(rect, look),
        },
    );
    note(painter, slot, rect, look);
}

/// Bends what has been painted right below it. `strength` goes from 0 to 1. It is not an
/// opacity, as then everything below would be seen twice while the lens rises.
pub fn lens(painter: &Painter, rect: Rect, radius: f32, strength: f32) {
    bend(painter, rect, Look::LENS.radius(radius), strength);
}

/// A lens that leaves everything at its place, for reading a chart.
pub fn ruler(painter: &Painter, rect: Rect, radius: f32, strength: f32) {
    bend(painter, rect, Look::RULER.radius(radius), strength);
}

fn bend(painter: &Painter, rect: Rect, look: Look, strength: f32) {
    if strength <= 0.01 {
        return;
    }
    match find(painter.ctx()) {
        Some(glass) => {
            let pane = Pane::new(look, painter.opacity()).strength(strength);
            painter.add(glass.shape(rect, pane, true));
        }
        None => {
            let mut painter = painter.clone();
            painter.multiply_opacity(strength);
            let round = CornerRadius::from(look.radius);
            let edge = Stroke::new(1.0, theme::rim());
            painter.rect(rect, round, theme::fill_pressed(), edge, StrokeKind::Inside);
        }
    }
}

/// A surface without shaders.
fn plain(rect: Rect, look: Look) -> Shape {
    let round = CornerRadius::from(look.radius);
    let made_of = (look.material)();
    let shadow = Shadow {
        offset: [0, look.offset as i8],
        blur: look.blur as u8,
        spread: 0,
        color: theme::thinned(theme::shade(), (255.0 * made_of.shadow) as u8),
    };
    let fill = made_of.tint.gamma_multiply(0.97);
    let stroke = Stroke::new(1.0, theme::rim());
    Shape::Vec(vec![
        shadow.as_shape(rect, round).into(),
        Shape::rect_filled(rect, round, fill),
        Shape::rect_stroke(rect, round, stroke, StrokeKind::Inside),
    ])
}

/// A panel of the current frame, to be painted once more when it has gone.
#[derive(Clone, Copy)]
pub struct Painted {
    pub layer: LayerId,
    pub index: ShapeIdx,
    pub rect: Rect,
    pub look: Look,
}

#[derive(Clone, Default)]
struct Notes {
    frame: u64,
    panels: Vec<Painted>,
}

fn note(painter: &Painter, index: ShapeIdx, rect: Rect, look: Look) {
    let frame = painter.ctx().cumulative_frame_nr();
    painter.ctx().data_mut(|data| {
        let notes = data.get_temp_mut_or_default::<Notes>(Id::NULL);
        if notes.frame != frame {
            notes.frame = frame;
            notes.panels.clear();
        }
        notes.panels.push(Painted {
            layer: painter.layer_id(),
            index,
            rect,
            look,
        });
    });
}

/// The panels that the current frame has on a layer.
pub fn painted(ctx: &Context, layer: LayerId) -> Vec<Painted> {
    let frame = ctx.cumulative_frame_nr();
    let notes: Notes = ctx.data(|data| data.get_temp(Id::NULL)).unwrap_or_default();
    let panels = notes.panels.into_iter();
    panels
        .filter(|p| notes.frame == frame && p.layer == layer)
        .collect()
}

fn find(ctx: &Context) -> Option<Arc<Glass>> {
    let id = Glass::id(ctx.viewport_id());
    let glass: Arc<Glass> = ctx.data(|data| data.get_temp(id))?;
    (!glass.is_broken.load(Ordering::Relaxed)).then_some(glass)
}

/// The shaders of a window and its pictures on the graphics card.
pub struct Glass {
    parts: Mutex<Option<Parts>>,
    is_broken: AtomicBool,
}

impl Glass {
    /// Prepares the shaders for this window. Panels stay plain if that fails.
    pub fn install(
        ctx: &Context,
        window: ViewportId,
        gl: &glow::Context,
    ) -> Result<Arc<Self>, String> {
        let glass = Arc::new(Self {
            parts: Mutex::new(Some(Parts::new(gl)?)),
            is_broken: AtomicBool::new(false),
        });
        ctx.data_mut(|data| data.insert_temp(Self::id(window), glass.clone()));
        Ok(glass)
    }

    fn id(window: ViewportId) -> Id {
        Id::new(("glass", window))
    }

    #[cfg(test)]
    pub fn works(&self) -> bool {
        !self.is_broken.load(Ordering::Relaxed)
    }

    /// Frees everything. Panels are plain from now on.
    pub fn destroy(&self, gl: &glow::Context) {
        self.is_broken.store(true, Ordering::Relaxed);
        if let Some(parts) = lock(&self.parts).take() {
            parts.destroy(gl);
        }
    }

    fn run(&self, info: &PaintCallbackInfo, paint: impl FnOnce(&mut Parts) -> Result<(), String>) {
        // A minimized window has no size, and there is nothing to see then.
        if info.screen_size_px.contains(&0) {
            return;
        }
        let result = lock(&self.parts).as_mut().map(paint);
        if !matches!(result, Some(Ok(()))) {
            self.is_broken.store(true, Ordering::Relaxed);
        }
    }

    fn shape(self: Arc<Self>, rect: Rect, pane: Pane, is_lens: bool) -> Shape {
        let margin = pane.look.margin();
        let around = rect.expand(margin);
        PaintCallback {
            rect: around,
            callback: Arc::new(CallbackFn::new(move |info, painter| {
                // The shape may have been scaled after it was made.
                let scale = info.viewport.width() / around.width();
                let rect = info.viewport.shrink(margin * scale);
                let mut pane = pane;
                pane.look.radius *= scale;
                self.run(&info, |parts| {
                    if is_lens {
                        parts.look_closely(&info, painter, rect.expand(pane.look.bend + 2.0))?;
                    }
                    parts.panel(&info, painter, rect, &pane, is_lens)
                });
            })),
        }
        .into()
    }
}

/// A picture that can be painted to.
struct Picture {
    texture: glow::Texture,
    target: glow::Framebuffer,
    size: [i32; 2],
}

impl Picture {
    fn new(gl: &glow::Context, size: [i32; 2]) -> Result<Self, String> {
        // SAFETY: plain calls with objects of this context. Nothing is read from memory.
        unsafe {
            let texture = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(texture));
            for (name, value) in [
                (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
                (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
                (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
                (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
            ] {
                gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
            }
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA8 as i32,
                size[0],
                size[1],
                0,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(None),
            );
            gl.bind_texture(glow::TEXTURE_2D, None);
            let target = match gl.create_framebuffer() {
                Ok(target) => target,
                Err(e) => {
                    gl.delete_texture(texture);
                    return Err(e);
                }
            };
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(target));
            gl.framebuffer_texture_2d(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::TEXTURE_2D,
                Some(texture),
                0,
            );
            let status = gl.check_framebuffer_status(glow::FRAMEBUFFER);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            let picture = Self {
                texture,
                target,
                size,
            };
            if status == glow::FRAMEBUFFER_COMPLETE {
                return Ok(picture);
            }
            picture.destroy(gl);
            Err(format!("framebuffer {status:#x}"))
        }
    }

    fn destroy(self, gl: &glow::Context) {
        // SAFETY: nothing uses them any more.
        unsafe {
            gl.delete_framebuffer(self.target);
            gl.delete_texture(self.texture);
        }
    }
}

/// The picture below a lens grows in steps of this many pixels.
const STEP: i32 = 128;

/// Everything on the graphics card.
struct Parts {
    /// The shaders make up their points themselves, but some object has to be bound.
    no_points: glow::VertexArray,
    shrink: Program<2>,
    grow: Program<2>,
    panel: Program<10>,
    /// The window as it was at the last capture.
    window: Option<Picture>,
    /// The same with half the size of the one before each.
    halves: Vec<Picture>,
    /// What lies right below a lens, and where that is.
    close: Option<Picture>,
    close_at: [i32; 2],
}

impl Parts {
    fn new(gl: &glow::Context) -> Result<Self, String> {
        let shrink = Program::new(gl, SCREEN, SHRINK, ["u_source", "u_step"])?;
        let grow = Program::new(gl, SCREEN, GROW, ["u_source", "u_step"])?;
        let panel = Program::new(gl, BOX, PANEL, PANEL_INPUTS)?;
        Ok(Self {
            // SAFETY: plain call.
            no_points: unsafe { gl.create_vertex_array()? },
            shrink,
            grow,
            panel,
            window: None,
            halves: Vec::new(),
            close: None,
            close_at: [0; 2],
        })
    }

    fn destroy(self, gl: &glow::Context) {
        // SAFETY: nothing uses them any more.
        unsafe {
            gl.delete_vertex_array(self.no_points);
            gl.delete_program(self.shrink.program);
            gl.delete_program(self.grow.program);
            gl.delete_program(self.panel.program);
        }
        let pictures = self.window.into_iter().chain(self.halves).chain(self.close);
        pictures.for_each(|picture| picture.destroy(gl));
    }

    /// Makes pictures that fit the window.
    fn fit(&mut self, gl: &glow::Context, size: [i32; 2], scale: f32) -> Result<(), String> {
        // About the same blur on every screen. Little, so shapes can still be told.
        let steps = (scale * 5.0).log2().round().clamp(2.0, 4.0) as usize;
        let fits = self.window.as_ref().is_some_and(|w| w.size == size);
        if fits && self.halves.len() == steps {
            return Ok(());
        }
        let old = self.window.take().into_iter().chain(self.halves.drain(..));
        old.for_each(|picture| picture.destroy(gl));
        self.window = Some(Picture::new(gl, size)?);
        for step in 1..=steps {
            let half = size.map(|length| (length >> step).max(1));
            self.halves.push(Picture::new(gl, half)?);
        }
        Ok(())
    }

    fn capture(
        &mut self,
        info: &PaintCallbackInfo,
        painter: &egui_glow::Painter,
    ) -> Result<(), String> {
        let gl = painter.gl();
        let size = info.screen_size_px.map(|length| length as i32);
        self.fit(gl, size, info.pixels_per_point)?;
        let Some(window) = &self.window else {
            return Ok(());
        };
        // SAFETY: all objects belong to this context and are complete. egui sets all
        // other states again after a callback.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(window.texture));
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, 0, 0, size[0], size[1]);
            gl.disable(glow::SCISSOR_TEST);
            gl.disable(glow::BLEND);
            gl.bind_vertex_array(Some(self.no_points));
            let pass = |program: &Program<2>, from: &Picture, to: &Picture, size: [i32; 2]| {
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(to.target));
                gl.viewport(0, 0, to.size[0], to.size[1]);
                gl.use_program(Some(program.program));
                gl.uniform_1_i32(program.input(0), 0);
                let [x, y] = size.map(|length| 0.5 / length as f32);
                gl.uniform_2_f32(program.input(1), x, y);
                gl.bind_texture(glow::TEXTURE_2D, Some(from.texture));
                gl.draw_arrays(glow::TRIANGLES, 0, 3);
            };
            let mut from = window;
            for to in &self.halves {
                pass(&self.shrink, from, to, to.size);
                from = to;
            }
            // A quarter of the size is fine enough for what is left.
            for to in self.halves[1..].iter().rev().skip(1) {
                pass(&self.grow, from, to, from.size);
                from = to;
            }
            gl.bind_framebuffer(glow::FRAMEBUFFER, painter.intermediate_fbo());
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        Ok(())
    }

    /// Keeps what has been painted right below a lens.
    fn look_closely(
        &mut self,
        info: &PaintCallbackInfo,
        painter: &egui_glow::Painter,
        around: Rect,
    ) -> Result<(), String> {
        let gl = painter.gl();
        let [width, height] = info.screen_size_px.map(|length| length as i32);
        let [left, bottom, right, top] = pixels(around, info).map(|x| x.round() as i32);
        let (left, bottom) = (left.clamp(0, width), bottom.clamp(0, height));
        let size = [
            (right.min(width) - left).max(0),
            (top.min(height) - bottom).max(0),
        ];
        let known = self.close.as_ref().map_or([0; 2], |close| close.size);
        if known[0] < size[0] || known[1] < size[1] || known[0] == 0 {
            let larger = [0, 1].map(|i| {
                let needed = known[i].max(size[i]).max(1);
                (needed + STEP - 1) / STEP * STEP
            });
            if let Some(close) = self.close.replace(Picture::new(gl, larger)?) {
                close.destroy(gl);
            }
        }
        let Some(close) = &self.close else {
            return Ok(());
        };
        self.close_at = [left, bottom];
        // SAFETY: the area lies inside of both pictures.
        unsafe {
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(close.texture));
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, 0, 0, left, bottom, size[0], size[1]);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        Ok(())
    }

    fn panel(
        &self,
        info: &PaintCallbackInfo,
        painter: &egui_glow::Painter,
        rect: Rect,
        pane: &Pane,
        is_lens: bool,
    ) -> Result<(), String> {
        let Pane {
            look,
            made_of,
            shade,
            opacity,
        } = *pane;
        let gl = painter.gl();
        let (sharp, blurred, origin) = if is_lens {
            let close = self.close.as_ref().ok_or("no lens")?;
            (close, close, self.close_at)
        } else {
            let window = self.window.as_ref().ok_or("nothing captured")?;
            let blurred = self.halves.get(1).ok_or("nothing captured")?;
            (window, blurred, [0; 2])
        };
        let scale = info.pixels_per_point;
        let radius = look.radius.min(0.5 * rect.width().min(rect.height()));
        let [width, height] = info.screen_size_px.map(|length| length as f32);
        let [r, g, b, _] = made_of.tint.to_normalized_gamma_f32();
        let inputs: [&[f32]; 8] = [
            &[width, height, scale, opacity],
            &pixels(rect, info),
            &[
                origin[0] as f32,
                origin[1] as f32,
                sharp.size[0] as f32,
                sharp.size[1] as f32,
            ],
            &[r, g, b, made_of.cover],
            &[radius * scale, made_of.limit, look.clear, made_of.rim],
            &[
                look.bend * scale,
                look.zoom,
                look.margin() * scale,
                look.glow,
            ],
            &[
                look.blur * scale,
                look.offset * scale,
                made_of.shadow,
                look.band * scale,
            ],
            &[shade[0], shade[1], shade[2], made_of.night],
        ];
        // SAFETY: all objects belong to this context. egui sets the states that change
        // here again after a callback.
        unsafe {
            gl.viewport(0, 0, width as i32, height as i32);
            gl.bind_vertex_array(Some(self.no_points));
            gl.use_program(Some(self.panel.program));
            for (i, values) in inputs.into_iter().enumerate() {
                gl.uniform_4_f32_slice(self.panel.input(i), values);
            }
            gl.uniform_1_i32(self.panel.input(8), 0);
            gl.uniform_1_i32(self.panel.input(9), 1);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(sharp.texture));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(blurred.texture));
            gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);
        }
        Ok(())
    }
}

/// Left, bottom, right and top in pixels from the lower left corner.
fn pixels(rect: Rect, info: &PaintCallbackInfo) -> [f32; 4] {
    let scale = info.pixels_per_point;
    let height = info.screen_size_px[1] as f32;
    [
        rect.left() * scale,
        height - rect.bottom() * scale,
        rect.right() * scale,
        height - rect.top() * scale,
    ]
}

struct Program<const INPUTS: usize> {
    program: glow::Program,
    inputs: [Option<glow::UniformLocation>; INPUTS],
}

impl<const INPUTS: usize> Program<INPUTS> {
    fn new(
        gl: &glow::Context,
        points: &str,
        colors: &str,
        inputs: [&str; INPUTS],
    ) -> Result<Self, String> {
        let version = ShaderVersion::get(gl);
        if !version.is_new_shader_interface() {
            return Err("old OpenGL".into());
        }
        let precision = if version.is_embedded() {
            "precision highp float;\n"
        } else {
            ""
        };
        let head = format!("{}{precision}", version.version_declaration());
        // SAFETY: all objects are created here and freed when something fails.
        unsafe {
            let program = gl.create_program()?;
            for (kind, text) in [
                (glow::VERTEX_SHADER, points),
                (glow::FRAGMENT_SHADER, colors),
            ] {
                let shader = gl.create_shader(kind)?;
                gl.shader_source(shader, &format!("{head}{text}"));
                gl.compile_shader(shader);
                let problem =
                    (!gl.get_shader_compile_status(shader)).then(|| gl.get_shader_info_log(shader));
                gl.attach_shader(program, shader);
                // It lives as long as the program.
                gl.delete_shader(shader);
                if let Some(problem) = problem {
                    gl.delete_program(program);
                    return Err(problem);
                }
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                let problem = gl.get_program_info_log(program);
                gl.delete_program(program);
                return Err(problem);
            }
            let inputs = inputs.map(|name| gl.get_uniform_location(program, name));
            Ok(Self { program, inputs })
        }
    }

    fn input(&self, index: usize) -> Option<&glow::UniformLocation> {
        self.inputs[index].as_ref()
    }
}

/// A triangle that covers the whole target.
const SCREEN: &str = "
out vec2 v_at;
void main() {
    vec2 corner = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
    v_at = corner;
    gl_Position = vec4(corner * 2.0 - 1.0, 0.0, 1.0);
}
";

/// The two halves of the blur by Marius Bjorge (Bandwidth-Efficient Rendering, 2015).
const SHRINK: &str = "
uniform sampler2D u_source;
uniform vec2 u_step;
in vec2 v_at;
out vec4 color;
void main() {
    vec4 sum = texture(u_source, v_at) * 4.0;
    sum += texture(u_source, v_at - u_step);
    sum += texture(u_source, v_at + u_step);
    sum += texture(u_source, v_at + vec2(u_step.x, -u_step.y));
    sum += texture(u_source, v_at + vec2(-u_step.x, u_step.y));
    color = sum / 8.0;
}
";
const GROW: &str = "
uniform sampler2D u_source;
uniform vec2 u_step;
in vec2 v_at;
out vec4 color;
void main() {
    vec4 sum = texture(u_source, v_at + vec2(-u_step.x * 2.0, 0.0));
    sum += texture(u_source, v_at + vec2(u_step.x * 2.0, 0.0));
    sum += texture(u_source, v_at + vec2(0.0, -u_step.y * 2.0));
    sum += texture(u_source, v_at + vec2(0.0, u_step.y * 2.0));
    sum += texture(u_source, v_at + u_step) * 2.0;
    sum += texture(u_source, v_at - u_step) * 2.0;
    sum += texture(u_source, v_at + vec2(u_step.x, -u_step.y)) * 2.0;
    sum += texture(u_source, v_at + vec2(-u_step.x, u_step.y)) * 2.0;
    color = sum / 12.0;
}
";

/// The panel with room for its shadow.
const BOX: &str = "
uniform vec4 u_window;
uniform vec4 u_rect;
uniform vec4 u_optics;
out vec2 v_at;
void main() {
    vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    v_at = mix(u_rect.xy - u_optics.z, u_rect.zw + u_optics.z, corner);
    gl_Position = vec4(v_at / u_window.xy * 2.0 - 1.0, 0.0, 1.0);
}
";
const PANEL_INPUTS: [&str; 10] = [
    "u_window",
    "u_rect",
    "u_source",
    "u_tint",
    "u_shape",
    "u_optics",
    "u_shadow",
    "u_shade",
    "u_blurred",
    "u_sharp",
];
/// All lengths are pixels, the origin is the lower left corner.
const PANEL: &str = "
uniform vec4 u_window;  // width, height, pixels per point, opacity
uniform vec4 u_rect;    // left, bottom, right, top
uniform vec4 u_source;  // origin and size of the pictures
uniform vec4 u_tint;    // color and share
uniform vec4 u_shape;   // radius, limit, clearness, rim
uniform vec4 u_optics;  // bend, zoom, margin, glow
uniform vec4 u_shadow;  // blur, offset, alpha, width of the bent edge
uniform vec4 u_shade;   // color of the shadow, whether the light is limited instead of the dark
uniform sampler2D u_blurred;
uniform sampler2D u_sharp;
in vec2 v_at;
out vec4 color;

vec2 corner(vec2 p, vec2 extent) {
    return abs(p) - extent + u_shape.x;
}

// Distance to the edge, negative inside.
float edge(vec2 q) {
    return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - u_shape.x;
}

// What is nearer to zero than the limit passes as it is, what is farther comes close to it.
vec3 near(vec3 color) {
    float most = max(color.r, max(color.g, color.b));
    float knee = 0.75 * u_shape.y;
    float room = u_shape.y - knee;
    float least = most < knee ? most : knee + room * (1.0 - exp((knee - most) / room));
    return color * least / max(most, 1e-4);
}

float noise(vec2 p) {
    return fract(52.9829189 * fract(dot(p, vec2(0.06711056, 0.00583715)))) - 0.5;
}

void main() {
    float point = u_window.z;
    vec2 middle = (u_rect.xy + u_rect.zw) * 0.5;
    vec2 extent = (u_rect.zw - u_rect.xy) * 0.5;
    vec2 p = v_at - middle;
    vec2 q = corner(p, extent);
    float outside = edge(q);
    float inside = clamp(0.5 - outside, 0.0, 1.0);

    // The shadow, with a dark line right at the edge.
    float far = max(edge(corner(p + vec2(0.0, u_shadow.y), extent)) + u_shadow.x * 0.3, 0.0);
    far /= u_shadow.x;
    float shade = u_shadow.z * exp(-3.2 * far * far);
    float line = outside / (1.6 * point);
    shade = max(shade, 0.9 * u_shadow.z * exp(-line * line));

    // The direction in which the surface falls off, and how steep it is there.
    vec2 fall = q.x > 0.0 && q.y > 0.0 ? normalize(q)
        : q.x > q.y ? vec2(1.0, 0.0) : vec2(0.0, 1.0);
    fall *= vec2(p.x < 0.0 ? -1.0 : 1.0, p.y < 0.0 ? -1.0 : 1.0);
    float depth = max(-outside, 0.0);
    float slope = clamp(1.0 - depth / min(u_shadow.w, u_shape.x), 0.0, 1.0);
    float bend = 1.0 - sqrt(1.0 - slope * slope);

    // Glass bends blue more than red, which shows where it is steep.
    vec2 flat_at = middle + p * u_optics.y;
    vec2 way = fall * bend * u_optics.x;
    // Only the very edge is clear. Further in, what goes by would be read with the labels.
    float soft = 1.0 - max(u_shape.z, 0.8 * slope * slope * slope);
    vec3 behind;
    for (int i = 0; i < 3; i++) {
        vec2 at = flat_at - way * (0.88 + 0.12 * float(i));
        at = (at - u_source.xy) / u_source.zw;
        behind[i] = mix(texture(u_sharp, at)[i], texture(u_blurred, at)[i], soft);
    }
    float light = dot(behind, vec3(0.2126, 0.7152, 0.0722));
    behind = max(mix(vec3(light), behind, u_optics.w), 0.0);
    behind = min(behind, 1.0);
    // Ink can be read before what is near to white, and light text before what is near to black.
    behind = mix(1.0 - near(1.0 - behind), near(behind), u_shade.w);
    vec3 glass = mix(behind, u_tint.rgb, u_tint.a);

    // Light from the upper left runs along the edge and leaves it on the other side, where
    // the glass is thick and dark. The clearer it is the more of that can be seen.
    float facing = dot(fall, vec2(-0.45, 0.893));
    float rim = 1.0 - smoothstep(0.3 * point, 1.35 * point, depth);
    float shine = 0.13 + 0.42 * pow(max(facing, 0.0), 1.5) + 0.22 * pow(max(-facing, 0.0), 2.0);
    float sheen = 0.05 * slope * slope * max(facing, 0.0);
    float thick = (0.14 - 0.10 * u_tint.a) * slope * slope * (0.35 + 0.65 * max(-facing, 0.0));
    glass += u_shape.w * (rim * shine + sheen - thick * (1.0 - rim));
    glass += noise(gl_FragCoord.xy) / 255.0;

    // It gathers in the shadow, as below a drop of water.
    float below = max(-dot(fall, vec2(-0.3, 0.954)), 0.0);
    float ring = (outside - 4.5 * point) / (4.0 * point);
    float leak = 0.055 * u_shape.w * below * below * exp(-ring * ring) * step(0.0, outside);

    float cover = inside + shade * (1.0 - inside);
    vec3 caught = leak + u_shade.rgb * shade;
    color = vec4(clamp(glass, 0.0, 1.0) * inside + caught * (1.0 - inside), cover) * u_window.w;
}
";
