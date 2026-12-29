//! Draws the windows of a `Desk` with the graphics card. Pictures that are already in its memory are not copied.

use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_void};
use std::sync::Arc;

use eframe::egui_glow::{ShaderVersion, glow};
use glow::HasContext as _;
use khronos_egl as egl;
use smithay::backend::allocator::dmabuf::{Dmabuf, WeakDmabuf};
use smithay::backend::allocator::{Buffer as _, Format, Fourcc, Modifier};
use std::os::fd::AsRawFd;

use crate::desk::{GpuFormats, Quad, Source};

type Ptr = *mut c_void;
type CreateImage = unsafe extern "system" fn(Ptr, Ptr, u32, Ptr, *const i32) -> Ptr;
type DestroyImage = unsafe extern "system" fn(Ptr, Ptr) -> u32;
type TargetTexture = unsafe extern "system" fn(u32, Ptr);
type QueryFormats = unsafe extern "system" fn(Ptr, i32, *mut i32, *mut i32) -> u32;
type QueryModifiers = unsafe extern "system" fn(Ptr, i32, i32, *mut u64, *mut u32, *mut i32) -> u32;
type QueryDisplay = unsafe extern "system" fn(Ptr, i32, *mut isize) -> u32;
type QueryDevice = unsafe extern "system" fn(Ptr, i32) -> *const c_char;

const LINUX_DMA_BUF: u32 = 0x3270;
const LINUX_DRM_FOURCC: i32 = 0x3271;
const DEVICE: i32 = 0x322C;
const RENDER_NODE: i32 = 0x3377;
/// File, offset, pitch, and the two halves of the modifier for each plane.
const PLANES: [[i32; 5]; 4] = [
    [0x3272, 0x3273, 0x3274, 0x3443, 0x3444],
    [0x3275, 0x3276, 0x3277, 0x3445, 0x3446],
    [0x3278, 0x3279, 0x327A, 0x3447, 0x3448],
    [0x3440, 0x3441, 0x3442, 0x3449, 0x344A],
];

pub type Egl = egl::DynamicInstance<egl::EGL1_4>;

pub fn load_egl() -> Option<Egl> {
    // SAFETY: this is the EGL library of the system, and eframe uses the same one.
    unsafe { egl::DynamicInstance::<egl::EGL1_4>::load_required() }.ok()
}

/// How the driver shares pictures between programs.
pub struct Gpu {
    display: usize,
    create: CreateImage,
    destroy: DestroyImage,
    target: TargetTexture,
    pub formats: GpuFormats,
}

impl Gpu {
    /// Needs the OpenGL context of the window. `None` on drivers without this, and then the pictures are copied.
    pub fn detect() -> Option<Gpu> {
        let egl = load_egl()?;
        let display = egl.get_current_display()?.as_ptr();
        // SAFETY: each name has the type that its EGL extension gives it, and null names are left out by `?`.
        unsafe {
            let find = |name| egl.get_proc_address(name);
            let query_formats: QueryFormats = std::mem::transmute(find("eglQueryDmaBufFormatsEXT")?);
            let query_modifiers: QueryModifiers = std::mem::transmute(find("eglQueryDmaBufModifiersEXT")?);
            let query_display: QueryDisplay = std::mem::transmute(find("eglQueryDisplayAttribEXT")?);
            let query_device: QueryDevice = std::mem::transmute(find("eglQueryDeviceStringEXT")?);

            let mut device = 0isize;
            if query_display(display, DEVICE, &mut device) == 0 {
                return None;
            }
            let node = query_device(device as Ptr, RENDER_NODE);
            if node.is_null() {
                return None;
            }
            let mut info: libc::stat = std::mem::zeroed();
            if libc::stat(CStr::from_ptr(node).as_ptr(), &mut info) != 0 {
                return None;
            }

            let mut count = 0;
            query_formats(display, 0, std::ptr::null_mut(), &mut count);
            let mut codes = vec![0; count as usize];
            query_formats(display, count, codes.as_mut_ptr(), &mut count);
            let mut formats = Vec::new();
            for code in codes {
                let Ok(fourcc) = Fourcc::try_from(code as u32) else { continue };
                let mut count = 0;
                query_modifiers(display, code, 0, std::ptr::null_mut(), std::ptr::null_mut(), &mut count);
                let mut modifiers = vec![0u64; count as usize];
                let mut external = vec![0u32; count as usize];
                query_modifiers(display, code, count, modifiers.as_mut_ptr(), external.as_mut_ptr(), &mut count);
                // The others are video formats, which the shader here cannot read.
                let plain = modifiers.into_iter().zip(external).filter(|(_, external)| *external == 0);
                formats.extend(plain.map(|(modifier, _)| Format { code: fourcc, modifier: Modifier::from(modifier) }));
            }
            Some(Gpu {
                display: display as usize,
                create: std::mem::transmute::<extern "system" fn(), CreateImage>(find("eglCreateImageKHR")?),
                destroy: std::mem::transmute::<extern "system" fn(), DestroyImage>(find("eglDestroyImageKHR")?),
                target: std::mem::transmute::<extern "system" fn(), TargetTexture>(find(
                    "glEGLImageTargetTexture2DOES",
                )?),
                formats: GpuFormats { device: info.st_rdev, formats },
            })
        }
    }

