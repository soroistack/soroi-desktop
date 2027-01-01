//! Twofold without a window: `twofold --check` draws every change into a picture and says what is wrong with it.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Rect, pos2, vec2};
use eframe::egui_glow::{Painter, glow};
use khronos_egl as egl;

use crate::app::{App, SERVER_START, Start, Status};
use crate::gl::{Egl, load_egl};
use crate::review::{Review, Side};

const SIZE: [u32; 2] = [1600, 1000];
const FRAME: Duration = Duration::from_millis(16);
const MOVING: Duration = Duration::from_secs(6);
const PATIENCE: Duration = Duration::from_secs(25);
const SURFACELESS: egl::Enum = 0x31DD;

type GetDisplay = unsafe extern "system" fn(egl::Enum, *mut std::ffi::c_void, *const egl::Int) -> egl::EGLDisplay;

/// A window that nobody sees, on the real graphics card.
pub struct Stage {
    ctx: egui::Context,
    painter: Painter,
    pub app: App,
    began: Instant,
}

/// The first graphics card, without a desktop.
fn gl_context(egl: &Egl) -> Option<glow::Context> {
    // SAFETY: the name has this type, and `load_egl` keeps the library loaded.
    let display = unsafe {
        let get: GetDisplay = std::mem::transmute(egl.get_proc_address("eglGetPlatformDisplayEXT")?);
        egl::Display::from_ptr(get(SURFACELESS, std::ptr::null_mut(), std::ptr::null()))
    };
    egl.initialize(display).ok()?;
    egl.bind_api(egl::OPENGL_ES_API).ok()?;
    let want = [
        egl::SURFACE_TYPE,
        egl::PBUFFER_BIT,
        egl::RENDERABLE_TYPE,
        0x40,
        egl::RED_SIZE,
        8,
        egl::GREEN_SIZE,
        8,
        egl::BLUE_SIZE,
        8,
        egl::NONE,
    ];
    let config = egl.choose_first_config(display, &want).ok()??;
    let context = egl.create_context(display, config, None, &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE]).ok()?;
    let size = [egl::WIDTH, SIZE[0] as i32, egl::HEIGHT, SIZE[1] as i32, egl::NONE];
    let surface = egl.create_pbuffer_surface(display, config, &size).ok()?;
    egl.make_current(display, Some(surface), Some(surface), Some(context)).ok()?;
    let find = |name: &str| egl.get_proc_address(name).map_or(std::ptr::null(), |f| f as *const _);
    // SAFETY: the context is current on this thread, and it stays so until the program ends.
    Some(unsafe { glow::Context::from_loader_function(find) })
}

impl Stage {
    pub fn new(start: Start) -> Result<Stage, String> {
        let gl = load_egl().and_then(|egl| {
            let gl = gl_context(&egl);
            // The functions of the context live as long as the library.
            std::mem::forget(egl);
            gl
        });
        let gl = Arc::new(gl.ok_or("the graphics driver gives no context without a window")?);
        let painter = Painter::new(gl, "", None, false).map_err(|e| e.to_string())?;
        let ctx = egui::Context::default();
        let app = App::new(&ctx, start)?;
        Ok(Stage { ctx, painter, app, began: Instant::now() })
    }

    pub fn frame(&mut self) {
        self.frame_with(Vec::new());
    }

