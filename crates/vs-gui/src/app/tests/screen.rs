//! Draws the UI without a window, by means of the EGL library of the system.

use std::cell::RefCell;
#[cfg(unix)]
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use eframe::egui::epaint::ClippedShape;
use eframe::egui::{Context, FullOutput, TexturesDelta};
use eframe::egui_glow::Painter;
use eframe::glow::{self, HasContext, PixelPackData};
use egui_kittest::TestRenderer;

#[cfg(unix)]
type Handle = *mut c_void;

#[cfg(unix)]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> Handle;
    fn dlsym(library: Handle, name: *const c_char) -> Handle;
}

#[cfg(unix)]
const NONE: i32 = 0x3038;

/// Finds a function of the library.
///
/// # Safety
/// `F` has to be the type of that function.
#[cfg(unix)]
unsafe fn function<F: Copy>(library: Handle, name: &CStr) -> Option<F> {
    // SAFETY: the library is open. Function pointers have the size of any pointer.
    unsafe {
        let found = dlsym(library, name.as_ptr());
        (!found.is_null()).then(|| std::mem::transmute_copy(&found))
    }
}

#[cfg(not(unix))]
fn context(_: [u32; 2]) -> Option<glow::Context> {
    None
}

/// Makes a context with a surface of that size current on this thread.
#[cfg(unix)]
fn context([width, height]: [u32; 2]) -> Option<glow::Context> {
    type GetProc = unsafe extern "C" fn(*const c_char) -> Handle;
    type Display = unsafe extern "C" fn(u32, Handle, *const isize) -> Handle;
    type Initialize = unsafe extern "C" fn(Handle, *mut i32, *mut i32) -> u32;
    type BindApi = unsafe extern "C" fn(u32) -> u32;
    type Choose = unsafe extern "C" fn(Handle, *const i32, *mut Handle, i32, *mut i32) -> u32;
    type Surface = unsafe extern "C" fn(Handle, Handle, *const i32) -> Handle;
    type Create = unsafe extern "C" fn(Handle, Handle, Handle, *const i32) -> Handle;
    type Current = unsafe extern "C" fn(Handle, Handle, Handle, Handle) -> u32;
    // SAFETY: the types belong to the functions, all lists end with `NONE`, and every
    // handle is checked before it is used.
    unsafe {
        let library = dlopen(c"libEGL.so.1".as_ptr(), 2);
        if library.is_null() {
            return None;
        }
        let get_proc: GetProc = function(library, c"eglGetProcAddress")?;
        let display: Display = function(library, c"eglGetPlatformDisplay")?;
        // Of Mesa, needs neither a screen nor a graphics card.
        let display = display(0x31DD, std::ptr::null_mut(), std::ptr::null());
        let initialize: Initialize = function(library, c"eglInitialize")?;
        let bind_api: BindApi = function(library, c"eglBindAPI")?;
        let (mut major, mut minor) = (0, 0);
        if display.is_null() || initialize(display, &mut major, &mut minor) == 0 {
            return None;
        }
        bind_api(0x30A2);
        let wanted = [
            0x3033, 1, 0x3040, 8, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, NONE,
        ];
        let (mut config, mut count) = (std::ptr::null_mut(), 0);
        let choose: Choose = function(library, c"eglChooseConfig")?;
        if choose(display, wanted.as_ptr(), &mut config, 1, &mut count) == 0 || count == 0 {
            return None;
        }
        let size = [0x3057, width as i32, 0x3056, height as i32, NONE];
        let surface: Surface = function(library, c"eglCreatePbufferSurface")?;
        let surface = surface(display, config, size.as_ptr());
        let version = [0x3098, 3, 0x30FB, 3, 0x30FD, 1, NONE];
        let create: Create = function(library, c"eglCreateContext")?;
        let context = create(display, config, std::ptr::null_mut(), version.as_ptr());
        let current: Current = function(library, c"eglMakeCurrent")?;
        if surface.is_null()
            || context.is_null()
            || current(display, surface, surface, context) == 0
        {
            return None;
        }
        Some(glow::Context::from_loader_function(|name| {
            let name = CString::new(name).unwrap_or_default();
            get_proc(name.as_ptr()).cast_const()
        }))
    }
}

