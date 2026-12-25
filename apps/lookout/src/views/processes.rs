use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, CursorIcon, Id, Layout, Margin, Order, Rect, ScrollArea, Sense,
    Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use super::card;
use crate::app::{App, SEARCH_ID, frac};
use crate::battery::Battery;
use crate::format;
use crate::procs::{Row, SortKey, Usage};
use crate::sampler::Proc;
use crate::signal::Sig;
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout as rows};

pub const ROW_H: f32 = 30.0;
const HEAD_H: f32 = 38.0;
const GAP: f32 = 18.0;
const PAD: f32 = 16.0;

#[derive(Clone, Copy, PartialEq)]
enum Align3 {
    Left,
    Right,
    Center,
}

struct Col {
    key: SortKey,
    title: &'static str,
    width: f32,
    align: Align3,
}

const COLS: [Col; 8] = [
    Col { key: SortKey::Pid, title: "PID", width: 64.0, align: Align3::Right },
    Col { key: SortKey::User, title: "User", width: 96.0, align: Align3::Left },
    Col { key: SortKey::Cpu, title: "CPU %", width: 84.0, align: Align3::Right },
    Col { key: SortKey::Mem, title: "Memory", width: 88.0, align: Align3::Right },
    Col { key: SortKey::Threads, title: "Threads", width: 58.0, align: Align3::Right },
    Col { key: SortKey::State, title: "State", width: 40.0, align: Align3::Center },
    Col { key: SortKey::Time, title: "CPU time", width: 78.0, align: Align3::Right },
    Col { key: SortKey::Command, title: "Command", width: 0.0, align: Align3::Left },
];

/// The command column needs this much. A narrow table leaves out other columns for it, in this order.
const COMMAND_MIN: f32 = 200.0;
const HIDE: [usize; 5] = [4, 5, 6, 1, 0];

struct Cols {
    x: [f32; 8],
    /// A hidden column has no width.
    w: [f32; 8],
}

fn layout(rect: Rect) -> Cols {
    let mut w = COLS.map(|c| c.width);
    let command = |w: &[f32; 8]| rect.width() - 2.0 * PAD - w.iter().filter(|w| **w > 0.0).map(|w| w + GAP).sum::<f32>();
    for i in HIDE {
        if command(&w) < COMMAND_MIN {
            w[i] = 0.0;
        }
    }
    w[7] = command(&w).max(40.0);
    let mut x = [0.0; 8];
    let mut at = rect.left() + PAD;
    for i in 0..8 {
        x[i] = at;
        if w[i] > 0.0 {
            at += w[i] + GAP;
        }
    }
    Cols { x, w }
}

enum Act {
    Select(u32),
    Ask(u32, Sig),
    Copy(String),
    Sort(SortKey),
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    topbar(ui, t, app);
    ui.add_space(16.0);
    cards(ui, t, app);
    ui.add_space(8.0);
    toolbar(ui, t, app);
    ui.add_space(6.0);
    table(ui, t, app);
}

fn topbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let mut sub = Vec::new();
    for part in [app.os.clone(), short_cpu(&app.cpu_brand)] {
        if !part.is_empty() {
            sub.push(part);
        }
    }
    if let Some(s) = &app.snap {
        sub.push(format!("up {}", format::uptime(s.uptime)));
    }
    let sub = sub.join(" · ");
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 40.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (mark, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
        parts::brand(ui.painter(), t, mark);
        ui.add_space(12.0);
        let narrow = ui.available_width() < 640.0;
        rows::title(ui, t, &app.host, &sub, if narrow { 212.0 } else { 280.0 });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let theme = parts::icon_button(ui, t, Icon::Gear, app.theme_menu).on_hover_text("Settings");
            app.theme_button = theme.rect;
            if theme.clicked() {
                app.theme_menu = !app.theme_menu;
            }
            let ic = if app.paused { Icon::Play } else { Icon::Pause };
            let tip = if app.paused { "Resume (Space)" } else { "Pause (Space)" };
            if parts::icon_button(ui, t, ic, app.paused).on_hover_text(tip).clicked() {
                app.paused = !app.paused;
            }
            live_status(ui, t, app.paused, narrow);
            if let Some(b) = app.snap.as_ref().and_then(|s| s.battery) {
                ui.add_space(8.0);
                battery_status(ui, t, b);
            }
        });
    });
}

