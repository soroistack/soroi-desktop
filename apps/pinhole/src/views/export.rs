//! The optimize dialog: type, quality and size for one image, the folder or images from Burrow.

use std::path::PathBuf;
use std::time::Duration;

use eframe::egui::{
    self, Align, Align2, CornerRadius, CursorIcon, Frame, Id, Layout, Margin, Response, RichText,
    Sense, Ui, pos2, vec2,
};

use crate::app::App;
use crate::export::{self, Format, Job, Recipe, SIZES};
use crate::folder;
use crate::info;
use crate::theme::{Theme, W, font, motion};

const WIDTH: f32 = 440.0;

enum Act {
    Close,
    Save,
    Stop,
    ShowFolder(PathBuf),
}

pub fn show(app: &mut App, ctx: &egui::Context, t: &Theme) {
    let Some(d) = &mut app.export else { return };
    let files = files(&app.folder.images, app.index, d);
    let Some(first) = files.first().cloned() else {
        app.export = None;
        return;
    };
    if let Some(job) = &mut d.job {
        job.poll();
        if !job.finished {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
    }
    let mut r = app.settings.export;
    let mut act = None;
    let from_args = d.files.is_some();
    let folder_count = app.folder.images.len();
    let modal = egui::Modal::new(Id::unique("pinhole-export"))
        .backdrop_color(t.shade(110))
        .frame(
            Frame::NONE
                .fill(t.surface)
                .corner_radius(12)
                .inner_margin(Margin::same(20))
                .shadow(t.shadow()),
        )
        .show(ctx, |ui| {
            ui.set_width(WIDTH);
            ui.spacing_mut().item_spacing.y = 6.0;
            label(ui, "Optimize or convert", W::SemiBold, 16.0, t.text);
            let what = if files.len() == 1 {
                folder::name(&first)
            } else {
                format!("{} images", files.len())
            };
            label(ui, &what, W::Medium, 12.0, t.muted);

            if let Some(job) = &d.job {
                progress(ui, t, job, &mut act);
                return;
            }
            if !from_args && folder_count > 1 {
                ui.add_space(4.0);
                let all = format!("All {folder_count} in this folder");
                let opts = [(false, "This image"), (true, all.as_str())];
                segmented(ui, t, "scope", &opts, &mut d.all);
            }

            ui.add_space(8.0);
            label(ui, "Type", W::Medium, 12.0, t.subtle);
            let opts: Vec<(Format, &str)> = Format::ALL.iter().map(|f| (*f, f.label())).collect();
            segmented(ui, t, "format", &opts, &mut r.format);

            let lossy = files.iter().any(|f| r.format.resolve(f).has_quality());
            if lossy {
                ui.add_space(8.0);
                let (row, _) = ui.allocate_exact_size(vec2(WIDTH, 18.0), Sense::hover());
                let p = ui.painter();
                p.text(
                    row.left_center(),
                    Align2::LEFT_CENTER,
                    "Quality",
                    font(W::Medium, 12.0),
                    t.subtle,
                );
                let q = r.quality.to_string();
                p.text(
                    row.right_center(),
                    Align2::RIGHT_CENTER,
                    q,
                    font(W::MonoMedium, 12.0),
                    t.text,
                );
                ui.spacing_mut().slider_width = WIDTH;
                ui.add(egui::Slider::new(&mut r.quality, 10..=100).show_value(false));
                let hint = if r.format.resolve(&first) == Format::Webp && r.quality == 100 {
                    "100 is lossless for WebP."
                } else {
                    "Around 80 looks like the original for most photos."
                };
                label(ui, hint, W::Regular, 12.0, t.muted);
            }

            ui.add_space(8.0);
            label(ui, "Longest side", W::Medium, 12.0, t.subtle);
            let names: Vec<String> = SIZES
                .iter()
                .map(|s| {
                    if *s == 0 {
                        "Original".into()
                    } else {
                        format!("{s} px")
                    }
                })
                .collect();
            let opts: Vec<(u32, &str)> = SIZES
                .iter()
                .copied()
                .zip(names.iter().map(String::as_str))
                .collect();
            segmented(ui, t, "size", &opts, &mut r.max_side);

            ui.add_space(10.0);
            estimate(ui, t, d, &first, r, files.len() > 1);
            ui.add_space(2.0);
            let place = if files.len() == 1 {
                let out = export::target(
                    &first,
                    r.format.resolve(&first),
                    &export::out_dir(&first, false),
                );
                format!("Saves {} next to the original.", folder::name(&out))
            } else {
                "Saves the new files in an Optimized folder next to the images.".into()
            };
            label(ui, &place, W::Regular, 12.0, t.subtle);
            label(
                ui,
                "Camera data and location are removed. The originals stay.",
                W::Regular,
                12.0,
                t.muted,
            );

            ui.add_space(10.0);
            ui.allocate_ui_with_layout(
                vec2(WIDTH, 32.0),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let save = if files.len() == 1 {
                        "Save".to_string()
                    } else {
                        format!("Save {}", files.len())
                    };
                    if button(ui, t, &save, true).clicked() {
                        act = Some(Act::Save);
                    }
                    if button(ui, t, "Cancel", false).clicked() {
                        act = Some(Act::Close);
                    }
                },
            );
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter)) {
                act = Some(Act::Save);
            }
        });
    let running = d.job.as_ref().is_some_and(|j| !j.finished);
    if modal.should_close() && !running {
        act = Some(Act::Close);
    }
    match act {
        Some(Act::Close) => app.export = None,
        Some(Act::Stop) => {
            if let Some(job) = &mut d.job {
                job.stop();
            }
        }
        Some(Act::Save) => d.job = Some(Job::start(ctx, files, r)),
        Some(Act::ShowFolder(dir)) => {
            app.open_folder(&dir);
            app.export = None;
        }
        None => {}
    }
    if r != app.settings.export {
        app.settings.export = r;
        app.save();
    }
    one_done(app);
}