struct State {
    painter: Painter,
    size: [u32; 2],
    /// Since the last picture.
    textures: Vec<TexturesDelta>,
}

/// Can be shared with a test harness.
#[derive(Clone)]
pub struct Screen(Rc<RefCell<State>>);

impl TestRenderer for Screen {
    fn handle_delta(&mut self, delta: &TexturesDelta) {
        self.0.borrow_mut().textures.push(delta.clone());
    }
}

impl Screen {
    /// `None` if the system cannot do it.
    pub fn new(size: [u32; 2]) -> Option<Self> {
        let gl = Arc::new(context(size)?);
        let painter = Painter::new(gl, "", None, true).ok()?;
        Some(Self(Rc::new(RefCell::new(State {
            painter,
            size,
            textures: Vec::new(),
        }))))
    }

    pub fn gl(&self) -> Arc<glow::Context> {
        self.0.borrow().painter.gl().clone()
    }

    /// Draws a frame, returns rows of RGBA from top to bottom.
    pub fn draw(&self, ctx: &Context, output: &FullOutput) -> Vec<u8> {
        self.draw_shapes(ctx, output.shapes.clone(), output.pixels_per_point)
    }

    /// Draws a part of a frame, or something that was changed in it.
    pub fn draw_shapes(&self, ctx: &Context, shapes: Vec<ClippedShape>, scale: f32) -> Vec<u8> {
        let State {
            painter,
            size,
            textures,
        } = &mut *self.0.borrow_mut();
        let shapes = ctx.tessellate(shapes, scale);
        painter.clear(*size, [0.0, 0.0, 0.0, 1.0]);
        let mut delta = TexturesDelta::default();
        for next in textures.drain(..) {
            delta.append(next);
        }
        painter.paint_and_update_textures(*size, scale, &shapes, &delta);
        let [width, height] = *size;
        let row = width as usize * 4;
        let mut pixels = vec![0; row * height as usize];
        // SAFETY: the buffer has room for all pixels.
        unsafe {
            painter.gl().read_pixels(
                0,
                0,
                width as i32,
                height as i32,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                PixelPackData::Slice(Some(&mut pixels)),
            );
        }
        pixels.chunks_exact(row).rev().flatten().copied().collect()
    }

    /// What happens in a window without a size.
    pub fn draw_minimized(&self, ctx: &Context, output: &FullOutput) {
        let shapes = ctx.tessellate(output.shapes.clone(), output.pixels_per_point);
        let painter = &mut self.0.borrow_mut().painter;
        painter.paint_primitives([0, 0], output.pixels_per_point, &shapes);
    }

    pub fn save(&self, ctx: &Context, output: &FullOutput, path: &Path) {
        let size = self.0.borrow().size;
        std::fs::write(path, self::png(size, &self.draw(ctx, output))).unwrap();
    }

    /// Saves a part, with every pixel as `zoom` of them. Its place is in pixels.
    pub fn save_part(
        &self,
        ctx: &Context,
        output: &FullOutput,
        path: &Path,
        [left, top, width, height, zoom]: [u32; 5],
    ) {
        let whole = self.0.borrow().size;
        let all = self.draw(ctx, output);
        let size = [
            width.min(whole[0] - left) * zoom,
            height.min(whole[1] - top) * zoom,
        ];
        let at = |x: u32, y: u32| {
            let start = ((top + y / zoom) * whole[0] + left + x / zoom) as usize * 4;
            &all[start..start + 4]
        };
        let part: Vec<u8> = (0..size[1])
            .flat_map(|y| (0..size[0]).flat_map(move |x| at(x, y).iter().copied()))
            .collect();
        std::fs::write(path, self::png(size, &part)).unwrap();
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.painter.destroy();
    }
}

fn png([width, height]: [u32; 2], rgba: &[u8]) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = png::Encoder::new(&mut file, width, height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::Fast);
    let mut writer = encoder.write_header().unwrap();
    let colors: Vec<u8> = rgba
        .chunks_exact(4)
        .flat_map(|p| [p[0], p[1], p[2]])
        .collect();
    writer.write_image_data(&colors).unwrap();
    writer.finish().unwrap();
    file
}