/// "AMD Ryzen 7 7840U w/ Radeon 780M Graphics" becomes "AMD Ryzen 7 7840U".
fn short_cpu(brand: &str) -> String {
    let cut = [" w/ ", " with ", " CPU @", " @ "].iter().filter_map(|m| brand.find(m)).min().unwrap_or(brand.len());
    brand[..cut].replace("(R)", "").replace("(TM)", "").replace("  ", " ").trim().to_string()
}

pub fn live_status(ui: &mut Ui, t: &Theme, paused: bool, narrow: bool) {
    let (dot, label) = if paused { (t.gold, "Paused") } else { (t.foam, if narrow { "Live" } else { "Live, every 1.5 s" }) };
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, label, W::Medium, 12.0);
    let (rect, _) = ui.allocate_exact_size(vec2(ts.x + 16.0, 20.0), Sense::hover());
    let r = parts::text(&p, rect.right_center(), Align2::RIGHT_CENTER, label, W::Medium, 12.0, t.muted);
    p.circle_filled(pos2(r.min.x - 11.5, r.center().y), 3.5, dot);
}

/// A battery glyph that fills to the charge, and the percent.
fn battery_status(ui: &mut Ui, t: &Theme, b: Battery) {
    let label = format!("{:.0}%", b.percent);
    let color = if b.percent <= 15.0 {
        t.love
    } else if b.percent <= 30.0 {
        t.gold
    } else {
        t.foam
    };
    let p = ui.painter().clone();
    let ts = parts::text_size(&p, &label, W::Medium, 12.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(ts.x + 30.0, 20.0), Sense::hover());
    let r = parts::text(&p, rect.right_center(), Align2::RIGHT_CENTER, &label, W::Medium, 12.0, t.muted);
    let body = Rect::from_min_size(pos2(rect.min.x, r.center().y - 5.0), vec2(19.0, 10.0));
    p.rect_stroke(body, CornerRadius::same(3), Stroke::new(1.2, t.muted), StrokeKind::Inside);
    let nub = Rect::from_min_size(pos2(body.max.x + 1.0, body.center().y - 2.0), vec2(1.5, 4.0));
    p.rect_filled(nub, CornerRadius::same(1), t.muted);
    let inner = body.shrink(2.5);
    let w = (inner.width() * b.percent / 100.0).clamp(1.0, inner.width());
    p.rect_filled(Rect::from_min_size(inner.min, vec2(w, inner.height())), CornerRadius::same(1), color);
    resp.on_hover_text(match b.minutes_left {
        Some(m) if m >= 60 => format!("On battery, {} h {} min left", m / 60, m % 60),
        Some(m) => format!("On battery, {m} min left"),
        None => "On battery".into(),
    });
}

