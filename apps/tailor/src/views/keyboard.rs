use eframe::egui::{self, Align2, CornerRadius, Id, Rect, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2};

use super::{page_head, para, row, section};
use crate::app::{App, Popup};
use crate::sys::hypr::Input;
use crate::sys::xkb::{self, Layout};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W, font, layout};
use crate::worker::Change;

/// Applies new input settings everywhere: the snapshot, Hyprland and tailor.lua.
pub fn set_input(app: &mut App, edit: impl FnOnce(&mut Input)) {
    let Some(s) = &app.snap else { return };
    let mut next = s.input.clone();
    edit(&mut next);
    if next == s.input {
        return;
    }
    let c = Change::Input(next.clone());
    app.change(|x| x.input = next, c);
}

pub fn set_layouts(app: &mut App, list: &[Layout]) {
    let (l, v) = xkb::join(list);
    set_input(app, |i| {
        i.kb_layout = l;
        i.kb_variant = v;
    });
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Keyboard", "Layouts and typing. Changes apply to every keyboard at once.");
    let Some(s) = app.snap.clone() else { return };
    let layouts = xkb::split(&s.input.kb_layout, &s.input.kb_variant);

    section(ui, t, "Layouts", Some(if layouts.len() > 1 { "The first one is used at login" } else { "" }));
    let mut action: Option<(usize, i32)> = None;
    for (i, l) in layouts.iter().enumerate() {
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::hover());
        let p = ui.painter().clone();
        p.rect_filled(r, CornerRadius::same(8), t.overlay);
        let num = Rect::from_center_size(pos2(r.min.x + 24.0, r.center().y), vec2(24.0, 24.0));
        p.rect_filled(num, CornerRadius::same(6), if i == 0 { Theme::tint(t.iris, 0.18) } else { t.hl_low });
        parts::text(&p, num.center(), Align2::CENTER_CENTER, &(i + 1).to_string(), W::MonoMedium, 11.5, if i == 0 { t.iris } else { t.subtle });
        let name = s.xkb.label(&l.layout, &l.variant);
        let code = if l.variant.is_empty() { l.layout.clone() } else { format!("{}:{}", l.layout, l.variant) };
        let tools = Rect::from_min_max(pos2(r.max.x - 110.0, r.min.y), r.max);
        let x = num.max.x + 14.0;
        let code_w = parts::text_size(&p, &code, W::MonoMedium, 11.0).x + 26.0;
        let g = layout::cut(&p, &name, W::SemiBold, 13.0, t.text, tools.min.x - code_w - x);
        let n = Align2::LEFT_CENTER.anchor_size(pos2(x, r.center().y), g.size());
        p.galley(n.min, g, t.text);
        parts::tag(&p, t, pos2(n.max.x + 10.0, r.center().y), &code, t.foam, true);
        ui.scope_builder(UiBuilder::new().max_rect(tools).layout(egui::Layout::right_to_left(egui::Align::Center)), |ui| {
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 4.0;
            if layouts.len() > 1 && parts::small_icon_button(ui, t, Icon::X, false, 28.0).on_hover_text("Remove").clicked() {
                action = Some((i, 0));
            }
            if i + 1 < layouts.len() && parts::small_icon_button(ui, t, Icon::Down, false, 28.0).on_hover_text("Move down").clicked() {
                action = Some((i, 1));
            }
            if i > 0 && parts::small_icon_button(ui, t, Icon::Up, false, 28.0).on_hover_text("Move up").clicked() {
                action = Some((i, -1));
            }
        });
        ui.add_space(6.0);
    }
    if let Some((i, dir)) = action {
        let mut next = layouts.clone();
        match dir {
            0 => {
                next.remove(i);
            }
            d => next.swap(i, (i as i32 + d) as usize),
        }
        set_layouts(app, &next);
    }
    ui.add_space(2.0);
    let open = app.popup.as_ref().is_some_and(|(p, _)| *p == Popup::Layout);
    let add = parts::button(ui, t, "Add a layout", if open { Btn::Primary } else { Btn::Secondary }, Some(Icon::Plus));
    if add.clicked() {
        app.open_popup(Popup::Layout, add.rect);
    }

    section(ui, t, "Keys", None);
    let options = s.input.kb_options.clone();
    for (label, note, group) in [
        ("Switch layout", "Keys that move to the next layout.", &xkb::SWITCH[..]),
        ("Caps Lock", "What the Caps Lock key does.", &xkb::CAPS[..]),
        ("Compose key", "Hold it, then type two keys for a letter like é or ß.", &xkb::COMPOSE[..]),
    ] {
        let current = xkb::pick(&options, group);
        row(ui, t, label, note, |ui| {
            for (key, name) in group {
                if parts::chip(ui, t, name, current == *key).clicked() && current != *key {
                    let next = xkb::with_option(&options, group, key);
                    set_input(app, |i| i.kb_options = next);
                }
            }
        });
    }

    section(ui, t, "Typing", None);
    row(ui, t, "Repeat delay", "How long to hold a key before it repeats.", |ui| {
        let id = Id::unique("repeat-delay");
        let v = parts::slider(ui, t, id, 300.0, s.input.repeat_delay as f32, parts::Span(150.0, 1000.0, 25.0), None);
        value_label(ui, t, &format!("{} ms", v.value as i64));
        if v.changed
            && let Some(x) = &mut app.snap
        {
            x.input.repeat_delay = v.value as i64;
        }
        if v.released {
            force_save(app);
        }
    });
    row(ui, t, "Repeat rate", "How fast a held key repeats.", |ui| {
        let id = Id::unique("repeat-rate");
        let v = parts::slider(ui, t, id, 300.0, s.input.repeat_rate as f32, parts::Span(10.0, 60.0, 1.0), None);
        value_label(ui, t, &format!("{} per s", v.value as i64));
        if v.changed
            && let Some(x) = &mut app.snap
        {
            x.input.repeat_rate = v.value as i64;
        }
        if v.released {
            force_save(app);
        }
    });
    para(ui, t, "Type here to try the layout and the repeat speed:");
    let mut text = ui.data_mut(|d| d.get_temp::<String>(Id::unique("kb-test")).unwrap_or_default());
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 38.0), Sense::hover());
    let focused = ui.ctx().memory(|m| m.has_focus(Id::unique("kb-test-edit")));
    ui.painter().rect(r, CornerRadius::same(8), t.base, Stroke::new(if focused { 1.5 } else { 1.0 }, if focused { t.iris } else { t.hl_med }), StrokeKind::Inside);
    let edit = TextEdit::singleline(&mut text)
        .id(Id::unique("kb-test-edit"))
        .frame(egui::Frame::NONE)
        .font(font(W::Medium, 13.0))
        .text_color(t.text)
        .hint_text(egui::RichText::new("Test typing").font(font(W::Medium, 13.0)).color(t.muted))
        .desired_width(r.width() - 24.0);
    ui.put(r.shrink2(vec2(12.0, 8.0)), edit);
    ui.data_mut(|d| d.insert_temp(Id::unique("kb-test"), text));
}

pub fn value_label(ui: &mut Ui, t: &Theme, s: &str) {
    let (r, _) = ui.allocate_exact_size(vec2(84.0, 28.0), Sense::hover());
    parts::text(ui.painter(), pos2(r.min.x + 6.0, r.center().y), Align2::LEFT_CENTER, s, W::MonoMedium, 12.0, t.subtle);
}

/// Saves the input settings the snapshot already holds, after a slider drag.
pub fn force_save(app: &mut App) {
    let Some(s) = &app.snap else { return };
    let c = Change::Input(s.input.clone());
    app.change(|_| {}, c);
}
