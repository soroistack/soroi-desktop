use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Layout, Rect, ScrollArea, Sense, Stroke, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::{kind_icon, status_look};
use crate::app::App;
use crate::hw::{Action, Device, Row, RowKind, Section, Status, Tone};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const LABEL_W: f32 = 132.0;
const ROW_H: f32 = 30.0;
const GAP: f32 = 28.0;

/// What a click in the pane asks for. The pane collects these and runs them after drawing.
enum Act {
    Copy(String),
    Select(String),
    Run(Action),
    CopyAll,
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let Some(d) = app.selected_device().cloned() else {
        let msg = if app.snap.is_some() { "Select a device" } else { "" };
        parts::text(ui.painter(), rect.center(), Align2::CENTER_CENTER, msg, W::Medium, 13.0, t.muted);
        return;
    };
    let mut acts = Vec::new();
    let busy = app.busy_for(&d).map(str::to_string);
    let inner = rect.shrink2(vec2(22.0, 18.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        header(ui, t, &d, busy.as_deref(), &mut acts);
        ui.add_space(12.0);
        ScrollArea::vertical().id_salt(("detail", &d.key)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            sections(ui, t, &d.sections, &mut acts);
            ui.add_space(12.0);
        });
    });

    for a in acts {
        match a {
            Act::Copy(s) => app.copied(ui.ctx(), &s),
            Act::CopyAll => {
                ui.ctx().copy_text(d.details_text());
                app.toast_ok("Copied the details", &d.title);
            }
            Act::Select(k) => app.select(&k),
            Act::Run(action) => app.act(ui.ctx(), action),
        }
    }
}