    unsafe fn bind(&self, gl: &glow::Context, picture: &Dmabuf) -> Option<glow::Texture> {
        let size = picture.size();
        let format = picture.format();
        let mut list = vec![egl::WIDTH, size.w, egl::HEIGHT, size.h, LINUX_DRM_FOURCC, format.code as u32 as i32];
        let planes = picture.handles().zip(picture.offsets()).zip(picture.strides()).zip(PLANES);
        for (((file, offset), stride), [fd, off, pitch, low, high]) in planes {
            list.extend([fd, file.as_raw_fd(), off, offset as i32, pitch, stride as i32]);
            if picture.has_modifier() {
                let modifier = u64::from(format.modifier);
                list.extend([low, modifier as u32 as i32, high, (modifier >> 32) as i32]);
            }
        }
        list.push(egl::NONE);
        // SAFETY: the caller has the OpenGL context, and the list ends with NONE.
        unsafe {
            let display = self.display as Ptr;
            let image =
                (self.create)(display, std::ptr::null_mut(), LINUX_DMA_BUF, std::ptr::null_mut(), list.as_ptr());
            if image.is_null() {
                eprintln!("twofold: the graphics driver refused a picture in format {format:?}");
                return None;
            }
            let texture = new_texture(gl)?;
            (self.target)(glow::TEXTURE_2D, image);
            // The texture keeps the memory.
            (self.destroy)(display, image);
            Some(texture)
        }
    }
}

unsafe fn new_texture(gl: &glow::Context) -> Option<glow::Texture> {
    // SAFETY: the caller has the OpenGL context.
    unsafe {
        let texture = gl.create_texture().ok()?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        for (name, value) in [
            (glow::TEXTURE_MIN_FILTER, glow::LINEAR),
            (glow::TEXTURE_MAG_FILTER, glow::LINEAR),
            (glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE),
            (glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE),
        ] {
            gl.tex_parameter_i32(glow::TEXTURE_2D, name, value as i32);
        }
        Some(texture)
    }
}

/// A picture of what a pane shows.
#[derive(Clone)]
pub struct Shot {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

/// Draws one pane.
#[derive(Default)]
pub struct Canvas {
    gpu: Option<Arc<Gpu>>,
    program: Option<(glow::Program, glow::VertexArray)>,
    shared: HashMap<WeakDmabuf, glow::Texture>,
    copied: HashMap<u32, (glow::Texture, u64)>,
    /// The apps get these pictures back when the next ones are on the screen.
    held: Vec<Quad>,
    /// Set this to get a `shot` with the next frame.
    pub wants_shot: bool,
    pub shot: Option<Shot>,
}

const VERTEX: &str = "
uniform vec4 place;
uniform vec4 part;
out vec2 at;
void main() {
    vec2 corner = vec2(float(gl_VertexID & 1), float(gl_VertexID >> 1));
    at = mix(part.xy, part.zw, corner);
    vec2 pos = mix(place.xy, place.zw, corner);
    gl_Position = vec4(pos.x * 2.0 - 1.0, 1.0 - pos.y * 2.0, 0.0, 1.0);
}";

const FRAGMENT: &str = "
#ifdef GL_ES
precision mediump float;
#endif
uniform sampler2D picture;
in vec2 at;
out vec4 color;
void main() { color = texture(picture, at); }";

impl Canvas {
    pub fn new(gpu: Option<Arc<Gpu>>) -> Canvas {
        Canvas { gpu, ..Default::default() }
    }

    /// Draws the quads of a window with this size over the whole viewport. egui calls it with its own OpenGL context.
    pub fn draw(&mut self, gl: &glow::Context, quads: Vec<Quad>, size: (f32, f32), pixels: [i32; 2]) {
        // SAFETY: this runs on the thread of the window, while egui paints, and egui sets its state again after it.
        unsafe {
            self.draw_quads(gl, &quads, size);
            if std::mem::take(&mut self.wants_shot) {
                self.shot = self.take_shot(gl, &quads, size, pixels);
            }
        }
        self.held = quads;
        self.shared.retain(|buffer, texture| {
            let keep = !buffer.is_gone();
            if !keep {
                // SAFETY: as above, and nothing draws this texture any more.
                unsafe { gl.delete_texture(*texture) };
            }
            keep
        });
    }

