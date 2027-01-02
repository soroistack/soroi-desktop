//! One message: who, when, the text, files, reactions and the thread under it.

use chrono::{Local, TimeZone};
use eframe::egui::{Align2, CornerRadius, CursorIcon, Id, Rect, Sense, Shape, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use crate::api::ApiError;
use crate::backend::file_path;
use crate::client::{Client, Cursor, Pending};
use crate::files::size_label;
use crate::model::{Attachment, Message};
use crate::theme::{Theme, W, parts};
use crate::views::{Action, PickFor, body, personal};

pub const LEFT: f32 = 66.0;
const RIGHT: f32 = 22.0;
const AVATAR: f32 = 34.0;
const QUOTE: f32 = 36.0;

pub fn clock(at: i64) -> String {
    Local
        .timestamp_millis_opt(at)
        .single()
        .map_or(String::new(), |d| d.format("%H:%M").to_string())
}

/// "14:05" today, "Yesterday 14:05", else the date.
pub fn moment(at: i64) -> String {
    let Some(d) = Local.timestamp_millis_opt(at).single() else {
        return String::new();
    };
    match (Local::now().date_naive() - d.date_naive()).num_days() {
        0 => clock(at),
        1 => format!("Yesterday {}", clock(at)),
        _ => d.format("%-d %b %H:%M").to_string(),
    }
}

/// Where the pointer is, kept from the last frame so the buttons over a message do not flicker.
#[derive(Clone)]
struct Hover {
    id: String,
    bar: Rect,
}

/// Where the picked message is, for the emoji picker.
pub fn picked_rect() -> Id {
    Id::unique("picked-message")
}

pub struct Item<'a> {
    pub m: &'a Message,
    /// Right after another message of the same person, so without the name.
    pub compact: bool,
    pub in_thread: bool,
}

/// About how high `show` draws a message, without laying out its text.
pub fn guess(m: &Message, compact: bool, in_thread: bool, width: f32) -> f32 {
    let w = (width - LEFT - RIGHT).max(80.0);
    let letters = (w / 7.0) as usize;
    let text = |s: &str| s.lines().map(|l| (l.len() / letters + 1) as f32 * 22.0).sum::<f32>();
    let files = m.files.iter().map(|f| 6.0 + if f.is_image() { picture_size(f, w).y } else { 48.0 });
    let content = if m.deleted {
        22.0
    } else {
        m.quote.as_ref().map_or(0.0, |_| QUOTE + 6.0) + text(&m.body) + files.sum::<f32>() + if m.reactions.is_empty() { 0.0 } else { 32.0 }
    };
    let name = if compact || m.deleted { 0.0 } else { 20.0 };
    let thread = if m.replies > 0 && !in_thread { 32.0 } else { 0.0 };
    let gaps = if compact { 4.0 } else { 11.0 };
    gaps + name + content + thread
}

