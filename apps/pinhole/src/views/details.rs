use eframe::egui::{
    self, CornerRadius, CursorIcon, Margin, RichText, ScrollArea, Sense, Stroke, Ui, UiBuilder,
};

use crate::app::App;
use crate::folder;
use crate::info::{self, Info};
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, font};

enum Act {
    Copy,
    Folder,
    CopyPath,
    Trash,
    Map(String),
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: egui::Rect) {
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::ZERO, t.surface);
    p.vline(rect.min.x + 0.5, rect.y_range(), Stroke::new(1.0, t.hl_low));
    let Some(path) = app.current().cloned() else {
        return;
    };
    let pic = app.loader.get(&path);
    let info = pic.map(|p| p.info.clone());
    let scaled = pic.is_some_and(|p| p.scaled);
    let turns = app.view.turns;
    let mut act = None;
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect));
    ScrollArea::vertical().id_salt("details").show(&mut child, |ui| {
        egui::Frame::NONE
            .inner_margin(Margin {
                left: 20,
                right: 18,
                top: 18,
                bottom: 20,
            })
            .show(ui, |ui| {
                ui.set_width(rect.width() - 38.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                ui.label(RichText::new("Details").font(font(W::Bold, 15.0)).color(t.text));
                ui.add_space(6.0);

                section(ui, t, "File");
                row(ui, t, "Name", &folder::name(&path));
                row(ui, t, "Folder", &app.folder.dir.display().to_string());
                if let Some(i) = &info {
                    row(ui, t, "Size", &info::bytes(i.bytes));
                    row(ui, t, "Type", &i.format);
                    if let Some(m) = i.modified {
                        row(ui, t, "Modified", &info::date(m));
                    }
                }

                if let Some(i) = &info {
                    section(ui, t, "Image");
                    row(ui, t, "Dimensions", &format!("{} × {} px", i.width, i.height));
                    row(ui, t, "Megapixels", &format!("{:.1} MP", i.megapixels()));
                    if i.frames > 1 {
                        row(ui, t, "Frames", &i.frames.to_string());
                    }
                    if scaled {
                        row(ui, t, "Shown at", "Reduced to fit the GPU texture limit");
                    }
                    if turns != 0 {
                        row(ui, t, "Turned", &format!("{}° clockwise, view only", turns as u32 * 90));
                    }
                    if has_photo(i) {
                        section(ui, t, "Photo");
                        let fields = [
                            ("Taken", &i.taken),
                            ("Camera", &i.camera),
                            ("Lens", &i.lens),
                            ("Exposure", &i.exposure),
                        ];
                        for (k, v) in fields {
                            if let Some(v) = v {
                                row(ui, t, k, v);
                            }
                        }
                        if let Some((lat, lon)) = i.gps {
                            row(ui, t, "Location", &format!("{lat:.5}, {lon:.5}"));
                            if link(ui, t, "Open in OpenStreetMap").clicked() {
                                act = Some(Act::Map(format!(
                                    "https://www.openstreetmap.org/?mlat={lat}&mlon={lon}#map=15/{lat}/{lon}"
                                )));
                            }
                        }
                    }
                } else {
                    ui.add_space(8.0);
                    ui.label(RichText::new("Loading…").font(font(W::Medium, 12.0)).color(t.muted));
                }

                ui.add_space(18.0);
                if parts::button(ui, t, "Copy image", Icon::Copy, false).clicked() {
                    act = Some(Act::Copy);
                }
                if parts::button(ui, t, "Show in folder", Icon::Folder, false).clicked() {
                    act = Some(Act::Folder);
                }
                if parts::button(ui, t, "Copy path", Icon::Image, false).clicked() {
                    act = Some(Act::CopyPath);
                }
                if parts::button(ui, t, "Move to trash", Icon::Trash, true).clicked() {
                    act = Some(Act::Trash);
                }
            });
    });
    match act {
        Some(Act::Copy) => app.copy(ui.ctx()),
        Some(Act::Folder) => app.show_in_folder(),
        Some(Act::CopyPath) => app.copy_path(ui.ctx()),
        Some(Act::Trash) => app.trash(),
        Some(Act::Map(url)) => app.open_url(&url),
        None => {}
    }
}

fn has_photo(i: &Info) -> bool {
    i.taken.is_some()
        || i.camera.is_some()
        || i.lens.is_some()
        || i.exposure.is_some()
        || i.gps.is_some()
}

fn section(ui: &mut Ui, t: &Theme, label: &str) {
    ui.add_space(12.0);
    ui.label(
        RichText::new(label)
            .font(font(W::SemiBold, 12.0))
            .color(t.iris),
    );
    ui.add_space(2.0);
}

fn row(ui: &mut Ui, t: &Theme, label: &str, value: &str) {
    ui.label(
        RichText::new(label)
            .font(font(W::Medium, 11.0))
            .color(t.muted),
    );
    ui.add(
        egui::Label::new(
            RichText::new(value)
                .font(font(W::Medium, 13.0))
                .color(t.text),
        )
        .wrap(),
    );
    ui.add_space(4.0);
}

fn link(ui: &mut Ui, t: &Theme, label: &str) -> egui::Response {
    ui.add(
        egui::Label::new(
            RichText::new(label)
                .font(font(W::SemiBold, 12.0))
                .color(t.readable(t.foam, t.surface)),
        )
        .sense(Sense::click()),
    )
    .on_hover_cursor(CursorIcon::PointingHand)
}