/// CPU takes two parts of the row, memory, swap and load one part each.
/// A narrow window has two in a row. When that window is low too, swap and load go.
fn cards(ui: &mut Ui, t: &Theme, app: &App) {
    let w = ui.available_width();
    let gap = 12.0;
    let rects = if w < 900.0 {
        let n = if ui.available_height() < 560.0 { 2 } else { 4 };
        let size = vec2((w - gap) / 2.0, card::NARROW_HEIGHT);
        let lines = (n / 2) as f32;
        let (area, _) = ui.allocate_exact_size(vec2(w, lines * (size.y + gap) - gap), Sense::hover());
        (0..n).map(|i| Rect::from_min_size(area.min + vec2((i % 2) as f32, (i / 2) as f32) * (size + vec2(gap, gap)), size)).collect()
    } else {
        let unit = (w - 3.0 * gap) / 5.0;
        let (row, _) = ui.allocate_exact_size(vec2(w, card::HEIGHT), Sense::hover());
        vec![
            Rect::from_min_size(row.min, vec2(2.0 * unit, row.height())),
            Rect::from_min_size(row.min + vec2(2.0 * unit + gap, 0.0), vec2(unit, row.height())),
            Rect::from_min_size(row.min + vec2(3.0 * unit + 2.0 * gap, 0.0), vec2(unit, row.height())),
            Rect::from_min_size(row.min + vec2(4.0 * unit + 3.0 * gap, 0.0), vec2(unit, row.height())),
        ]
    };
    let Some(s) = &app.snap else {
        for r in rects {
            ui.painter().rect_filled(r, CornerRadius::same(10), t.surface);
        }
        return;
    };
    let h = &app.hist;
    let cores = s.cores.len().max(1) as f32;
    let mem = frac(s.mem_used, s.mem_total);
    let swap = frac(s.swap_used, s.swap_total);
    let busy = s.load[0] as f32 / cores;
    let pct = |f: f32| format!("{:.0}%", f * 100.0);
    // Colors follow the shown percent, so "85%" is never drawn in the color for 84%.
    let level = |f: f32| t.load((f * 100.0).round() / 100.0);
    card::cpu(ui, t, rects[0], s, &h.cpu);
    let stats = [
        card::Stat {
            head: "Memory",
            corner: pct(mem),
            value: format::used_of(s.mem_used, s.mem_total),
            value_color: level(mem),
            sub: format!("{} free", format::gib(s.mem_total.saturating_sub(s.mem_used))),
            level: mem,
        },
        card::Stat {
            head: "Swap",
            corner: if s.swap_total == 0 { String::new() } else { pct(swap) },
            value: if s.swap_total == 0 { "off".into() } else { format::used_of(s.swap_used, s.swap_total) },
            value_color: if s.swap_total == 0 { t.muted } else { level(swap) },
            sub: if s.swap_total == 0 { "No swap space".into() } else { format!("{} free", format::gib(s.swap_total.saturating_sub(s.swap_used))) },
            level: swap,
        },
        card::Stat {
            head: "Load",
            corner: format!("5m {:.2} · 15m {:.2}", s.load[1], s.load[2]),
            value: format!("{:.1} / {}", s.load[0], s.cores.len()),
            value_color: level(busy),
            sub: "Processes running or waiting / cores".into(),
            level: busy,
        },
    ];
    for (r, stat) in rects[1..].iter().zip(&stats) {
        card::stat(ui.painter(), t, *r, stat);
    }
    ui.interact(rects[1], Id::unique("memory-card"), Sense::hover()).on_hover_text(
        "RAM that apps and the system use. The file cache does not count: the system frees it when apps need the space.",
    );
    if rects.len() < 4 {
        return;
    }
    ui.interact(rects[2], Id::unique("swap-card"), Sense::hover()).on_hover_text(
        "Disk space that holds memory when RAM runs out.\n\
         High swap with high memory makes apps slow, because the disk is much slower than RAM.",
    );
    let n = s.cores.len();
    ui.interact(rects[3], Id::unique("load-card"), Sense::hover()).on_hover_text(format!(
        "The average number of processes that run on a CPU or wait for one, over the last minute.\n\
         Processes that wait for the disk count too, so heavy swapping raises it.\n\
         With {n} cores, a load of {n} keeps every core busy. Above {n}, processes wait in a queue."
    ));
}

fn toolbar(ui: &mut Ui, t: &Theme, app: &mut App) {
    let mut search_rect = Rect::NOTHING;
    let narrow = ui.available_width() < 640.0;
    ui.allocate_ui_with_layout(vec2(ui.available_width(), 48.0), Layout::left_to_right(Align::Center), |ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let on = usize::from(app.settings.tree);
        if let Some(i) = parts::segmented(ui, t, "view-mode", &["List", "Tree"], on) {
            app.change(|s| s.tree = i == 1);
        }
        if narrow {
            search_rect = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover()).0;
            return;
        }
        let p = ui.painter().clone();
        let ks = parts::kbd_size(&p, "Tab");
        let (r, _) = ui.allocate_exact_size(ks, Sense::hover());
        parts::kbd(&p, t, r.left_center(), "Tab");
        ui.add_space(10.0);
        let count = app.table.rows.len();
        let label = if app.filter.trim().is_empty() {
            format!("{count} processes")
        } else {
            format!("{count} match")
        };
        ui.label(egui::RichText::new(label).font(font(W::Medium, 12.0)).color(t.muted));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(320.0, 32.0), Sense::hover());
            search_rect = r;
        });
    });
    search(ui, t, app, search_rect);
}