/// The images the dialog works on.
fn files(images: &[PathBuf], index: usize, d: &export::Dialog) -> Vec<PathBuf> {
    match (&d.files, d.all) {
        (Some(f), _) => f.clone(),
        (None, true) => images.to_vec(),
        (None, false) => images.get(index).cloned().into_iter().collect(),
    }
}

/// One saved image closes the dialog and shows the new file.
fn one_done(app: &mut App) {
    let Some(job) = app.export.as_ref().and_then(|d| d.job.as_ref()) else {
        return;
    };
    if !job.finished || job.total != 1 {
        return;
    }
    let msg = match (job.saved.first(), job.failed.first()) {
        (Some(s), _) => Ok((
            s.path.clone(),
            format!(
                "Saved {}: {} \u{2192} {}",
                folder::name(&s.path),
                info::bytes(s.before),
                info::bytes(s.after)
            ),
        )),
        (None, Some((_, e))) => Err(format!("Cannot save: {e}")),
        (None, None) => Err("Stopped".into()),
    };
    app.export = None;
    match msg {
        Ok((path, text)) => {
            app.open(&path);
            app.say(&text, false);
        }
        Err(e) => app.say(&e, true),
    }
}

fn estimate(
    ui: &mut Ui,
    t: &Theme,
    d: &mut export::Dialog,
    first: &std::path::Path,
    r: Recipe,
    many: bool,
) {
    let prefix = if many { "First image: " } else { "" };
    let (text, color) = match d.estimate.get(ui.ctx(), first, r) {
        None if many => (
            "First image: working out the new size\u{2026}".into(),
            t.muted,
        ),
        None => ("Working out the new size\u{2026}".into(), t.muted),
        Some(Err(e)) => (format!("{prefix}{e}"), t.readable(t.love, t.surface)),
        Some(Ok((before, after))) => {
            let c = if after < before {
                t.readable(t.pine, t.surface)
            } else {
                t.readable(t.gold, t.surface)
            };
            (
                format!(
                    "{prefix}{} \u{2192} {}  {}",
                    info::bytes(*before),
                    info::bytes(*after),
                    export::change(*before, *after)
                ),
                c,
            )
        }
    };
    label(ui, &text, W::SemiBold, 13.0, color);
}

