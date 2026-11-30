use eframe::egui::{
    Align, Align2, CornerRadius, CursorIcon, Id, Label, Layout, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2,
};

use crate::actions::Action;
use crate::app::{App, count};
use crate::format;
use crate::model::{Note, Rule, Urgency};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font};

const LABEL_W: f32 = 132.0;
const ROW_H: f32 = 30.0;

/// What a click in the pane asks for. The pane collects these and runs them after drawing.
enum Act {
    Copy(String),
    CopyNote,
    ShowAgain,
    Delete,
    DeleteApp(String),
    OnlyApp(String),
    Rule(String, Rule),
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    let rect = ui.available_rect_before_wrap();
    ui.allocate_rect(rect, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(10), t.surface);
    let Some(n) = app.selected_note().cloned() else {
        let msg = if app.snap.as_ref().is_some_and(|s| !s.notes.is_empty()) { "Select a notification" } else { "" };
        parts::text(ui.painter(), rect.center(), Align2::CENTER_CENTER, msg, W::Medium, 13.0, t.muted);
        return;
    };
    let rule = app.rule(&n.app);
    let app_count = app.snap.as_ref().map_or(0, |s| s.notes.iter().filter(|m| m.app == n.app).count());
    let filtered = app.app_filter.as_deref() == Some(n.app.as_str());
    let mut acts = Vec::new();
    let inner = rect.shrink2(vec2(22.0, 18.0));
    ui.scope_builder(UiBuilder::new().max_rect(inner), |ui| {
        header(ui, t, &n, app.busy > 0, &mut acts);
        ui.add_space(14.0);
        ScrollArea::vertical().id_salt(("detail", &n.key)).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            message(ui, t, &n);
            ui.add_space(22.0);
            details(ui, t, &n, &mut acts);
            ui.add_space(22.0);
            app_rule(ui, t, &n.app, rule, app_count, filtered, &mut acts);
            ui.add_space(12.0);
        });
    });

    let ctx = ui.ctx().clone();
    for a in acts {
        match a {
            Act::Copy(s) => app.copied(&ctx, &s),
            Act::CopyNote => app.copy_selected(&ctx),
            Act::ShowAgain => app.show_again(&ctx),
            Act::Delete => app.delete_selected(&ctx),
            Act::DeleteApp(a) => app.delete_app(&ctx, &a),
            Act::OnlyApp(a) => {
                app.app_filter = Some(a);
                app.scroll_to_selected = true;
            }
            Act::Rule(a, r) => app.act(&ctx, Action::SetRule { app: a, rule: r }),
        }
    }
}

fn header(ui: &mut Ui, t: &Theme, n: &Note, busy: bool, acts: &mut Vec<Act>) {
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 52.0), Sense::hover());
    let p = ui.painter().clone();
    let tile = Rect::from_min_size(pos2(row.min.x, row.center().y - 24.0), vec2(48.0, 48.0));
    parts::app_tile(&p, t, tile, &n.app, false);

    // The buttons draw first, so the name gets the room that is left.
    let x = tile.max.x + 14.0;
    let narrow = row.width() < 560.0;
    let area = Rect::from_min_max(pos2(x, row.min.y), row.max);
    let mut child = ui.new_child(UiBuilder::new().max_rect(area).layout(Layout::right_to_left(Align::Center)));
    child.spacing_mut().item_spacing.x = 8.0;
    let del = child.add_enabled_ui(!busy, |ui| {
        if narrow {
            parts::icon_button(ui, t, Icon::Trash, false)
        } else {
            parts::button(ui, t, "Delete", Btn::Secondary, Some(Icon::Trash), Some("Del"))
        }
    });
    if del.inner.on_hover_text("Delete it from Tidings and dunst").clicked() {
        acts.push(Act::Delete);
    }
    let copy = parts::icon_button(&mut child, t, Icon::Copy, false);
    if copy.on_hover_text("Copy the title and text (Ctrl C)").clicked() {
        acts.push(Act::CopyNote);
    }
    let tip =
        if n.live { "Show the popup again (Enter)" } else { "Dunst no longer has it, so it cannot show it again" };
    let again = child.add_enabled_ui(n.live && !busy, |ui| {
        parts::button(ui, t, "Show again", Btn::Primary, Some(Icon::Replay), Some("Enter"))
    });
    if again.inner.on_hover_text(tip).on_disabled_hover_text(tip).clicked() {
        acts.push(Act::ShowAgain);
    }
    let buttons_left = child.min_rect().min.x;

    let text_w = (buttons_left - 16.0 - x).max(40.0);
    let line = |s: &str, w: W, size: f32, c| {
        let mut job = LayoutJob::single_section(
            s.to_string(),
            TextFormat { font_id: font(w, size), color: c, ..Default::default() },
        );
        job.wrap = TextWrapping::truncate_at_width(text_w);
        p.layout_job(job)
    };
    let name = if n.app.is_empty() { "Unknown app" } else { n.app.as_str() };
    let g = line(name, W::Bold, 18.0, t.text);
    p.galley(pos2(x, row.center().y - 11.0 - g.size().y / 2.0), g, t.text);
    let now = format::now();
    let when =
        format!("{} {} \u{00b7} {}", format::day_heading(n.at, now), format::clock(n.at), format::ago(n.at, now));
    let g = line(&when, W::Medium, 12.0, t.subtle);
    p.galley(pos2(x, row.center().y + 13.0 - g.size().y / 2.0), g, t.subtle);
}