fn search(ui: &mut Ui, t: &Theme, app: &mut App, rect: Rect) {
    if rect == Rect::NOTHING {
        return;
    }
    let id = Id::unique(SEARCH_ID);
    let focused = ui.ctx().memory(|m| m.has_focus(id));
    let p = ui.painter().clone();
    let stroke = if focused { Stroke::new(1.5, t.iris) } else { Stroke::new(1.0, t.hl_med) };
    p.rect(rect, CornerRadius::same(8), t.surface, stroke, StrokeKind::Inside);
    parts::icon(&p, pos2(rect.min.x + 18.0, rect.center().y), Icon::Search, 14.0, if focused { t.iris } else { t.muted });
    let right_slot = 34.0;
    let inner = Rect::from_min_max(pos2(rect.min.x + 34.0, rect.min.y + 1.0), pos2(rect.max.x - right_slot, rect.max.y - 1.0));
    let hint = egui::RichText::new("Filter name, command, folder, PID").font(font(W::Medium, 13.0)).color(t.muted);
    let edit = TextEdit::singleline(&mut app.filter)
        .id(id)
        .frame(egui::Frame::NONE)
        .hint_text(hint)
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .align(Align2::LEFT_CENTER)
        .desired_width(inner.width());
    let resp = ui.put(inner, edit);
    if resp.changed() {
        app.table.dirty = true;
    }
    if app.table.focus_search {
        resp.request_focus();
        app.table.focus_search = false;
    }
    let slot = Rect::from_center_size(pos2(rect.max.x - right_slot / 2.0 - 2.0, rect.center().y), vec2(22.0, 22.0));
    if !app.filter.is_empty() {
        let clear = ui.interact(slot, id.with("clear"), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        if clear.hovered() {
            p.rect_filled(slot, CornerRadius::same(5), t.overlay);
        }
        parts::icon(&p, slot.center(), Icon::X, 11.0, if clear.hovered() { t.text } else { t.subtle });
        if clear.clicked() {
            app.filter.clear();
            app.table.dirty = true;
        }
    } else if !focused {
        let ks = parts::kbd_size(&p, "/");
        parts::kbd(&p, t, pos2(slot.center().x - ks.x / 2.0, slot.center().y), "/");
    }
}

fn table(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::same(10), t.surface);
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), HEAD_H));
    let cols = layout(rect);
    let mut acts = Vec::new();

    for (i, c) in COLS.iter().enumerate().filter(|(i, _)| cols.w[*i] > 0.0) {
        let cell = Rect::from_min_size(pos2(cols.x[i], head.min.y), vec2(cols.w[i], HEAD_H));
        let resp = ui.interact(cell, Id::unique(("head", i)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
        let on = app.settings.sort == c.key;
        let color = if on { t.iris } else if resp.hovered() { t.text } else { t.subtle };
        let wt = if on { W::SemiBold } else { W::Medium };
        let ts = parts::text_size(&p, c.title, wt, 12.0);
        let arrow = if on { 12.0 } else { 0.0 };
        let left = match c.align {
            Align3::Left => cell.min.x,
            Align3::Right => cell.max.x - ts.x - arrow,
            Align3::Center => cell.center().x - (ts.x + arrow) / 2.0,
        };
        let r = parts::text(&p, pos2(left, cell.center().y), Align2::LEFT_CENTER, c.title, wt, 12.0, color);
        if on {
            sort_arrow(&p, pos2(r.max.x + 7.0, cell.center().y), app.settings.desc, t.iris);
        }
        if resp.clicked() {
            acts.push(Act::Sort(c.key));
        }
    }
    p.hline(rect.x_range().shrink(8.0), head.max.y, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));

    let body = Rect::from_min_max(pos2(rect.min.x, head.max.y + 4.0), pos2(rect.max.x, rect.max.y - 6.0));
    app.table.view_h = body.height();
    let Some(snap) = &app.snap else {
        parts::text(&p, body.center(), Align2::CENTER_CENTER, "Reading processes", W::Medium, 13.0, t.muted);
        return;
    };
    if app.table.rows.is_empty() {
        let msg = if app.filter.trim().is_empty() {
            "No processes".to_string()
        } else {
            format!("No processes match \u{201c}{}\u{201d}", app.filter.trim())
        };
        rows::centered(&p, body.center(), &msg, W::Medium, 13.0, t.muted, body.width() - 32.0);
        return;
    }

    let selected = app.table.selected;
    let mut scroll = ScrollArea::vertical().id_salt("procs").auto_shrink([false, false]);
    if app.table.scroll_to_selected {
        app.table.scroll_to_selected = false;
        if let Some(i) = selected.and_then(|pid| app.table.rows.iter().position(|r| snap.procs[r.idx].pid == pid)) {
            let top = i as f32 * ROW_H;
            let off = app.table.offset;
            if top < off {
                scroll = scroll.vertical_scroll_offset(top);
            } else if top + ROW_H > off + body.height() {
                scroll = scroll.vertical_scroll_offset(top + ROW_H - body.height());
            }
        }
    }
    let rows = &app.table.rows;
    // The memory meter compares with the largest row. Against total RAM most rows would read 0.
    let mem_max = rows.iter().map(|r| r.usage.mem).max().unwrap_or(0);
    let me = app.me;
    let home = app.home.as_deref();
    let out = ui
        .scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            scroll.show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for row in &rows[range] {
                    let proc = &snap.procs[row.idx];
                    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let on = selected == Some(proc.pid);
                    paint_row(ui, t, r, proc, row, on, resp.hovered(), mem_max, me, home, &cols);
                    if resp.clicked() || resp.secondary_clicked() {
                        acts.push(Act::Select(proc.pid));
                    }
                    resp.context_menu(|ui| row_menu(ui, t, proc, &mut acts));
                }
            })
        })
        .inner;
    app.table.offset = out.state.clamped_offset().y;

    for a in acts {
        match a {
            Act::Select(pid) => app.table.selected = Some(pid),
            Act::Ask(pid, sig) => {
                app.table.selected = Some(pid);
                app.ask(sig);
            }
            Act::Copy(s) => app.copied(ui.ctx(), &s),
            Act::Sort(k) => app.sort_by(k),
        }
    }
}