    fn frame_with(&mut self, events: Vec<egui::Event>) {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(SIZE[0] as f32, SIZE[1] as f32));
        let mut input = egui::RawInput {
            screen_rect: Some(screen),
            time: Some(self.began.elapsed().as_secs_f64()),
            focused: true,
            events,
            max_texture_side: Some(self.painter.max_texture_side()),
            ..Default::default()
        };
        self.app.take_input(&self.ctx, &mut input);
        let mut output = self.ctx.run_ui(input, |ui| self.app.frame(ui));
        let shapes = self.ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        self.painter.clear(SIZE, [0.0, 0.0, 0.0, 1.0]);
        self.painter.paint_and_update_textures(SIZE, output.pixels_per_point, &shapes, &mut output.textures_delta);
        std::thread::sleep(FRAME);
    }

    /// Draws until the change is on the screen. False when it took too long.
    pub fn settle(&mut self) -> bool {
        let since = Instant::now();
        // The first frames place the panes.
        (0..20).for_each(|_| self.frame());
        let serves = self.app.review.as_ref().is_some_and(|r| r.serve.is_some());
        let patience = if serves { PATIENCE + SERVER_START } else { PATIENCE };
        while since.elapsed() < patience {
            if self.app.is_settled(&self.ctx) {
                self.frame();
                return true;
            }
            // A game never stops moving.
            let waits = |status| matches!(status, Status::Loading | Status::Playing);
            if since.elapsed() > MOVING && !Side::BOTH.iter().any(|s| waits(self.app.status(&self.ctx, *s))) {
                return false;
            }
            self.frame();
        }
        false
    }

    pub fn save(&self, file: &Path) -> Result<(), String> {
        let shot = self.painter.read_screen_rgba(SIZE);
        let rgba: Vec<u8> = shot.pixels.iter().flat_map(|p| p.to_array()).collect();
        image::save_buffer(file, &rgba, SIZE[0], SIZE[1], image::ColorType::Rgba8)
            .map_err(|e| format!("cannot save {}: {e}", file.display()))
    }

    fn problems(&mut self) -> Vec<String> {
        let mut out = Vec::new();
        for side in Side::BOTH {
            let words = match self.app.status(&self.ctx, side) {
                Status::Doubt(words) | Status::Broken(words) => words.replace("\n\n", " ").replace('\n', "\n      "),
                Status::Loading => "nothing showed up in time".into(),
                Status::Playing => "the steps did not end in time".into(),
                Status::Ready | Status::Absent => continue,
            };
            out.push(format!("{}: {words}", side.key()));
        }
        out
    }
}