fn header(ui: &mut Ui, t: &Theme, d: &Device, busy: Option<&str>, acts: &mut Vec<Act>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let p = ui.painter().clone();
    let (dot_c, _) = status_look(t, &d.status);
    let tile = Rect::from_min_size(pos2(row.min.x, row.center().y - 24.0), vec2(48.0, 48.0));
    let accent = if d.status == Status::Ok { t.foam } else { dot_c };
    p.rect_filled(tile, CornerRadius::same(12), Theme::tint(accent, 0.14));
    parts::icon(&p, tile.center(), kind_icon(d.kind), 24.0, accent);

    // The buttons draw first, so the name and status get the room that is left.
    let x = tile.max.x + 14.0;
    let narrow = row.width() < 560.0;
    let area = Rect::from_min_max(pos2(x, row.min.y), row.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    child.spacing_mut().item_spacing.x = 8.0;
    if let Some((label, action)) = &d.primary {
        let ic = match action {
            Action::Eject { .. } => Icon::Eject,
            Action::Bluetooth { connect: true, .. } => Icon::Power,
            Action::Bluetooth { connect: false, .. } => Icon::X,
            _ => Icon::Check,
        };
        let kind = if matches!(action, Action::Bluetooth { connect: false, .. }) { Btn::Secondary } else { Btn::Primary };
        child.add_enabled_ui(busy.is_none(), |ui| {
            if parts::button(ui, t, label, kind, Some(ic), Some("Enter")).clicked() {
                acts.push(Act::Run(action.clone()));
            }
        });
    }
    if let Some(r) = &d.radio {
        let on = !r.soft && !r.hard;
        let name = if d.kind == crate::hw::Kind::Bluetooth { "Bluetooth" } else { "Wi-Fi" };
        let tip = if r.hard { "A hardware switch or the airplane key blocks the radio" } else { "Turn the radio on or off" };
        let sw = parts::switch(&mut child, t, on, !r.hard && busy.is_none()).on_hover_text(tip);
        if sw.clicked() {
            acts.push(Act::Run(Action::Radio { idx: r.idx, on: !on, name: name.into() }));
        }
        child.label(eframe::egui::RichText::new("Radio").font(font(W::SemiBold, 12.0)).color(t.subtle));
        child.add_space(6.0);
    }
    let copy = if narrow {
        parts::icon_button(&mut child, t, Icon::Copy, false)
    } else {
        parts::button(&mut child, t, "Copy details", Btn::Ghost, Some(Icon::Copy), None)
    };
    if copy.on_hover_text("Copy every value as text, for a bug report (Ctrl C)").clicked() {
        acts.push(Act::CopyAll);
    }
    let buttons_left = child.min_rect().min.x;

    let text_w = (buttons_left - 16.0 - x).max(40.0);
    let line = |s: &str, w: W, size: f32, c| {
        let mut job = LayoutJob::single_section(s.to_string(), TextFormat { font_id: font(w, size), color: c, ..Default::default() });
        job.wrap = TextWrapping::truncate_at_width(text_w);
        p.layout_job(job)
    };
    let g = line(&d.title, W::Bold, 18.0, t.text);
    p.galley(pos2(x, row.center().y - 11.0 - g.size().y / 2.0), g, t.text);
    let sy = row.center().y + 13.0;
    let status = match (busy, &d.status) {
        (Some(b), _) => b.to_string(),
        (None, Status::Ok) if d.bus == "Bluetooth" => "Connected".into(),
        (None, Status::Ok) => match &d.driver {
            Some(dr) => format!("Working, driver {dr}"),
            None => "Working".into(),
        },
        (None, Status::NoDriver { expected: true }) => "No driver. The device cannot work until a driver binds it".into(),
        (None, Status::NoDriver { expected: false }) => "No kernel driver, which is normal for this kind of device".into(),
        (None, Status::Off(s)) => s.clone(),
    };
    if busy.is_some() {
        parts::spinner(&p, pos2(x + 4.0, sy), 4.5, t.iris, ui.input(|i| i.time));
    } else {
        p.circle_filled(pos2(x + 4.0, sy), 3.5, dot_c);
    }
    let mut job = LayoutJob::single_section(status, TextFormat { font_id: font(W::Medium, 12.0), color: t.subtle, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width((text_w - 14.0).max(30.0));
    let g = p.layout_job(job);
    p.galley(pos2(x + 14.0, sy - g.size().y / 2.0), g, t.subtle);
}

/// Short sections sit side by side when the pane is wide. Long ones and ones with buttons take the full width.
fn sections(ui: &mut Ui, t: &Theme, list: &[Section], acts: &mut Vec<Act>) {
    let w = ui.available_width();
    let wide = w >= 640.0;
    let small = |s: &Section| s.rows.len() <= 8 && s.rows.iter().all(|r| r.act.is_none() && r.value.chars().count() < 48);
    let mut i = 0;
    while i < list.len() {
        let start = ui.cursor().min;
        if wide && i + 1 < list.len() && small(&list[i]) && small(&list[i + 1]) {
            let col = (w - GAP) / 2.0;
            let mut bottom = start.y;
            for (j, s) in list[i..i + 2].iter().enumerate() {
                let at = pos2(start.x + j as f32 * (col + GAP), start.y);
                let r = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(at, vec2(col, 4000.0))).layout(Layout::top_down(Align::Min)));
                let mut r = r;
                r.spacing_mut().item_spacing.y = 0.0;
                section(&mut r, t, s, acts);
                bottom = bottom.max(r.min_rect().max.y);
            }
            ui.allocate_exact_size(vec2(w, bottom - start.y), Sense::hover());
            i += 2;
        } else {
            section(ui, t, &list[i], acts);
            i += 1;
        }
        ui.add_space(18.0);
    }
}

fn section(ui: &mut Ui, t: &Theme, s: &Section, acts: &mut Vec<Act>) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    parts::text(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, &s.title, W::SemiBold, 12.0, t.subtle);
    ui.painter().hline(r.x_range(), r.max.y - 2.0, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
    ui.add_space(4.0);
    for row in &s.rows {
        info_row(ui, t, row, acts);
    }
}

fn tone(t: &Theme, x: Tone) -> eframe::egui::Color32 {
    match x {
        Tone::Good => t.foam,
        Tone::Warn => t.gold,
        Tone::Bad => t.love,
        Tone::Accent => t.iris,
    }
}

fn info_row(ui: &mut Ui, t: &Theme, row: &Row, acts: &mut Vec<Act>) {
    let click = matches!(row.kind, RowKind::Copy | RowKind::Link(_));
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), if click { Sense::click() } else { Sense::hover() });
    let p = ui.painter().clone();
    let mid = r.center().y;
    let btn_w = row.act.as_ref().map_or(0.0, |(l, _)| parts::text_size(&p, l, W::SemiBold, 12.0).x + 54.0);
    let hover = click && resp.hovered();
    if hover {
        p.rect_filled(Rect::from_min_max(r.min - vec2(6.0, 0.0), pos2(r.max.x - btn_w + 6.0, r.max.y)), CornerRadius::same(6), t.overlay);
    }
    let mut job = LayoutJob::single_section(row.label.clone(), TextFormat { font_id: font(W::Medium, 12.0), color: t.muted, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(LABEL_W - 12.0);
    let g = p.layout_job(job);
    p.galley(pos2(r.min.x, mid - g.size().y / 2.0), g, t.muted);

    let mut x = r.min.x + LABEL_W;
    let (vw, vc) = match &row.kind {
        RowKind::Copy => (W::Mono, t.text),
        RowKind::Link(_) => (W::SemiBold, t.iris),
        _ => (W::Medium, t.text),
    };
    if let RowKind::Meter(frac, tn) = row.kind {
        let m = Rect::from_min_size(pos2(x, mid - 3.0), vec2(72.0, 6.0));
        parts::meter(&p, t, m, frac, tone(t, tn));
        x = m.max.x + 12.0;
    }
    let room = (r.max.x - btn_w - x - if click { 22.0 } else { 4.0 }).max(20.0);
    let mut job = LayoutJob::single_section(row.value.clone(), TextFormat { font_id: font(vw, 12.5), color: vc, ..Default::default() });
    job.wrap = TextWrapping::truncate_at_width(room);
    let g = p.layout_job(job);
    let truncated = g.size().x >= room - 1.0;
    p.galley(pos2(x, mid - g.size().y / 2.0), g, vc);
    let end = r.max.x - btn_w - 8.0;
    match &row.kind {
        RowKind::Copy if hover => parts::icon(&p, pos2(end, mid), Icon::Copy, 13.0, t.subtle),
        RowKind::Link(_) => parts::icon(&p, pos2(end, mid), Icon::Chevron, 12.0, if hover { t.iris } else { t.muted }),
        _ => {}
    }
    let resp = if click { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let resp = if truncated { resp.on_hover_text(&row.value) } else { resp };
    if resp.clicked() {
        match &row.kind {
            RowKind::Copy => acts.push(Act::Copy(row.value.clone())),
            RowKind::Link(k) => acts.push(Act::Select(k.clone())),
            _ => {}
        }
    }
    if let Some((label, action)) = &row.act {
        let area = Rect::from_min_max(pos2(r.max.x - btn_w, r.min.y), r.max);
        let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
        let ic = match action {
            Action::Open(_) => Some(Icon::Folder),
            Action::Unmount { .. } => Some(Icon::Eject),
            _ => None,
        };
        if parts::button(&mut child, t, label, Btn::Secondary, ic, None).clicked() {
            acts.push(Act::Run(action.clone()));
        }
    }
}