fn sort_arrow(p: &egui::Painter, c: egui::Pos2, desc: bool, color: Color32) {
    let (a, b) = if desc { (-2.0, 2.5) } else { (2.0, -2.5) };
    let pts = vec![pos2(c.x - 4.0, c.y + a), pos2(c.x + 4.0, c.y + a), pos2(c.x, c.y + b)];
    p.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
}

#[allow(clippy::too_many_arguments)]
fn paint_row(
    ui: &Ui,
    t: &Theme,
    r: Rect,
    proc: &Proc,
    row: &Row,
    on: bool,
    hover: bool,
    mem_max: u64,
    me: u32,
    home: Option<&str>,
    cols: &Cols,
) {
    let p = ui.painter();
    if row.divider {
        p.hline(r.x_range().shrink(8.0), r.min.y, Stroke::new(1.0, t.hl_med));
    }
    let fill_rect = r.shrink2(vec2(6.0, 1.0));
    if on {
        p.rect_filled(fill_rect, CornerRadius::same(6), Theme::tint(t.iris, 0.16));
        p.rect_filled(Rect::from_min_size(pos2(fill_rect.min.x, r.center().y - 8.0), vec2(3.0, 16.0)), CornerRadius::same(2), t.iris);
    } else if hover {
        p.rect_filled(fill_rect, CornerRadius::same(6), t.overlay);
    }
    let xs = cols.x;
    let mid = r.center().y;
    let cell = |i: usize| Rect::from_min_size(pos2(xs[i], r.min.y), vec2(COLS[i].width, r.height()));
    let right = |i: usize, s: &str, w: W, c: Color32| {
        if cols.w[i] > 0.0 {
            parts::text(p, pos2(xs[i] + COLS[i].width, mid), Align2::RIGHT_CENTER, s, w, 12.0, c);
        }
    };

    right(0, &proc.pid.to_string(), W::Mono, t.subtle);
    if cols.w[1] > 0.0 {
        let uc = if proc.uid == me { t.text } else if proc.uid == 0 { t.gold } else { t.subtle };
        let user = clip(&proc.user, 11);
        parts::text(p, pos2(xs[1], mid), Align2::LEFT_CENTER, &user, W::Medium, 12.0, uc);
    }

    // A short meter left of the number. Idle rows get none, so busy rows stand out.
    let bar = |i: usize, f: f32, c: Color32| {
        if f < 0.01 {
            return;
        }
        let cr = cell(i);
        let m = Rect::from_min_size(pos2(cr.min.x, mid - 2.0), vec2(28.0, 4.0));
        parts::meter(p, t, m, f, c);
    };
    let u = &row.usage;
    let cpu_f = u.cpu / 100.0;
    bar(2, cpu_f, t.load(cpu_f));
    right(2, &format!("{:.1}", u.cpu), W::Mono, if u.cpu < 0.05 { t.muted } else { t.text });
    bar(3, frac(u.mem, mem_max), t.foam);
    right(3, &format::bytes_short(u.mem), W::Mono, if u.mem == 0 { t.muted } else { t.text });
    right(4, &u.threads.to_string(), W::Mono, t.subtle);
    let sc = match proc.state {
        'R' => t.foam,
        'D' => t.gold,
        'Z' | 'X' => t.love,
        'T' | 't' => t.iris,
        _ => t.muted,
    };
    if cols.w[5] > 0.0 {
        parts::text(p, pos2(cell(5).center().x, mid), Align2::CENTER_CENTER, &proc.state.to_string(), W::MonoMedium, 12.0, sc);
    }
    right(6, &format::cpu_time(u.cpu_time_ms), W::Mono, t.subtle);

    let mut job = LayoutJob::default();
    let fmt = |w: W, size: f32, c: Color32| TextFormat { font_id: font(w, size), color: c, valign: Align::Center, ..Default::default() };
    if !row.prefix.is_empty() {
        job.append(&row.prefix, 0.0, fmt(W::Mono, 12.0, t.hl_high));
    }
    let name_c = if on { t.iris } else if proc.kernel { t.subtle } else { t.text };
    job.append(&proc.name, 0.0, fmt(W::Medium, 13.0, name_c));
    // The usage columns of this row include its descendants. The count says so.
    if row.descendants > 0 {
        job.append(&format!("+{}", row.descendants), 6.0, fmt(W::MonoMedium, 11.0, t.subtle));
    }
    if let Some(dir) = folder(proc, me, home) {
        job.append(&dir, 10.0, fmt(W::Mono, 11.0, t.foam));
    }
    let args = command_tail(proc);
    if !args.is_empty() {
        job.append(args, 10.0, fmt(W::Mono, 11.0, t.muted));
    }
    job.wrap = TextWrapping::truncate_at_width(cols.w[7]);
    let g = p.layout_job(job);
    p.galley(pos2(xs[7], mid - g.size().y / 2.0), g, t.text);
}