/// The summary and the full text, selectable, on a card.
fn message(ui: &mut Ui, t: &Theme, n: &Note) {
    let accent = if n.urgency == Urgency::Critical { t.love } else { t.hl_med };
    let frame = eframe::egui::Frame::NONE
        .fill(t.base.lerp_to_gamma(t.surface, 0.4))
        .corner_radius(10)
        .inner_margin(18)
        .stroke(Stroke::new(1.0, accent));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        if n.urgency == Urgency::Critical {
            let (r, _) = ui.allocate_exact_size(vec2(80.0, 20.0), Sense::hover());
            parts::tag(ui.painter(), t, r.left_center(), "Critical", t.love, false);
        }
        if !n.summary.is_empty() {
            ui.add(
                Label::new(RichText::new(&n.summary).font(font(W::SemiBold, 16.0)).color(t.text))
                    .wrap()
                    .selectable(true),
            );
        }
        if !n.body.is_empty() {
            ui.add(
                Label::new(RichText::new(&n.body).font(font(W::Medium, 13.5)).color(t.subtle)).wrap().selectable(true),
            );
        }
        if n.summary.is_empty() && n.body.is_empty() {
            ui.label(RichText::new("No text").font(font(W::Medium, 13.0)).color(t.muted));
        }
    });
}

fn section_title(ui: &mut Ui, t: &Theme, title: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 28.0), Sense::hover());
    parts::text(ui.painter(), pos2(r.min.x, r.center().y), Align2::LEFT_CENTER, title, W::SemiBold, 12.0, t.subtle);
    ui.painter().hline(r.x_range(), r.max.y - 2.0, Stroke::new(1.0, t.hl_low.lerp_to_gamma(t.hl_med, 0.5)));
    ui.add_space(4.0);
}

fn details(ui: &mut Ui, t: &Theme, n: &Note, acts: &mut Vec<Act>) {
    section_title(ui, t, "Details");
    let mut rows: Vec<(&str, String, bool)> =
        vec![("Received", format::full_time(n.at), false), ("Urgency", n.urgency.label().into(), false)];
    let kept = if n.live { "Dunst and Tidings" } else { "Tidings only. Dunst no longer has it" };
    rows.push(("Kept by", kept.into(), false));
    for (label, value) in
        [("Category", &n.category), ("Icon", &n.icon), ("Stack tag", &n.stack_tag), ("Links", &n.urls)]
    {
        if !value.is_empty() {
            rows.push((label, value.clone(), true));
        }
    }
    if n.live {
        rows.push(("Dunst ID", n.dunst_id.to_string(), true));
    }
    for (label, value, copy) in rows {
        info_row(ui, t, label, &value, copy, acts);
    }
}