fn progress(ui: &mut Ui, t: &Theme, job: &Job, act: &mut Option<Act>) {
    ui.add_space(10.0);
    let done = job.done();
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 6.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(3), t.hl_low);
    let k = if job.total == 0 {
        1.0
    } else {
        done as f32 / job.total as f32
    };
    let fill = egui::Rect::from_min_size(rect.min, vec2(rect.width() * k, rect.height()));
    p.rect_filled(fill, CornerRadius::same(3), t.iris);
    ui.add_space(4.0);
    let saved = job.saved.len();
    let head = if !job.finished {
        format!(
            "Saving {} of {}\u{2026}",
            (done + 1).min(job.total),
            job.total
        )
    } else if job.stopped {
        format!("Stopped. Saved {saved} of {}.", job.total)
    } else {
        format!("Saved {saved} of {} images.", job.total)
    };
    label(ui, &head, W::SemiBold, 13.0, t.text);
    if saved > 0 {
        let (b, a) = (job.before(), job.after());
        let sizes = format!(
            "{} \u{2192} {}  {}",
            info::bytes(b),
            info::bytes(a),
            export::change(b, a)
        );
        let c = if a < b {
            t.readable(t.pine, t.surface)
        } else {
            t.readable(t.gold, t.surface)
        };
        label(ui, &sizes, W::SemiBold, 13.0, c);
    }
    if let Some((src, e)) = job.failed.first() {
        let more = match job.failed.len() {
            1 => String::new(),
            n => format!(" And {} more.", n - 1),
        };
        let text = format!("{}: {e}.{more}", folder::name(src));
        label(ui, &text, W::Medium, 12.0, t.readable(t.love, t.surface));
    }
    ui.add_space(10.0);
    ui.allocate_ui_with_layout(
        vec2(WIDTH, 32.0),
        Layout::right_to_left(Align::Center),
        |ui| {
            if !job.finished {
                if button(ui, t, "Stop", false).clicked() {
                    *act = Some(Act::Stop);
                }
                return;
            }
            if button(ui, t, "Done", true).clicked() {
                *act = Some(Act::Close);
            }
            let dir = job
                .saved
                .first()
                .and_then(|s| s.path.parent())
                .map(|p| p.to_path_buf());
            if let Some(dir) = dir
                && button(ui, t, "Show folder", false).clicked()
            {
                *act = Some(Act::ShowFolder(dir));
            }
        },
    );
}

fn label(ui: &mut Ui, text: &str, w: W, size: f32, color: egui::Color32) {
    ui.label(RichText::new(text).font(font(w, size)).color(color));
}

/// A row of equal choices. The chosen one has a brighter fill.
fn segmented<T: PartialEq + Copy>(
    ui: &mut Ui,
    t: &Theme,
    id: &str,
    opts: &[(T, &str)],
    value: &mut T,
) {
    let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 34.0), Sense::hover());
    ui.painter()
        .rect_filled(rect, CornerRadius::same(8), t.base);
    let w = (rect.width() - 6.0) / opts.len() as f32;
    for (i, (v, name)) in opts.iter().enumerate() {
        let r = egui::Rect::from_min_size(
            pos2(rect.min.x + 3.0 + w * i as f32, rect.min.y + 3.0),
            vec2(w, 28.0),
        );
        let resp = ui
            .interact(r, Id::unique(("pinhole-seg", id, i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let on = *value == *v;
        let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
        let fill = if on {
            Theme::tint(t.iris, 0.2)
        } else {
            t.hl_low.gamma_multiply(hover)
        };
        let p = ui.painter();
        p.rect_filled(r, CornerRadius::same(6), fill);
        let c = if on {
            t.readable(t.iris, t.base)
        } else {
            t.subtle
        };
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            *name,
            font(W::SemiBold, 12.0),
            c,
        );
        if resp.clicked() {
            *value = *v;
        }
    }
}

fn button(ui: &mut Ui, t: &Theme, label: &str, primary: bool) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font(W::SemiBold, 13.0), t.text);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x + 28.0, 32.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    let (fill, color) = if primary {
        (
            t.iris.gamma_multiply(0.9 + 0.1 * hover),
            t.on_accent(t.iris),
        )
    } else {
        (t.hl_med.gamma_multiply(0.3 + 0.5 * hover), t.text)
    };
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::same(8), fill);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        font(W::SemiBold, 13.0),
        color,
    );
    resp
}
