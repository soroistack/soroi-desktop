use eframe::egui::{self, Align2, CornerRadius, CursorIcon, Rect, Sense, Ui, pos2, vec2};

use crate::app::{App, PayerChoice};
use crate::days;
use crate::model::Group;
use crate::money::{Mode, format_money};
use crate::theme::parts::{self, Btn, Icon, key_hint};
use crate::theme::{Theme, W};
use crate::views::{caption, dialog, field, wrapped};

fn chip(ui: &mut Ui, t: &Theme, label: &str, on: bool) -> bool {
    let ts = parts::text_size(ui.painter(), label, W::Medium, 12.5);
    let (r, resp) = ui.allocate_exact_size(vec2(ts.x + 20.0, 28.0), Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let fill = if on { Theme::tint(t.iris, 0.24) } else if resp.hovered() { t.hl_med } else { t.base };
    ui.painter().rect_filled(r, CornerRadius::same(7), fill);
    parts::text(ui.painter(), r.center(), Align2::CENTER_CENTER, label, W::Medium, 12.5, if on { t.text } else { t.subtle });
    resp.clicked()
}

/// One chip per person. Returns the person clicked.
fn person_chips(ui: &mut Ui, t: &Theme, g: &Group, picked: Option<&str>, several: Option<bool>) -> Option<Option<String>> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for p in &g.people {
            let label = if p.is_you { "You".to_string() } else { p.name.clone() };
            if chip(ui, t, &label, picked == Some(p.id.as_str())) {
                out = Some(Some(p.id.clone()));
            }
        }
        // None stands for "Several people".
        if let Some(on) = several
            && chip(ui, t, "Several people", on)
        {
            out = Some(None);
        }
    });
    out
}