/// Only for our own processes: those are the dev servers and builds we look for.
fn folder(proc: &Proc, me: u32, home: Option<&str>) -> Option<String> {
    if proc.uid != me {
        return None;
    }
    format::project_folder(proc.cwd.as_deref()?, home)
}

/// The command line without a first word that only repeats the process name.
fn command_tail(proc: &Proc) -> &str {
    match proc.cmd.split_once(' ') {
        Some((first, rest)) if first == proc.name => rest.trim_start(),
        None if proc.cmd == proc.name => "",
        _ => &proc.cmd,
    }
}

fn clip(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}…", s.chars().take(n - 1).collect::<String>()) }
}

fn row_menu(ui: &mut Ui, t: &Theme, proc: &Proc, acts: &mut Vec<Act>) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let w = 230.0;
    if parts::menu_item(ui, t, Icon::Stop, "Terminate", Some(&parts::key_hint("Del")), false, w).clicked() {
        acts.push(Act::Ask(proc.pid, Sig::Term));
        ui.close();
    }
    if parts::menu_item(ui, t, Icon::Skull, "Kill", Some(&parts::key_hint("Shift Del")), true, w).clicked() {
        acts.push(Act::Ask(proc.pid, Sig::Kill));
        ui.close();
    }
    ui.separator();
    if parts::menu_item(ui, t, Icon::Copy, "Copy PID", None, false, w).clicked() {
        acts.push(Act::Copy(proc.pid.to_string()));
        ui.close();
    }
    if parts::menu_item(ui, t, Icon::Copy, "Copy command", None, false, w).clicked() {
        acts.push(Act::Copy(if proc.cmd.is_empty() { proc.name.clone() } else { proc.cmd.clone() }));
        ui.close();
    }
    if let Some(cwd) = &proc.cwd
        && parts::menu_item(ui, t, Icon::Copy, "Copy folder", None, false, w).clicked()
    {
        acts.push(Act::Copy(cwd.clone()));
        ui.close();
    }
}