/// Draws a message over the whole width and returns the row's height.
pub fn show(ui: &mut Ui, t: &Theme, c: &Client, item: &Item, actions: &mut Vec<Action>) -> f32 {
    let Item { m, compact, in_thread } = *item;
    let key = Id::unique(("message", in_thread, &m.id));
    let top = ui.cursor().min;
    let width = ui.available_width();
    let x = top.x + LEFT;
    let w = (width - LEFT - RIGHT).max(80.0);
    let back = ui.painter().add(Shape::Noop);
    let mut y = top.y + if compact { 2.0 } else { 8.0 };

    if m.deleted {
        parts::text(
            ui.painter(),
            pos2(x, y + 11.0),
            Align2::LEFT_CENTER,
            "This message was deleted.",
            W::Regular,
            13.0,
            t.muted,
        );
        y += 22.0;
    } else {
        if !compact {
            let name = c.author(m);
            let color = c.member(&m.author).map_or(t.iris, |p| parts::person_color(t, &p.color));
            let color = if m.bot.is_some() { t.subtle } else { color };
            let face = Rect::from_min_size(pos2(top.x + 20.0, y + 1.0), Vec2::splat(AVATAR));
            parts::avatar(ui.painter(), t, face, &name, color);
            let r = parts::text(
                ui.painter(),
                pos2(x, y + 9.0),
                Align2::LEFT_CENTER,
                &name,
                W::SemiBold,
                14.0,
                t.text,
            );
            let mut nx = r.max.x + 8.0;
            if m.bot.is_some() {
                let r = parts::text(
                    ui.painter(),
                    pos2(nx, y + 9.5),
                    Align2::LEFT_CENTER,
                    "App",
                    W::Medium,
                    11.0,
                    t.muted,
                );
                nx = r.max.x + 8.0;
            }
            let when = match &m.via {
                Some(via) => format!("{} via {via}", clock(m.at)),
                None => clock(m.at),
            };
            parts::text(
                ui.painter(),
                pos2(nx, y + 9.5),
                Align2::LEFT_CENTER,
                &when,
                W::Regular,
                11.5,
                t.muted,
            );
            y += 20.0;
        }
        y += quote(ui, t, c, m, pos2(x, y), w);
        if !m.body.trim().is_empty() {
            y += body::show(ui, t, c, key, &m.body, m.edited, pos2(x, y), w, actions);
        }
        y += files(ui, t, c, key, &m.files, pos2(x, y), w, actions);
        if !m.reactions.is_empty() {
            y += reactions(ui, t, c, m, key, pos2(x, y + 4.0), w, actions) + 4.0;
        }
    }
    if m.replies > 0 && !in_thread {
        let label = if m.replies == 1 {
            "1 reply".to_string()
        } else {
            format!("{} replies", m.replies)
        };
        let tw = parts::text_size(ui.painter(), &label, W::SemiBold, 12.5).x;
        let last = format!("Last {}", moment(m.last_reply_at));
        let lw = parts::text_size(ui.painter(), &last, W::Regular, 11.5).x;
        let r = Rect::from_min_size(pos2(x - 8.0, y + 4.0), vec2(tw + lw + 26.0, 26.0));
        let resp = ui
            .interact(r, key.with("thread"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        if resp.hovered() {
            ui.painter().rect_filled(r, CornerRadius::same(7), t.hl_med);
        }
        parts::text(
            ui.painter(),
            pos2(x, r.center().y),
            Align2::LEFT_CENTER,
            &label,
            W::SemiBold,
            12.5,
            t.readable(t.iris, t.base),
        );
        parts::text(
            ui.painter(),
            pos2(x + tw + 10.0, r.center().y),
            Align2::LEFT_CENTER,
            &last,
            W::Regular,
            11.5,
            t.muted,
        );
        if resp.clicked() {
            actions.push(Action::Thread(m.id.clone()));
        }
        y += 32.0;
    }
    y += if compact { 2.0 } else { 3.0 };

    let rect = Rect::from_min_max(top, pos2(top.x + width, y));
    let picked = c.cursor.as_ref()
        == Some(&Cursor {
            thread: in_thread,
            id: m.id.clone(),
        });
    let store = Id::unique("hover-message");
    let kept: Option<Hover> = ui.data(|d| d.get_temp(store));
    let pointer = ui.input(|i| i.pointer.hover_pos()).filter(|_| ui.ui_contains_pointer());
    let on_bar = kept.as_ref().filter(|h| pointer.is_some_and(|p| h.bar.contains(p)));
    let hovered = match on_bar {
        Some(h) => h.id == m.id,
        None => pointer.is_some_and(|p| rect.contains(p)),
    };
    if picked || hovered {
        let fill = if picked {
            Theme::tint(t.iris, 0.12)
        } else {
            t.hl_low.gamma_multiply(0.7)
        };
        ui.painter().set(back, Shape::rect_filled(rect, 0.0, fill));
    }
    if picked {
        ui.painter()
            .rect_filled(Rect::from_min_size(rect.min, vec2(3.0, rect.height())), 0.0, t.iris);
    }
    if compact && hovered {
        parts::text(
            ui.painter(),
            pos2(x - 12.0, top.y + 13.0),
            Align2::RIGHT_CENTER,
            &clock(m.at),
            W::Regular,
            11.0,
            t.muted,
        );
    }
    if (picked || hovered) && !m.deleted {
        let bar = buttons(ui, t, c, m, in_thread, rect, actions);
        if picked {
            ui.data_mut(|d| d.insert_temp(picked_rect(), bar));
        }
        if hovered {
            ui.data_mut(|d| d.insert_temp(store, Hover { id: m.id.clone(), bar }));
        }
    }
    let h = rect.height();
    ui.allocate_exact_size(vec2(width, h), Sense::hover());
    h
}

fn quote(ui: &Ui, t: &Theme, c: &Client, m: &Message, at: eframe::egui::Pos2, width: f32) -> f32 {
    let Some(q) = &m.quote else { return 0.0 };
    let rect = Rect::from_min_size(at + vec2(0.0, 2.0), vec2(width.min(520.0), QUOTE));
    personal::quote(ui, t, c, q, rect, t.base);
    QUOTE + 6.0
}

/// The small buttons on the message under the pointer.
fn buttons(ui: &mut Ui, t: &Theme, c: &Client, m: &Message, in_thread: bool, row: Rect, actions: &mut Vec<Action>) -> Rect {
    use parts::Icon;
    let mine = m.author == c.me && m.bot.is_none();
    let mut list: Vec<(Icon, &str)> = Vec::new();
    if c.can_write() {
        list.push((Icon::Smile, "React (R)"));
    }
    if c.space.personal() {
        if c.can_write() {
            list.push((Icon::Reply, "Reply (T)"));
        }
    } else if !in_thread {
        list.push((Icon::Reply, "Reply in thread (T)"));
    }
    list.push((Icon::Copy, "Copy text (C)"));
    if mine {
        list.push((Icon::Pencil, "Edit (E)"));
    }
    if c.can_delete(m) {
        list.push((Icon::Trash, "Delete (Del)"));
    }
    let size = 28.0;
    let w = list.len() as f32 * size + 6.0;
    let bar = Rect::from_min_size(pos2(row.max.x - w - 16.0, row.min.y - 6.0), vec2(w, size + 4.0));
    ui.painter().rect(
        bar,
        CornerRadius::same(9),
        t.overlay,
        Stroke::new(1.0, t.hl_med),
        StrokeKind::Inside,
    );
    for (i, (ic, tip)) in list.into_iter().enumerate() {
        let r = Rect::from_min_size(bar.min + vec2(3.0 + i as f32 * size, 2.0), Vec2::splat(size)).shrink(1.0);
        let id = Id::unique(("message-button", in_thread, &m.id, i));
        if !parts::quiet_icon(ui, t, id, r, ic).on_hover_text(tip).clicked() {
            continue;
        }
        actions.push(match ic {
            Icon::Smile => Action::Pick(PickFor::Message(m.id.clone()), bar),
            Icon::Reply if c.space.personal() => Action::Quote(m.id.clone()),
            Icon::Reply => Action::Thread(m.id.clone()),
            Icon::Copy => Action::Copy(m.id.clone()),
            Icon::Pencil => Action::Edit(m.id.clone()),
            _ => Action::Delete(m.id.clone()),
        });
    }
    bar
}

/// The drawn size of a picture. The message has its size, so rows do not jump when it loads.
fn picture_size(f: &Attachment, width: f32) -> Vec2 {
    let (w, h) = (f.width.unwrap_or(320) as f32, f.height.unwrap_or(200) as f32);
    let k = (width.min(440.0) / w.max(1.0)).min(300.0 / h.max(1.0)).min(1.0);
    vec2((w * k).max(48.0), (h * k).max(48.0))
}

#[allow(clippy::too_many_arguments)]
fn files(
    ui: &mut Ui,
    t: &Theme,
    c: &Client,
    key: Id,
    list: &[Attachment],
    at: eframe::egui::Pos2,
    width: f32,
    actions: &mut Vec<Action>,
) -> f32 {
    let mut y = at.y;
    let images: Vec<&Attachment> = list.iter().filter(|f| f.is_image()).collect();
    for (i, f) in images.iter().enumerate() {
        y += 6.0;
        let path = file_path(&f.id);
        if c.pictures.failed(&path) {
            y += file(ui, t, key.with(("image", i)), f, pos2(at.x, y), width, actions);
            continue;
        }
        let r = Rect::from_min_size(pos2(at.x, y), picture_size(f, width));
        let resp = ui
            .interact(r, key.with(("image", i)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        ui.painter().rect_filled(r, CornerRadius::same(8), t.surface);
        if ui.is_rect_visible(r)
            && let Some(tex) = c.pictures.get(&path)
        {
            eframe::egui::Image::new((tex.id(), r.size())).corner_radius(8).paint_at(ui, r);
        }
        ui.painter()
            .rect_stroke(r, CornerRadius::same(8), Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
        if resp.on_hover_text(&f.name).clicked() {
            actions.push(Action::Show(images.iter().map(|f| (*f).clone()).collect(), i));
        }
        y += r.height();
    }
    for (i, f) in list.iter().filter(|f| !f.is_image()).enumerate() {
        y += 6.0;
        y += file(ui, t, key.with(("file", i)), f, pos2(at.x, y), width, actions);
    }
    if y > at.y { y + 2.0 - at.y } else { 0.0 }
}

fn file(ui: &mut Ui, t: &Theme, id: Id, f: &Attachment, at: eframe::egui::Pos2, width: f32, actions: &mut Vec<Action>) -> f32 {
    let r = Rect::from_min_size(at, vec2(width.min(340.0), 48.0));
    let resp = ui.interact(r, id, Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let fill = if resp.hovered() { t.overlay } else { t.surface };
    ui.painter().rect_filled(r, CornerRadius::same(9), fill);
    parts::icon(
        ui.painter(),
        pos2(r.min.x + 22.0, r.center().y),
        parts::Icon::Page,
        19.0,
        t.readable(t.foam, fill),
    );
    let name = parts::fit(ui.painter(), &f.name, W::Medium, 13.0, r.width() - 90.0);
    parts::text(
        ui.painter(),
        r.min + vec2(42.0, 17.0),
        Align2::LEFT_CENTER,
        &name,
        W::Medium,
        13.0,
        t.text,
    );
    parts::text(
        ui.painter(),
        r.min + vec2(42.0, 33.0),
        Align2::LEFT_CENTER,
        &size_label(f.size),
        W::Regular,
        11.5,
        t.muted,
    );
    let save = Rect::from_center_size(pos2(r.max.x - 24.0, r.center().y), Vec2::splat(28.0));
    if parts::quiet_icon(ui, t, id.with("save"), save, parts::Icon::Download)
        .on_hover_text("Save to Downloads")
        .clicked()
    {
        actions.push(Action::File(f.clone(), true));
    } else if resp.clicked() {
        actions.push(Action::File(f.clone(), false));
    }
    48.0
}

#[allow(clippy::too_many_arguments)]
fn reactions(
    ui: &mut Ui,
    t: &Theme,
    c: &Client,
    m: &Message,
    key: Id,
    at: eframe::egui::Pos2,
    width: f32,
    actions: &mut Vec<Action>,
) -> f32 {
    let (mut x, mut y) = (at.x, at.y);
    for r in &m.reactions {
        let mine = r.users.contains(&c.me);
        let count = r.users.len().to_string();
        let w = 38.0 + parts::text_size(ui.painter(), &count, W::Medium, 12.0).x;
        if x + w > at.x + width {
            x = at.x;
            y += 30.0;
        }
        let rect = Rect::from_min_size(pos2(x, y), vec2(w, 26.0));
        let resp = ui
            .interact(rect, key.with(("reaction", &r.emoji)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let fill = if mine { Theme::tint(t.iris, 0.18) } else { t.surface };
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(13),
            if resp.hovered() { fill.lerp_to_gamma(t.hl_high, 0.4) } else { fill },
        );
        let img = Rect::from_center_size(pos2(rect.min.x + 17.0, rect.center().y), Vec2::splat(17.0));
        body::picture(ui, t, c, &r.emoji, img);
        let ink = if mine { t.readable(t.iris, t.base) } else { t.subtle };
        parts::text(
            ui.painter(),
            pos2(rect.min.x + 29.0, rect.center().y),
            Align2::LEFT_CENTER,
            &count,
            W::Medium,
            12.0,
            ink,
        );
        let names: Vec<String> = r.users.iter().map(|u| if *u == c.me { "You".into() } else { c.name(u) }).collect();
        if resp.on_hover_text(names.join(", ")).clicked() && c.can_write() {
            actions.push(Action::React(m.id.clone(), r.emoji.clone()));
        }
        x += w + 6.0;
    }
    y - at.y + 28.0
}

/// A sent message that waits for the server.
pub fn pending(ui: &mut Ui, t: &Theme, c: &Client, p: &Pending, compact: bool, actions: &mut Vec<Action>) {
    let mut m = Message {
        id: p.out.id.clone(),
        author: c.me.clone(),
        body: p.out.body.clone(),
        at: p.at,
        files: p.files.clone(),
        quote: p.quote.clone(),
        ..Default::default()
    };
    let note = match &p.failed {
        None => "Sending…".to_string(),
        Some(ApiError::Network(_)) => "Not sent yet. It goes out when the connection is back.".to_string(),
        Some(e) => format!("Not sent. {e}"),
    };
    // The mark-up of a pending message has names, not ids. The server turns them into mentions.
    m.deleted = false;
    ui.scope(|ui| {
        ui.set_opacity(if p.failed.is_some() { 1.0 } else { 0.55 });
        let top = ui.cursor().min;
        let x = top.x + LEFT;
        let w = ui.available_width() - LEFT - RIGHT;
        let key = Id::unique(("pending", &m.id));
        let mut y = top.y + if compact { 2.0 } else { 8.0 };
        if !compact {
            let name = c.name(&c.me);
            let color = c.member(&c.me).map_or(t.iris, |p| parts::person_color(t, &p.color));
            parts::avatar(
                ui.painter(),
                t,
                Rect::from_min_size(pos2(top.x + 20.0, y + 1.0), Vec2::splat(AVATAR)),
                &name,
                color,
            );
            parts::text(
                ui.painter(),
                pos2(x, y + 9.0),
                Align2::LEFT_CENTER,
                &name,
                W::SemiBold,
                14.0,
                t.text,
            );
            y += 20.0;
        }
        y += quote(ui, t, c, &m, pos2(x, y), w);
        if !m.body.is_empty() {
            y += body::show(ui, t, c, key, &m.body, false, pos2(x, y), w, actions);
        }
        y += files(ui, t, c, key, &m.files, pos2(x, y), w, actions);
        // A quick answer never shows the note, so the list does not blink.
        if p.failed.is_some() || crate::model::now_ms() - p.at > 1500 {
            let color = if p.failed.is_some() { t.readable(t.love, t.base) } else { t.muted };
            let r = parts::text(ui.painter(), pos2(x, y + 9.0), Align2::LEFT_CENTER, &note, W::Medium, 12.0, color);
            if p.failed.is_some() {
                let r = Rect::from_min_size(pos2(r.max.x + 10.0, y), vec2(44.0, 19.0));
                let resp = ui
                    .interact(r, key.with("retry"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                parts::text(
                    ui.painter(),
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    "Retry",
                    W::SemiBold,
                    12.0,
                    t.readable(t.iris, t.base),
                );
                if resp.clicked() {
                    actions.push(Action::Retry(m.id.clone()));
                }
                let r = Rect::from_min_size(pos2(r.max.x + 6.0, y), vec2(56.0, 19.0));
                let resp = ui
                    .interact(r, key.with("discard"), Sense::click())
                    .on_hover_cursor(CursorIcon::PointingHand);
                parts::text(
                    ui.painter(),
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    "Discard",
                    W::SemiBold,
                    12.0,
                    t.subtle,
                );
                if resp.clicked() {
                    actions.push(Action::Discard(m.id.clone()));
                }
            }
            y += 20.0;
        }
        ui.allocate_exact_size(vec2(ui.available_width(), y + 3.0 - top.y), Sense::hover());
    });
}