/// The expense or payment form. Saving queues the change, so it works offline too.
pub fn show(ctx: &egui::Context, t: &Theme, app: &mut App) {
    let Some(e) = app.editor.clone() else { return };
    let Some(g) = app.groups.iter().find(|g| g.id == e.group_id).cloned() else {
        app.editor = None;
        return;
    };
    let preview = app.editor_input(&e).and_then(|i| i.to_entry());
    let mut save = false;
    let mut delete = false;
    let mut cancel = false;
    let heading = match (e.payment, e.existing) {
        (false, false) => "New expense",
        (false, true) => "Edit expense",
        (true, false) => "Record a payment",
        (true, true) => "Edit payment",
    };
    let close = dialog(ctx, t, "editor", 560.0, |ui, inner| {
        let Some(ed) = &mut app.editor else { return };
        let (head, _) = ui.allocate_exact_size(vec2(inner, 28.0), Sense::hover());
        parts::text(ui.painter(), head.left_center(), Align2::LEFT_CENTER, heading, W::SemiBold, 20.0, t.text);
        parts::text(ui.painter(), head.right_center(), Align2::RIGHT_CENTER, &g.name, W::Medium, 12.5, t.muted);

        if e.payment {
            caption(ui, t, "From");
            let from = match &ed.payer {
                PayerChoice::One(id) => Some(id.as_str()),
                PayerChoice::Several => None,
            };
            if let Some(Some(id)) = person_chips(ui, t, &g, from, None) {
                ed.payer = PayerChoice::One(id);
            }
            caption(ui, t, "To");
            if let Some(Some(id)) = person_chips(ui, t, &g, Some(ed.to.as_str()), None) {
                ed.to = id;
            }
        } else {
            caption(ui, t, "What was it for?");
            let title = field(ui, t, "ed-title", &mut ed.title, "Dinner, train tickets…", inner, false);
            if ed.title.is_empty() && !ed.existing && !ui.ctx().memory(|m| m.focused().is_some()) {
                title.request_focus();
            }
        }
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                caption(ui, t, &format!("Amount, {}", g.currency));
                field(ui, t, "ed-amount", &mut ed.amount, "0.00", 170.0, true);
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                caption(ui, t, "Date");
                ui.horizontal(|ui| {
                    field(ui, t, "ed-day", &mut ed.day, "2026-12-04", 130.0, true);
                    for (label, ago) in [("Today", 0), ("Yesterday", 1)] {
                        let d = days::today(ago);
                        if chip(ui, t, label, ed.day == d) {
                            ed.day = d;
                        }
                    }
                });
            });
        });

        if !e.payment {
            caption(ui, t, "Paid by");
            let several = ed.payer == PayerChoice::Several;
            let one = match &ed.payer {
                PayerChoice::One(id) => Some(id.as_str()),
                PayerChoice::Several => None,
            };
            match person_chips(ui, t, &g, one, Some(several)) {
                Some(Some(id)) => ed.payer = PayerChoice::One(id),
                Some(None) => ed.payer = PayerChoice::Several,
                None => {}
            }
            if ed.payer == PayerChoice::Several {
                for (i, p) in g.people.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(150.0, 30.0), Sense::hover());
                        parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &g.name_of(&p.id), W::Medium, 13.0, t.text);
                        field(ui, t, &format!("ed-paid-{i}"), &mut ed.paid[i], "0.00", 150.0, true);
                    });
                }
            }

            caption(ui, t, "Split");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for m in Mode::ALL {
                    if chip(ui, t, m.label(), ed.mode == m) {
                        ed.mode = m;
                    }
                }
            });
            let owed = |id: &str| preview.as_ref().ok().and_then(|en| en.shares.iter().find(|s| s.person_id == id)).map(|s| s.owed);
            for (i, p) in g.people.iter().enumerate() {
                ui.horizontal(|ui| {
                    let (r, resp) = ui.allocate_exact_size(vec2(170.0, 30.0), Sense::click());
                    let name = g.name_of(&p.id);
                    if ed.mode == Mode::Equal {
                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                        let on = ed.include[i];
                        let bx = Rect::from_center_size(pos2(r.min.x + 9.0, r.center().y), vec2(18.0, 18.0));
                        ui.painter().rect_filled(bx, CornerRadius::same(5), if on { t.iris } else { t.base });
                        if on {
                            parts::icon(ui.painter(), bx.center(), Icon::Check, 13.0, t.on_accent(t.iris));
                        }
                        parts::text(ui.painter(), pos2(r.min.x + 28.0, r.center().y), Align2::LEFT_CENTER, &name, W::Medium, 13.0, if on { t.text } else { t.muted });
                        if resp.clicked() {
                            ed.include[i] = !on;
                        }
                    } else {
                        parts::text(ui.painter(), r.left_center(), Align2::LEFT_CENTER, &name, W::Medium, 13.0, t.text);
                        let hint = match ed.mode {
                            Mode::Exact => "0.00",
                            Mode::Percent => "0 %",
                            _ => "0",
                        };
                        field(ui, t, &format!("ed-val-{i}"), &mut ed.values[i], hint, 130.0, true);
                    }
                    if let Some(o) = owed(&p.id).filter(|o| *o > 0) {
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new(format!("owes {}", format_money(o, &g.currency))).font(crate::theme::font(W::Medium, 12.5)).color(t.subtle));
                    }
                });
            }
        }
        caption(ui, t, "Note");
        field(ui, t, "ed-note", &mut ed.note, "Optional", inner, false);

        match (&ed.error, &preview) {
            (Some(err), _) => wrapped(ui, t, err, W::Medium, 12.5, t.readable(t.love, t.surface)),
            (None, Err(hint)) if !ed.amount.trim().is_empty() => wrapped(ui, t, hint, W::Regular, 12.5, t.muted),
            _ => {}
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            save = parts::button(ui, t, "Save", Btn::Primary, None, Some(&key_hint("Ctrl+Enter"))).clicked();
            cancel = parts::button(ui, t, "Cancel", Btn::Ghost, None, Some("Esc")).clicked();
            if ed.existing {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    delete = parts::button(ui, t, "Delete", Btn::Ghost, Some(Icon::Trash), None).clicked();
                });
            }
        });
        save |= ui.input(|i| i.key_pressed(egui::Key::Enter) && (i.modifiers.command || !ui.ctx().memory(|m| m.focused() == Some(egui::Id::unique("ed-note")))));
    });
    if save {
        app.save_editor();
    } else if delete {
        if e.existing {
            app.delete_entry(&e.group_id, &e.id);
        }
    } else if close || cancel {
        app.editor = None;
    }
}
