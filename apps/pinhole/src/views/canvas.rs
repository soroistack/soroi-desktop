use std::time::Duration;

use eframe::egui::{
    Align2, CursorIcon, Id, Rect, Response, Sense, Ui, UiBuilder, Vec2, pos2, vec2,
};

use crate::app::App;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};
use crate::view::{self, Frame};

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let resp = ui.interact(rect, Id::unique("canvas"), Sense::click_and_drag());
    let p = ui.painter_at(rect);
    let Some(path) = app.current().cloned() else {
        app.frame = None;
        empty(ui, t, app, rect);
        return;
    };
    let area = rect.shrink(if app.fullscreen { 0.0 } else { 16.0 });
    let ppp = ui.ctx().pixels_per_point();

    if let Some(pic) = app.loader.get(&path) {
        let f = Frame {
            area,
            image: vec2(pic.info.width as f32, pic.info.height as f32),
            ppp,
        };
        app.frame = Some(f);
        input(ui, app, &resp, &f);
        let pic = app.loader.get(&path).expect("checked above");
        let (frame, next) = pic.frame_at(app.shown_at.elapsed());
        view::paint(&p, frame.tex.id(), app.view.rect(&f), app.view.turns);
        if let Some(next) = next {
            ui.ctx().request_repaint_after(next);
        }
        let pannable = app.view.can_pan(&f);
        if resp.dragged() && pannable {
            ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
        } else if resp.hovered() && pannable {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    } else if let Some(err) = app.loader.error(&path).map(str::to_string) {
        app.frame = None;
        parts::icon(
            &p,
            rect.center() - vec2(0.0, 30.0),
            Icon::Image,
            36.0,
            t.muted,
        );
        parts::text(
            &p,
            rect.center() + vec2(0.0, 6.0),
            Align2::CENTER_CENTER,
            "Cannot open this image",
            W::SemiBold,
            15.0,
            t.text,
        );
        let err = parts::fit(&p, &err, W::Medium, 12.0, rect.width() - 48.0);
        parts::text(
            &p,
            rect.center() + vec2(0.0, 28.0),
            Align2::CENTER_CENTER,
            &err,
            W::Medium,
            12.0,
            t.muted,
        );
    } else {
        app.frame = None;
        // The small copy stands in while the full image loads.
        if let Some(thumb) = app.thumbs.get(&path) {
            let mut size = thumb.size_vec2();
            if app.view.turns % 2 == 1 {
                size = vec2(size.y, size.x);
            }
            let k = (area.width() / size.x).min(area.height() / size.y);
            let r = Rect::from_center_size(area.center(), size * k);
            view::paint(&p, thumb.id(), r, app.view.turns);
        }
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }

    arrows(ui, t, app, rect, resp.hovered() || resp.contains_pointer());
    menu(t, app, &resp);
}

fn input(ui: &Ui, app: &mut App, resp: &eframe::egui::Response, f: &Frame) {
    let pointer = resp.hover_pos().unwrap_or(f.area.center());
    if resp.hovered() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta()));
        if pinch != 1.0 {
            app.view.zoom_by(f, pinch, pointer);
        } else if scroll.y != 0.0 {
            app.view.zoom_by(f, (scroll.y / 240.0).exp2(), pointer);
        }
        if scroll.x != 0.0 {
            app.view.drag(f, vec2(scroll.x, 0.0));
        }
    }
    if resp.dragged() {
        app.view.drag(f, resp.drag_delta());
    }
    if resp.double_clicked() {
        let fit = app.view.fit(f);
        if app.view.zoom.is_some() {
            app.view.reset();
        } else {
            let target = if fit < 1.0 { 1.0 } else { 2.0 };
            app.view.set_zoom(f, target, pointer);
        }
    }
}

