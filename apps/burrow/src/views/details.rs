use eframe::egui::{
    self, Align, Align2, CornerRadius, Layout, Painter, Pos2, Rect, Sense, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::{bar, big_glyph, dir_label, glyph, spinner};
use crate::app::App;
use crate::date;
use crate::format;
use crate::fs::{self, Entry, Kind};
use crate::places;
use crate::preview::Preview;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const PAD: f32 = 18.0;
const FACT_H: f32 = 24.0;

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let inner = rect.shrink(PAD);
    let picked: Vec<Entry> = app.selected().into_iter().cloned().collect();
    match picked.as_slice() {
        [] if app.search.is_some() => search_tips(ui, t, inner),
        [] => folder(ui, t, app, inner),
        [e] => single(ui, t, app, inner, e),
        many => multi(ui, t, app, inner, many),
    }
}

/// Wrapped text. Returns its rect.
#[allow(clippy::too_many_arguments)]
fn para(p: &Painter, at: Pos2, s: &str, w: W, size: f32, c: egui::Color32, width: f32, max_rows: usize) -> Rect {
    let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
    job.wrap = TextWrapping { max_width: width, max_rows, break_anywhere: true, ..Default::default() };
    let g = p.layout_job(job);
    let r = Rect::from_min_size(at, g.size());
    p.galley(at, g, c);
    r
}

