//! Draws mpv's picture inside the egui window. mpv renders into our own framebuffer at the size of
//! the video area, and a blit copies it to the window. A new picture is drawn only when mpv has one
//! or the size changed, so moving the mouse over a paused 4K video costs a blit, not a render.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Rect};
use eframe::egui_glow;
use eframe::glow::{self, HasContext};

use crate::mpv::{Display, Mpv, ProcAddress, Render};

#[derive(Default)]
struct Inner {
    render: Option<Render>,
    failed: Option<String>,
    fbo: Option<glow::Framebuffer>,
    tex: Option<glow::Texture>,
    size: (i32, i32),
}

#[derive(Clone)]
pub struct Video {
    inner: Arc<Mutex<Inner>>,
    loader: Option<ProcAddress>,
    display: Display,
}

impl Video {
    pub fn new(loader: Option<ProcAddress>, display: Display) -> Video {
        Video { inner: Default::default(), loader, display }
    }

    /// True once mpv's renderer exists. Files loaded before it get no video output.
    pub fn ready(&self) -> bool {
        self.inner.lock().is_ok_and(|i| i.render.is_some())
    }

    /// Why mpv cannot draw, once the first paint has tried.
    pub fn failed(&self) -> Option<String> {
        self.inner.lock().ok()?.failed.clone()
    }

    /// Paints the video into `rect`. The first call sets up mpv's renderer.
    pub fn paint(&self, ui: &egui::Ui, rect: Rect, mpv: &Arc<Mpv>) {
        let me = self.clone();
        let mpv = mpv.clone();
        let ctx = ui.ctx().clone();
        let cb = egui_glow::CallbackFn::new(move |info, painter| {
            let vp = info.viewport_in_pixels();
            let Ok(mut inner) = me.inner.lock() else { return };
            if inner.render.is_none() && inner.failed.is_none() {
                let Some(loader) = me.loader.clone() else {
                    inner.failed = Some("This window has no OpenGL loader".into());
                    return;
                };
                let ctx = ctx.clone();
                match Render::new(mpv.clone(), loader, me.display, move || ctx.request_repaint()) {
                    Ok(r) => inner.render = Some(r),
                    Err(e) => {
                        eprintln!("matinee: {e}");
                        inner.failed = Some(e)
                    }
                }
            }
            // SAFETY: egui calls paint callbacks on the GL thread with the context current.
            unsafe { inner.draw(painter.gl(), vp.left_px, vp.from_bottom_px, vp.width_px, vp.height_px) };
        });
        ui.painter().add(egui::PaintCallback { rect, callback: Arc::new(cb) });
    }

    /// Frees mpv's renderer and our framebuffer. Call it from `on_exit`, while GL is current.
    pub fn destroy(&self, gl: Option<&glow::Context>) {
        let Ok(mut inner) = self.inner.lock() else { return };
        inner.render = None;
        if let Some(gl) = gl {
            unsafe { inner.free(gl) };
        }
    }
}

impl Inner {
    unsafe fn free(&mut self, gl: &glow::Context) {
        unsafe {
            if let Some(f) = self.fbo.take() {
                gl.delete_framebuffer(f);
            }
            if let Some(t) = self.tex.take() {
                gl.delete_texture(t);
            }
        }
        self.size = (0, 0);
    }

    unsafe fn draw(&mut self, gl: &glow::Context, x: i32, y: i32, w: i32, h: i32) {
        if self.render.is_none() || w <= 0 || h <= 0 {
            return;
        }
        unsafe {
            let resized = self.size != (w, h) || self.fbo.is_none();
            if resized {
                self.free(gl);
                let Ok(tex) = gl.create_texture() else { return };
                gl.bind_texture(glow::TEXTURE_2D, Some(tex));
                gl.tex_image_2d(
                    glow::TEXTURE_2D,
                    0,
                    glow::RGBA8 as i32,
                    w,
                    h,
                    0,
                    glow::RGBA,
                    glow::UNSIGNED_BYTE,
                    glow::PixelUnpackData::Slice(None),
                );
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, glow::LINEAR as i32);
                gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, glow::LINEAR as i32);
                gl.bind_texture(glow::TEXTURE_2D, None);
                let Ok(fbo) = gl.create_framebuffer() else {
                    gl.delete_texture(tex);
                    return;
                };
                let prev = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
                gl.framebuffer_texture_2d(glow::FRAMEBUFFER, glow::COLOR_ATTACHMENT0, glow::TEXTURE_2D, Some(tex), 0);
                gl.bind_framebuffer(glow::FRAMEBUFFER, prev);
                self.fbo = Some(fbo);
                self.tex = Some(tex);
                self.size = (w, h);
            }
            let Some(fbo) = self.fbo else { return };
            let render = self.render.as_ref().expect("checked above");
            let prev_draw = gl.get_parameter_framebuffer(glow::DRAW_FRAMEBUFFER_BINDING);
            let prev_read = gl.get_parameter_framebuffer(glow::READ_FRAMEBUFFER_BINDING);
            if render.wants_frame() || resized {
                render.draw(fbo.0.get(), w, h);
            }
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, Some(fbo));
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw);
            gl.disable(glow::SCISSOR_TEST);
            gl.blit_framebuffer(0, 0, w, h, x, y, x + w, y + h, glow::COLOR_BUFFER_BIT, glow::NEAREST);
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, prev_read);
            gl.bind_framebuffer(glow::DRAW_FRAMEBUFFER, prev_draw);
        }
    }
}