/// Returns true when every change shows what it should.
pub fn run(review: Review, theme: Option<crate::theme::Choice>, folder: Option<&Path>) -> Result<bool, String> {
    if let Some(folder) = folder {
        std::fs::create_dir_all(folder).map_err(|e| format!("cannot make {}: {e}", folder.display()))?;
    }
    let mut stage = Stage::new(Start { review: Some(review), is_check: true, change: 0, theme })?;
    let mut all_good = true;
    for at in 0..stage.app.count() {
        stage.app.go(at);
        let settled = stage.settle();
        let title = stage.app.change().map(|c| c.title.clone()).unwrap_or_default();
        let problems = stage.problems();
        let word = if problems.is_empty() { "OK " } else { "BAD" };
        all_good &= problems.is_empty();
        println!("{word} {} {title}", at + 1);
        problems.iter().for_each(|p| println!("      {p}"));
        if !settled && problems.is_empty() {
            println!("      It still moves, so the picture is one moment of it.");
        }
        if let Some(folder) = folder {
            let file = folder.join(format!("{:02}.png", at + 1));
            stage.save(&file)?;
            println!("      {}", file.display());
        }
    }
    stage.app.end();
    Ok(all_good)
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, PointerButton, Pos2, TouchPhase};

    use super::*;

    impl Stage {
        fn click(&mut self, pos: Pos2) {
            self.click_with(PointerButton::Primary, pos);
        }

        fn click_with(&mut self, button: PointerButton, pos: Pos2) {
            let modifiers = Modifiers::NONE;
            self.frame_with(vec![Event::PointerMoved(pos)]);
            for pressed in [true, false] {
                self.frame_with(vec![Event::PointerButton { pos, button, pressed, modifiers }]);
            }
            (0..60).for_each(|_| self.frame());
        }

        fn wheel(&mut self, pos: Pos2) {
            self.frame_with(vec![Event::PointerMoved(pos)]);
            self.frame_with(vec![Event::MouseWheel {
                unit: MouseWheelUnit::Line,
                source: MouseWheelSource::Wheel,
                delta: vec2(0.0, -10.0),
                phase: TouchPhase::Move,
                modifiers: Modifiers::NONE,
            }]);
            (0..60).for_each(|_| self.frame());
        }

        /// The file that the page of a side shows.
        fn page(&self, side: Side) -> String {
            let half = &self.app.halves[side as usize];
            let Some(Ok(pages)) = &half.pages else { return String::new() };
            half.shown.and_then(|p| pages.get(p.slot)).map(|p| crate::pages::short(&p.url).into()).unwrap_or_default()
        }

        fn press(&mut self, key: Key) {
            let modifiers = Modifiers::NONE;
            for pressed in [true, false] {
                self.frame_with(vec![Event::Key { key, physical_key: None, pressed, repeat: false, modifiers }]);
            }
            (0..30).for_each(|_| self.frame());
        }
    }

    #[test]
    #[ignore = "needs a graphics card and the Chromium library"]
    fn a_page_shows_while_its_steps_run() {
        let folder = std::env::temp_dir().join(format!("twofold-steps-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (page, file) = (folder.join("page.html"), folder.join("review.json"));
        std::fs::write(&page, "<h1>Hello</h1>").unwrap();
        let url = format!("file://{}", page.display());
        let item = serde_json::json!({ "before": url, "after": url, "selector": "h1", "actions": [{ "wait": 3000 }] });
        std::fs::write(&file, serde_json::json!({ "items": [item] }).to_string()).unwrap();
        let review = Some(Review::load(&file).unwrap());
        let mut stage = Stage::new(Start { review, is_check: true, change: 0, theme: None }).unwrap();

        let since = Instant::now();
        while stage.app.status(&stage.ctx, Side::After) == Status::Loading && since.elapsed() < PATIENCE {
            stage.frame();
        }
        assert_eq!(stage.app.status(&stage.ctx, Side::After), Status::Playing);
        if let Some(shot) = std::env::var_os("TWOFOLD_SHOT") {
            stage.save(Path::new(&shot)).unwrap();
        }
        assert!(stage.settle());
        assert_eq!(stage.app.status(&stage.ctx, Side::After), Status::Ready);
        stage.app.end();
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    #[ignore = "needs a graphics card and the Chromium library"]
    fn a_review_starts_its_own_server() {
        let folder = std::env::temp_dir().join(format!("twofold-server-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("index.html"), "<h1>Hello</h1>").unwrap();
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let open = |serve: String| {
            let item = serde_json::json!({ "path": "/", "before": false, "selector": "h1" });
            let site = format!("http://127.0.0.1:{port}");
            let review = serde_json::json!({ "after": site, "serve": serve, "items": [item] });
            std::fs::write(folder.join("review.json"), review.to_string()).unwrap();
            let review = Some(Review::load(&folder.join("review.json")).unwrap());
            Stage::new(Start { review, is_check: true, change: 0, theme: None }).unwrap()
        };
        let mut stage = open("echo no such shop >&2; exit 3".into());
        stage.settle();
        assert!(stage.problems()[0].contains("no such shop"));
        stage.app.end();
        drop(stage);

        let mut stage = open(format!("sleep 2; python3 -m http.server {port} --bind 127.0.0.1"));
        assert!(stage.settle());
        assert_eq!(stage.problems(), Vec::<String>::new());
        stage.app.end();
        assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    #[ignore = "needs a graphics card and the Chromium library"]
    fn a_person_and_a_step_can_go_back() {
        let folder = std::env::temp_dir().join(format!("twofold-back-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let (list, file) = (folder.join("list.html"), folder.join("review.json"));
        std::fs::write(&list, "<a id=open href=order.html style='position:fixed;inset:0'>Order 1184</a>").unwrap();
        std::fs::write(folder.join("order.html"), "<h1>Order 1184</h1>").unwrap();
        let url = format!("file://{}", list.display());
        let steps = serde_json::json!([{ "click": "#open" }, { "waitFor": "h1" }, { "back": true }]);
        let item = serde_json::json!({ "before": url, "after": url, "selector": "#open", "actions": steps });
        let next = serde_json::json!({ "before": url, "after": url });
        std::fs::write(&file, serde_json::json!({ "items": [item, next] }).to_string()).unwrap();
        let review = Some(Review::load(&file).unwrap());
        let mut stage = Stage::new(Start { review, is_check: true, change: 0, theme: None }).unwrap();
        assert!(stage.settle());
        assert_eq!(stage.problems(), Vec::<String>::new());
        assert_eq!(Side::BOTH.map(|s| stage.page(s)), ["list.html", "list.html"]);

        let middle = stage.app.halves[Side::After as usize].shown.unwrap().rect.center();
        stage.click(middle);
        assert_eq!(Side::BOTH.map(|s| stage.page(s)), ["list.html", "order.html"]);
        // The second one has nowhere to go.
        for _ in 0..2 {
            stage.click_with(PointerButton::Extra1, middle);
            assert_eq!(stage.page(Side::After), "list.html");
        }
        stage.click_with(PointerButton::Extra2, middle);
        assert_eq!(stage.page(Side::After), "order.html");
        if let Some(shot) = std::env::var_os("TWOFOLD_SHOT") {
            stage.save(Path::new(&shot)).unwrap();
        }
        stage.press(Key::B);
        assert_eq!(stage.page(Side::After), "list.html");
        // Next to the name of the pane.
        let pane = stage.app.halves[Side::After as usize].body;
        stage.click(pane.left_top() + vec2(86.0, -16.0));
        assert_eq!(stage.page(Side::After), "order.html");

        let slots = |stage: &Stage| Side::BOTH.map(|s| stage.app.halves[s as usize].shown.unwrap().slot);
        let old = slots(&stage);
        stage.app.go(1);
        assert!(stage.settle());
        stage.app.go(0);
        assert!(stage.settle());
        assert_eq!(Side::BOTH.map(|s| stage.page(s)), ["list.html", "list.html"]);
        let new = slots(&stage);
        assert_eq!((new[0] == old[0], new[1] == old[1]), (true, false));
        stage.app.end();
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    #[ignore = "needs a graphics card and the Chromium library"]
    fn the_keys_work_after_a_click_in_a_page() {
        let review = Some(crate::demo::review().unwrap());
        let mut stage = Stage::new(Start { review, is_check: true, change: 0, theme: None }).unwrap();
        assert!(stage.settle());
        let page = stage.app.halves[Side::Before as usize].shown.unwrap().rect;

        stage.click(page.center_bottom() - vec2(0.0, 20.0));
        assert_eq!(stage.app.focus, Some(Side::Before));
        stage.press(Key::L);
        assert!(stage.app.list_open);

        stage.click(page.center_bottom() + vec2(0.0, 10.0));
        assert_eq!(stage.app.focus, None);
        stage.app.end();
    }

    #[test]
    #[ignore = "needs a graphics card and the Chromium library"]
    fn a_scroll_moves_the_same_part_of_the_other_page() {
        let folder = std::env::temp_dir().join(format!("twofold-scroll-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let page = |name: &str, banner: &str| {
            let text = format!(
                "<body style='margin:0;height:100vh;display:flex;flex-direction:column'>{banner}<div id=list style='flex:1;overflow:auto'>\
                 <h1>Orders</h1><div style='height:4000px'></div></div><script>\
                 list.scrollTo = ({{ y = 0 }}) => (list.scrollTop = y);\
                 list.onscroll = () => history.replaceState(null, '', '#' + Math.round(list.scrollTop / (list.scrollHeight - list.clientHeight) * 100));\
                 </script>"
            );
            std::fs::write(folder.join(name), text).unwrap();
            format!("file://{}", folder.join(name).display())
        };
        let before = page("before.html", "");
        let after = page("after.html", "<p>Free delivery until Friday</p>");
        let item = serde_json::json!({ "before": before, "after": after, "selector": "h1" });
        let file = folder.join("review.json");
        std::fs::write(&file, serde_json::json!({ "items": [item] }).to_string()).unwrap();
        let review = Some(Review::load(&file).unwrap());
        let mut stage = Stage::new(Start { review, is_check: true, change: 0, theme: None }).unwrap();
        assert!(stage.settle());

        let mut old = 0;
        for side in [Side::After, Side::Before] {
            stage.wheel(stage.app.halves[side as usize].shown.unwrap().rect.center());
            let at = Side::BOTH.map(|s| stage.page(s).split_once('#').map_or(0, |(_, at)| at.parse::<i32>().unwrap()));
            assert!(at[side as usize] > old && (at[0] - at[1]).abs() <= 1, "{side:?}: {at:?}");
            old = at[side as usize];
        }
        stage.app.end();
        let _ = std::fs::remove_dir_all(folder);
    }
}