/// Floating bar for the selected process, at the bottom of the window.
pub fn action_bar(ctx: &egui::Context, t: &Theme, app: &mut App) {
    if app.confirm.is_some() {
        return;
    }
    let Some(proc) = app.table.selected.and_then(|pid| app.proc(pid)).cloned() else { return };
    let row = app.table.rows.iter().find(|r| app.snap.as_ref().is_some_and(|s| s.procs[r.idx].pid == proc.pid));
    let (usage, descendants) = match row {
        Some(r) => (r.usage, r.descendants),
        None => (Usage { cpu: proc.cpu, mem: proc.mem, ..Default::default() }, 0),
    };
    let mut act = None;
    let width = ctx.content_rect().width();
    egui::Area::new(Id::unique("action-bar"))
        .order(Order::Foreground)
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -24.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(Margin { left: 16, right: 8, top: 8, bottom: 8 }).show(ui, |ui| {
                let mut meta = format!("{} · {:.1}% CPU · {}", proc.user, usage.cpu, format::bytes_short(usage.mem));
                if descendants > 0 {
                    meta.push_str(&format!(" with {descendants} child processes"));
                }
                // One row needs the width of the old window minimum. A narrower window gets the buttons under the name.
                if width < 960.0 {
                    let w = (width - 48.0).min(560.0);
                    ui.allocate_ui_with_layout(vec2(w, 28.0), Layout::left_to_right(Align::Center), |ui| about(ui, t, &proc, &meta, 160.0));
                    ui.allocate_ui_with_layout(vec2(w, 28.0), Layout::left_to_right(Align::Center), |ui| buttons(ui, t, proc.pid, &mut act));
                } else {
                    ui.horizontal(|ui| {
                        about(ui, t, &proc, &meta, 220.0);
                        ui.add_space(8.0);
                        buttons(ui, t, proc.pid, &mut act);
                    });
                }
            });
        });
    match act {
        Some(Act::Copy(s)) => app.copied(ctx, &s),
        Some(Act::Ask(_, sig)) => app.ask(sig),
        Some(Act::Select(_)) => app.table.selected = None,
        _ => {}
    }
}

/// The process name, its PID and what it uses.
fn about(ui: &mut Ui, t: &Theme, proc: &Proc, meta: &str, name_max: f32) {
    ui.spacing_mut().item_spacing.x = 8.0;
    let p = ui.painter().clone();
    let g = rows::cut(&p, &proc.name, W::SemiBold, 13.0, t.text, name_max);
    let (r, _) = ui.allocate_exact_size(vec2(g.size().x, 28.0), Sense::hover());
    p.galley(pos2(r.min.x, r.center().y - g.size().y / 2.0), g, t.text);
    let label = format!("PID {}", proc.pid);
    let tw = parts::text_size(&p, &label, W::MonoMedium, 11.0).x + 16.0;
    let (r, _) = ui.allocate_exact_size(vec2(tw, 28.0), Sense::hover());
    parts::tag(&p, t, r.left_center(), &label, t.iris, true);
    ui.add(egui::Label::new(egui::RichText::new(meta).font(font(W::Medium, 12.0)).color(t.muted)).truncate());
}

fn buttons(ui: &mut Ui, t: &Theme, pid: u32, act: &mut Option<Act>) {
    ui.spacing_mut().item_spacing.x = 8.0;
    if parts::button(ui, t, "Copy PID", Btn::Ghost, Some(Icon::Copy), None).clicked() {
        *act = Some(Act::Copy(pid.to_string()));
    }
    if parts::button(ui, t, "Terminate", Btn::Secondary, Some(Icon::Stop), Some(&parts::key_hint("Del"))).clicked() {
        *act = Some(Act::Ask(pid, Sig::Term));
    }
    if parts::button(ui, t, "Kill", Btn::Danger, Some(Icon::Skull), Some(&parts::key_hint("Shift Del"))).clicked() {
        *act = Some(Act::Ask(pid, Sig::Kill));
    }
    if parts::icon_button(ui, t, Icon::X, false).on_hover_text("Deselect (Esc)").clicked() {
        *act = Some(Act::Select(u32::MAX));
    }
}