    unsafe fn draw_quads(&mut self, gl: &glow::Context, quads: &[Quad], size: (f32, f32)) {
        // SAFETY: `draw` has the OpenGL context.
        unsafe {
            if self.program.is_none() {
                self.program = build(gl).inspect_err(|e| eprintln!("twofold: cannot draw the panes: {e}")).ok();
            }
            let Some((program, vertices)) = self.program else { return };
            let textures: Vec<_> = quads.iter().map(|quad| self.texture(gl, &quad.source)).collect();
            gl.use_program(Some(program));
            gl.bind_vertex_array(Some(vertices));
            gl.active_texture(glow::TEXTURE0);
            gl.enable(glow::BLEND);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            let (place, part) = (gl.get_uniform_location(program, "place"), gl.get_uniform_location(program, "part"));
            for (quad, texture) in quads.iter().zip(textures) {
                let Some(texture) = texture else { continue };
                gl.bind_texture(glow::TEXTURE_2D, Some(texture));
                let (x, y) = (quad.min.0 / size.0, quad.min.1 / size.1);
                gl.uniform_4_f32(place.as_ref(), x, y, x + quad.size.0 / size.0, y + quad.size.1 / size.1);
                let [left, top, right, bottom] = quad.uv;
                gl.uniform_4_f32(part.as_ref(), left, top, right, bottom);
                gl.draw_arrays(glow::TRIANGLE_STRIP, 0, 4);
            }
            gl.bind_vertex_array(None);
        }
    }

    unsafe fn texture(&mut self, gl: &glow::Context, source: &Source) -> Option<glow::Texture> {
        // SAFETY: `draw` has the OpenGL context.
        unsafe {
            match source {
                Source::Gpu(picture, _) => {
                    let key = picture.weak();
                    if let Some(texture) = self.shared.get(&key) {
                        return Some(*texture);
                    }
                    let texture = self.gpu.as_ref()?.bind(gl, picture)?;
                    self.shared.insert(key, texture);
                    Some(texture)
                }
                Source::Pixels(pixels) => {
                    let (texture, version) = match self.copied.get_mut(&pixels.surface) {
                        Some(entry) => entry,
                        None => self.copied.entry(pixels.surface).or_insert((new_texture(gl)?, 0)),
                    };
                    if *version != pixels.version {
                        *version = pixels.version;
                        gl.bind_texture(glow::TEXTURE_2D, Some(*texture));
                        upload(gl, pixels.size.0, pixels.size.1, Some(&pixels.rgba));
                    }
                    Some(*texture)
                }
            }
        }
    }

    unsafe fn take_shot(
        &mut self,
        gl: &glow::Context,
        quads: &[Quad],
        size: (f32, f32),
        [w, h]: [i32; 2],
    ) -> Option<Shot> {
        // SAFETY: `draw` has the OpenGL context. The buffer has room for every pixel.
        unsafe {
            let texture = new_texture(gl)?;
            upload(gl, w, h, None);
            let frame = gl.create_framebuffer().ok()?;
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(frame));
            gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(texture), 0);
            gl.disable(glow::SCISSOR_TEST);
            gl.viewport(0, 0, w, h);
            gl.clear_color(0.0, 0.0, 0.0, 1.0);
            gl.clear(glow::COLOR_BUFFER_BIT);
            self.draw_quads(gl, quads, size);
            let row = w as usize * 4;
            let mut upside_down = vec![0; row * h as usize];
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.read_pixels(
                0,
                0,
                w,
                h,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut upside_down)),
            );
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.delete_framebuffer(frame);
            gl.delete_texture(texture);
            let rgba = upside_down.chunks_exact(row).rev().flatten().copied().collect();
            Some(Shot { size: [w as usize, h as usize], rgba })
        }
    }
}

unsafe fn upload(gl: &glow::Context, w: i32, h: i32, rgba: Option<&[u8]>) {
    // SAFETY: the caller bound the texture, and a picture has four bytes for each pixel.
    unsafe {
        gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
        let data = glow::PixelUnpackData::Slice(rgba);
        gl.tex_image_2d(glow::TEXTURE_2D, 0, glow::RGBA8 as i32, w, h, 0, glow::RGBA, glow::UNSIGNED_BYTE, data);
    }
}

unsafe fn build(gl: &glow::Context) -> Result<(glow::Program, glow::VertexArray), String> {
    let version = ShaderVersion::get(gl).version_declaration();
    // SAFETY: the caller has the OpenGL context.
    unsafe {
        let program = gl.create_program()?;
        for (kind, text) in [(glow::VERTEX_SHADER, VERTEX), (glow::FRAGMENT_SHADER, FRAGMENT)] {
            let shader = gl.create_shader(kind)?;
            gl.shader_source(shader, &format!("{version}{text}"));
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                return Err(gl.get_shader_info_log(shader));
            }
            gl.attach_shader(program, shader);
        }
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            return Err(gl.get_program_info_log(program));
        }
        Ok((program, gl.create_vertex_array()?))
    }
}