/// A label on the left and its value on the right. Long values are cut, the tooltip shows them whole.
fn fact(ui: &Ui, t: &Theme, inner: Rect, y: f32, label: &str, value: &str, mono: bool) -> f32 {
    let p = ui.painter();
    let mid = y + FACT_H / 2.0;
    let l = parts::text(p, pos2(inner.min.x, mid), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
    let room = inner.max.x - l.max.x - 16.0;
    let wt = if mono { W::Mono } else { W::Medium };
    let mut job = LayoutJob::single_section(value.to_string(), TextFormat { font_id: font(wt, 12.0), color: t.text, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(room);
    let g = p.layout_job(job);
    let cut = g.elided;
    let at = pos2(inner.max.x - g.size().x, mid - g.size().y / 2.0);
    let r = Rect::from_min_size(at, g.size());
    p.galley(at, g, t.text);
    if cut {
        ui.interact(r, ui.scope_id().with(("fact", label)), Sense::hover()).on_hover_text(value);
    }
    y + FACT_H
}

fn rule(p: &Painter, t: &Theme, inner: Rect, y: f32) -> f32 {
    p.hline(inner.x_range(), y + 8.0, egui::Stroke::new(1.0, t.hl_med.gamma_multiply(0.7)));
    y + 16.0
}

fn actions(ui: &mut Ui, inner: Rect, add: impl FnOnce(&mut Ui)) {
    let r = Rect::from_min_max(pos2(inner.min.x, inner.max.y - 32.0), inner.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(r).layout(Layout::right_to_left(Align::Center)));
    child.spacing_mut().item_spacing.x = 8.0;
    add(&mut child);
}

fn single(ui: &mut Ui, t: &Theme, app: &mut App, inner: Rect, e: &Entry) {
    let p = ui.painter().clone();
    let text_preview = matches!(app.preview.current, Some(Preview::Text { .. }));
    let box_h = if text_preview { (inner.height() * 0.42).min(320.0) } else { (inner.width() * 0.72).min(250.0) };
    let pbox = Rect::from_min_size(inner.min, vec2(inner.width(), box_h));
    p.rect_filled(pbox, CornerRadius::same(8), t.overlay);
    let mut image_size = None;
    match &app.preview.current {
        Some(Preview::Image { tex, w, h }) => {
            image_size = Some((*w, *h));
            let room = pbox.shrink(10.0);
            // Small images may grow to twice their size, more looks blurry.
            let k = (room.width() / *w as f32).min(room.height() / *h as f32).min(2.0);
            let size = vec2(*w as f32 * k, *h as f32 * k);
            let r = Rect::from_center_size(room.center(), size);
            p.image(tex.id(), r, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), egui::Color32::WHITE);
        }
        Some(Preview::Text { lines, more, hit }) => {
            let clip = pbox.shrink(10.0);
            let tp = p.with_clip_rect(clip);
            let mut y = clip.min.y;
            for (i, l) in lines.iter().enumerate() {
                if y > clip.max.y {
                    break;
                }
                let on = *hit == Some(i);
                if on {
                    tp.rect_filled(Rect::from_min_size(pos2(clip.min.x - 4.0, y - 1.0), vec2(clip.width() + 8.0, 15.0)), CornerRadius::same(3), Theme::tint(t.gold, 0.14));
                }
                tp.text(pos2(clip.min.x, y), Align2::LEFT_TOP, l, font(W::Mono, 11.0), if on { t.text } else { t.subtle });
                y += 15.0;
            }
            if *more && y > clip.max.y {
                let fade = Rect::from_min_max(pos2(pbox.min.x, pbox.max.y - 26.0), pbox.max);
                p.rect_filled(fade, CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 }, t.overlay.gamma_multiply(0.85));
            }
        }
        Some(Preview::Loading) => spinner(&p, ui.input(|i| i.time), pbox.center(), 9.0, t.iris),
        _ => big_glyph(&p, t, Rect::from_center_size(pbox.center(), vec2(96.0, 96.0)), Some(e)),
    }

    let mut y = pbox.max.y + 16.0;
    let name_c = if e.broken { t.love } else { t.text };
    let nr = para(&p, pos2(inner.min.x, y), e.base(), W::Bold, 16.0, name_c, inner.width(), 3);
    y = nr.max.y + 4.0;
    let kind = if e.broken { "Broken link".to_string() } else { e.kind.describe(e.base()) };
    let kr = parts::text(&p, pos2(inner.min.x, y), Align2::LEFT_TOP, &kind, W::Medium, 12.0, t.muted);
    y = rule(&p, t, inner, kr.max.y + 2.0);

    if e.dir {
        let items = e.items.map_or("Unknown".into(), |n| format::count(n, "item", "items"));
        // Search does not count what each found folder holds.
        if app.search.is_none() {
            y = fact(ui, t, inner, y, "Contains", &items, false);
        }
    } else {
        y = fact(ui, t, inner, y, "Size", &format!("{} ({} bytes)", format::size(e.size), group(e.size)), false);
    }
    if let Some((w, h)) = image_size {
        y = fact(ui, t, inner, y, "Dimensions", &format!("{w} \u{00d7} {h} px"), false);
    }
    y = fact(ui, t, inner, y, "Modified", &date::long(e.modified), false);
    y = fact(ui, t, inner, y, "Permissions", &fs::perms(e.mode), true);
    y = fact(ui, t, inner, y, "Owner", &fs::owner(e.uid), false);
    if e.link {
        let to = std::fs::read_link(&e.path).map(|p| p.display().to_string()).unwrap_or_default();
        y = fact(ui, t, inner, y, "Links to", &to, true);
    }
    if app.in_trash() {
        let from = app.trash.origin(&e.name).map(|p| fs::tilde(&p, &app.home)).unwrap_or_else(|| "Unknown".into());
        fact(ui, t, inner, y, "From", &from, true);
    } else {
        let at = e.path.parent().map(|p| fs::tilde(p, &app.home)).unwrap_or_default();
        fact(ui, t, inner, y, "Location", &at, true);
    }

    // The bar below has the picker's buttons.
    if app.picking() {
        return;
    }
    let ctx = ui.ctx().clone();
    let entry = e.clone();
    actions(ui, inner, |ui| {
        if app.in_trash() {
            if parts::button(ui, t, "Restore", Btn::Primary, Some(Icon::Undo), None).clicked() {
                app.restore_selected(&ctx);
            }
            if parts::button(ui, t, "Delete", Btn::Ghost, Some(Icon::Trash), Some("Del")).clicked() {
                app.ask_delete();
            }
            return;
        }
        if parts::button(ui, t, "Open", Btn::Primary, Some(if entry.dir { Icon::Folder } else { Icon::Link }), Some("Enter")).clicked() {
            app.open_path(&ctx, &entry);
        }
        if app.search.is_some() {
            if parts::button(ui, t, "Show in folder", Btn::Secondary, Some(Icon::Folder), None).on_hover_text(parts::key_hint("Ctrl Enter")).clicked() {
                app.show_in_folder(&ctx);
            }
            return;
        }
        if parts::button(ui, t, "Copy path", Btn::Secondary, Some(Icon::Copy), None).clicked() {
            app.copy_path(&ctx);
        }
    });
}

fn multi(ui: &mut Ui, t: &Theme, app: &mut App, inner: Rect, many: &[Entry]) {
    let p = ui.painter().clone();
    let folders = many.iter().filter(|e| e.dir).count();
    let files = many.len() - folders;
    let bytes: u64 = many.iter().filter(|e| !e.dir).map(|e| e.size).sum();
    let r = parts::text(&p, inner.min, Align2::LEFT_TOP, &format!("{} selected", format::count(many.len(), "item", "items")), W::Bold, 16.0, t.text);
    let mut parts_ = Vec::new();
    if folders > 0 {
        parts_.push(format::count(folders, "folder", "folders"));
    }
    if files > 0 {
        parts_.push(format!("{} with {}", format::count(files, "file", "files"), format::size(bytes)));
    }
    let s = parts::text(&p, pos2(inner.min.x, r.max.y + 4.0), Align2::LEFT_TOP, &parts_.join(", "), W::Medium, 12.0, t.muted);
    let mut y = rule(&p, t, inner, s.max.y + 2.0);
    let room = ((inner.max.y - 48.0 - y) / 26.0).floor().max(1.0) as usize;
    let shown = if many.len() > room { room - 1 } else { many.len() };
    for e in &many[..shown] {
        let mid = y + 13.0;
        glyph(&p, t, pos2(inner.min.x + 8.0, mid), e, 15.0, t.surface);
        let clip = Rect::from_min_max(pos2(inner.min.x + 24.0, y), pos2(inner.max.x, y + 26.0));
        parts::text(&p.with_clip_rect(clip), pos2(clip.min.x, mid), Align2::LEFT_CENTER, e.base(), W::Medium, 13.0, t.text);
        y += 26.0;
    }
    if shown < many.len() {
        parts::text(&p, pos2(inner.min.x + 24.0, y + 13.0), Align2::LEFT_CENTER, &format!("and {} more", many.len() - shown), W::Medium, 12.0, t.muted);
    }
    if app.picking() {
        return;
    }
    let ctx = ui.ctx().clone();
    let in_trash = app.in_trash();
    actions(ui, inner, |ui| {
        if in_trash {
            if parts::button(ui, t, "Restore all", Btn::Primary, Some(Icon::Undo), None).clicked() {
                app.restore_selected(&ctx);
            }
            return;
        }
        if parts::button(ui, t, "Trash", Btn::Ghost, Some(Icon::Trash), Some("Del")).clicked() {
            app.trash_selected(&ctx);
        }
        if parts::button(ui, t, "Copy", Btn::Secondary, Some(Icon::Copy), Some(&parts::key_hint("Ctrl C"))).clicked() {
            app.copy(&ctx, false);
        }
    });
}

/// The open folder, when nothing is selected: what it holds, the drive it is on and the main keys.
fn folder(ui: &mut Ui, t: &Theme, app: &mut App, inner: Rect) {
    let p = ui.painter().clone();
    let gr = Rect::from_min_size(inner.min, vec2(56.0, 56.0));
    big_glyph(&p, t, gr, None);
    let name = dir_label(app);
    let nr = parts::text(&p, pos2(gr.max.x + 14.0, gr.center().y - 9.0), Align2::LEFT_CENTER, &name, W::Bold, 16.0, t.text);
    let path = fs::tilde(&app.dir, &app.home);
    let clip = Rect::from_min_max(pos2(nr.min.x, gr.min.y), pos2(inner.max.x, gr.max.y));
    parts::text(&p.with_clip_rect(clip), pos2(nr.min.x, gr.center().y + 11.0), Align2::LEFT_CENTER, &path, W::Mono, 11.0, t.muted);
    let mut y = rule(&p, t, inner, gr.max.y + 6.0);

    let entries = &app.listing.entries;
    let folders = entries.iter().filter(|e| e.dir && !e.hidden()).count();
    let files: Vec<&Entry> = entries.iter().filter(|e| !e.dir && !e.hidden()).collect();
    let hidden = entries.iter().filter(|e| e.hidden()).count();
    let bytes: u64 = files.iter().map(|e| e.size).sum();
    y = fact(ui, t, inner, y, "Folders", &folders.to_string(), false);
    y = fact(ui, t, inner, y, "Files", &format!("{} ({})", files.len(), format::size(bytes)), false);
    let hidden_s = if hidden == 0 { "None".to_string() } else if app.settings.hidden { format!("{hidden}, shown") } else { format!("{hidden}, Ctrl+H shows them") };
    y = fact(ui, t, inner, y, "Hidden", &hidden_s, false);
    let images = files.iter().filter(|e| e.kind == Kind::Image).count();
    if images > 0 {
        y = fact(ui, t, inner, y, "Images", &images.to_string(), false);
    }
    if let Some(d) = places::drive_for(&app.places.drives, &app.dir).cloned() {
        y = rule(&p, t, inner, y);
        let mid = y + 10.0;
        parts::icon(&p, pos2(inner.min.x + 7.0, mid), Icon::Drive, 14.0, t.subtle);
        parts::text(&p, pos2(inner.min.x + 22.0, mid), Align2::LEFT_CENTER, &d.label, W::SemiBold, 13.0, t.text);
        parts::text(&p, pos2(inner.max.x, mid), Align2::RIGHT_CENTER, &format!("{} free of {}", format::size(d.free), format::size(d.total)), W::Medium, 12.0, t.muted);
        bar(&p, t, Rect::from_min_max(pos2(inner.min.x, y + 26.0), pos2(inner.max.x, y + 31.0)), d.used_frac());
        y += 40.0;
    }
    y = rule(&p, t, inner, y);
    let picking = app.picking();
    let keys: [(&str, &str); 9] = [
        ("Enter", "Open"),
        ("Backspace", "Up one folder"),
        ("F2", "Rename"),
        ("Del", "Move to trash"),
        ("Ctrl C", "Copy, Ctrl V pastes"),
        ("Ctrl Shift N", "New folder"),
        ("Ctrl F", "Search everything"),
        ("/", "Filter"),
        ("Ctrl L", "Type a path"),
    ];
    for (k, what) in keys {
        if picking && matches!(k, "Del" | "Ctrl C") {
            continue;
        }
        if y + 24.0 > inner.max.y {
            break;
        }
        let mid = y + 12.0;
        let k = parts::key_hint(k);
        parts::kbd(&p, t, pos2(inner.min.x, mid), &k);
        parts::text(&p, pos2(inner.min.x + 104.0, mid), Align2::LEFT_CENTER, what, W::Medium, 12.0, t.subtle);
        y += 24.0;
    }
}

/// The keys of the search, when no result is selected.
fn search_tips(ui: &Ui, t: &Theme, inner: Rect) {
    let p = ui.painter().clone();
    let r = parts::text(&p, inner.min, Align2::LEFT_TOP, "Search", W::Bold, 16.0, t.text);
    let at = pos2(inner.min.x, r.max.y + 6.0);
    let about = p.layout(
        "Names that start with your words come first. Hidden folders and folders that tools fill, like node_modules, come last. Text inside also reads the files."
            .into(),
        font(W::Medium, 12.0),
        t.subtle,
        inner.width(),
    );
    let bottom = at.y + about.size().y;
    p.galley(at, about, t.subtle);
    let mut y = rule(&p, t, inner, bottom + 2.0);
    for (k, what) in [
        ("Enter", "Open"),
        ("Ctrl Enter", "Show in its folder"),
        ("Tab", "Everywhere, Home, This folder"),
        ("Ctrl Shift F", "Search inside files too"),
        ("Ctrl Shift C", "Copy the path"),
        ("Esc", "Close the search"),
    ] {
        let mid = y + 12.0;
        let k = parts::key_hint(k);
        parts::kbd(&p, t, pos2(inner.min.x, mid), &k);
        parts::text(&p, pos2(inner.min.x + 104.0, mid), Align2::LEFT_CENTER, what, W::Medium, 12.0, t.subtle);
        y += 24.0;
    }
}

/// `1310000000` as `1 310 000 000`, so long byte counts read at a glance.
pub fn group(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{202f}');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn groups_digits() {
        assert_eq!(super::group(1_310_000_000), "1\u{202f}310\u{202f}000\u{202f}000");
        assert_eq!(super::group(512), "512");
    }
}