fn info_row(ui: &mut Ui, t: &Theme, label: &str, value: &str, copy: bool, acts: &mut Vec<Act>) {
    let (r, resp) =
        ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), if copy { Sense::click() } else { Sense::hover() });
    let p = ui.painter().clone();
    let mid = r.center().y;
    let hover = copy && resp.hovered();
    if hover {
        p.rect_filled(r.expand2(vec2(6.0, 0.0)), CornerRadius::same(6), t.overlay);
    }
    parts::text(&p, pos2(r.min.x, mid), Align2::LEFT_CENTER, label, W::Medium, 12.0, t.muted);
    let x = r.min.x + LABEL_W;
    let room = (r.max.x - x - 24.0).max(20.0);
    let w = if copy { W::Mono } else { W::Medium };
    let mut job = LayoutJob::single_section(
        value.to_string(),
        TextFormat { font_id: font(w, 12.5), color: t.text, ..Default::default() },
    );
    job.wrap = TextWrapping::truncate_at_width(room);
    let g = p.layout_job(job);
    let truncated = g.size().x >= room - 1.0;
    p.galley(pos2(x, mid - g.size().y / 2.0), g, t.text);
    if hover {
        parts::icon(&p, pos2(r.max.x - 8.0, mid), Icon::Copy, 13.0, t.subtle);
    }
    let resp = if copy { resp.on_hover_cursor(CursorIcon::PointingHand) } else { resp };
    let resp = if truncated { resp.on_hover_text(value) } else { resp };
    if resp.clicked() && copy {
        acts.push(Act::Copy(value.to_string()));
    }
}

/// The app's rule as a three-way switch, with what it does and buttons for all of the app's notes.
fn app_rule(ui: &mut Ui, t: &Theme, app: &str, rule: Rule, n: usize, filtered: bool, acts: &mut Vec<Act>) {
    let name = if app.is_empty() { "Unknown app" } else { app };
    section_title(ui, t, &format!("{name} notifications"));
    ui.add_space(6.0);
    let p = ui.painter().clone();
    let seg_w = 96.0;
    let (bar, _) = ui.allocate_exact_size(vec2(seg_w * 3.0 + 4.0, 34.0), Sense::hover());
    p.rect(
        bar,
        CornerRadius::same(8),
        t.base.lerp_to_gamma(t.surface, 0.5),
        Stroke::new(1.0, t.hl_med),
        StrokeKind::Inside,
    );
    for (i, r) in Rule::ALL.into_iter().enumerate() {
        let seg = Rect::from_min_size(
            pos2(bar.min.x + 2.0 + i as f32 * seg_w, bar.min.y + 2.0),
            vec2(seg_w, bar.height() - 4.0),
        );
        let on = r == rule;
        let resp = ui.interact(
            seg,
            Id::unique(("tidings-rule", i)),
            if on || app.is_empty() { Sense::hover() } else { Sense::click() },
        );
        let resp = if on { resp } else { resp.on_hover_cursor(CursorIcon::PointingHand) };
        let c = match r {
            Rule::Show => t.foam,
            Rule::Silent => t.gold,
            Rule::Block => t.love,
        };
        if on {
            p.rect_filled(seg, CornerRadius::same(6), Theme::tint(c, 0.2));
        } else if resp.hovered() {
            p.rect_filled(seg, CornerRadius::same(6), t.overlay);
        }
        let ic = match r {
            Rule::Show => Icon::Bell,
            Rule::Silent => Icon::BellOff,
            Rule::Block => Icon::Ban,
        };
        let tc = if on { t.readable(c, t.surface) } else { t.subtle };
        let ts = parts::text_size(&p, r.label(), W::SemiBold, 12.0);
        let left = seg.center().x - (ts.x + 20.0) / 2.0;
        parts::icon(&p, pos2(left + 7.0, seg.center().y), ic, 13.0, tc);
        parts::text(&p, pos2(left + 20.0, seg.center().y), Align2::LEFT_CENTER, r.label(), W::SemiBold, 12.0, tc);
        if resp.clicked() {
            acts.push(Act::Rule(app.to_string(), r));
        }
    }
    ui.add_space(10.0);
    ui.label(RichText::new(rule.explain()).font(font(W::Medium, 12.0)).color(t.muted));
    ui.add_space(14.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        if !filtered && parts::button(ui, t, &format!("Show only {name}"), Btn::Secondary, None, None).clicked() {
            acts.push(Act::OnlyApp(app.to_string()));
        }
        let label = format!("Delete {}", count(n, "notification"));
        if parts::button(ui, t, &label, Btn::Ghost, Some(Icon::Trash), None)
            .on_hover_text(format!("Delete every notification from {name}"))
            .clicked()
        {
            acts.push(Act::DeleteApp(app.to_string()));
        }
    });
}