/// Previous and next buttons on the sides. They show while the pointer is over the image.
fn arrows(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect, hovered: bool) {
    if app.folder.images.len() < 2 {
        return;
    }
    let still = app.moved_at.elapsed() > Duration::from_secs(2);
    let want = hovered && !(app.fullscreen && still);
    let show = motion::toggle(ui.ctx(), Id::unique("arrows"), want);
    if app.fullscreen && hovered {
        if still {
            ui.ctx().set_cursor_icon(CursorIcon::None);
        } else {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
        }
    }
    if show <= 0.01 {
        return;
    }
    let y = rect.center().y;
    let left = pos2(rect.min.x + 36.0, y);
    let right = pos2(rect.max.x - 36.0, y);
    if parts::float_button(ui, t, Id::unique("prev"), left, Icon::Prev, show).clicked() {
        app.step(-1);
    }
    if parts::float_button(ui, t, Id::unique("next"), right, Icon::Next, show).clicked() {
        app.step(1);
    }
}

fn empty(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    let p = ui.painter_at(rect);
    let c = rect.center() - vec2(0.0, 40.0);
    parts::brand(
        &p,
        t,
        Rect::from_center_size(c - vec2(0.0, 30.0), Vec2::splat(56.0)),
    );
    parts::text(
        &p,
        c + vec2(0.0, 24.0),
        Align2::CENTER_CENTER,
        "No images in this folder",
        W::SemiBold,
        16.0,
        t.text,
    );
    let dir = app.folder.dir.display().to_string();
    let dir = parts::fit(&p, &dir, W::Medium, 12.0, rect.width() - 48.0);
    parts::text(
        &p,
        c + vec2(0.0, 46.0),
        Align2::CENTER_CENTER,
        &dir,
        W::Medium,
        12.0,
        t.muted,
    );
    parts::text(
        &p,
        c + vec2(0.0, 66.0),
        Align2::CENTER_CENTER,
        "Drop an image or a folder on this window.",
        W::Medium,
        12.0,
        t.muted,
    );
    let Some(pictures) = dirs::picture_dir().filter(|d| d.is_dir() && *d != app.folder.dir) else {
        return;
    };
    let btn = Rect::from_center_size(c + vec2(0.0, 104.0), vec2(160.0, 30.0));
    let mut child = ui.new_child(UiBuilder::new().max_rect(btn));
    child.vertical_centered(|ui| {
        if parts::button(ui, t, "Open Pictures", Icon::Folder, false).clicked() {
            app.open(&pictures);
        }
    });
}

enum Act {
    Copy,
    CopyPath,
    Turn(bool),
    Folder,
    Export,
    Trash,
}

/// Right-click menu on the image.
fn menu(t: &Theme, app: &mut App, resp: &Response) {
    let mut act = None;
    resp.context_menu(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let mut item = |ui: &mut Ui, ic, label: &str, hint: &str, danger, a| {
            if parts::menu_item(ui, t, ic, label, hint, danger).clicked() {
                act = Some(a);
                ui.close();
            }
        };
        item(ui, Icon::Copy, "Copy image", "Ctrl C", false, Act::Copy);
        item(ui, Icon::Image, "Copy path", "", false, Act::CopyPath);
        parts::menu_separator(ui, t);
        item(ui, Icon::Rotate, "Turn right", "R", false, Act::Turn(true));
        item(
            ui,
            Icon::RotateLeft,
            "Turn left",
            "Shift R",
            false,
            Act::Turn(false),
        );
        item(ui, Icon::Folder, "Show in folder", "", false, Act::Folder);
        item(ui, Icon::Export, "Optimize or convert", "E", false, Act::Export);
        parts::menu_separator(ui, t);
        item(ui, Icon::Trash, "Move to trash", "Del", true, Act::Trash);
    });
    match act {
        Some(Act::Copy) => app.copy(&resp.ctx),
        Some(Act::CopyPath) => app.copy_path(&resp.ctx),
        Some(Act::Turn(right)) => app.view.turn(right),
        Some(Act::Folder) => app.show_in_folder(),
        Some(Act::Export) => app.open_export(),
        Some(Act::Trash) => app.trash(),
        None => {}
    }
}
