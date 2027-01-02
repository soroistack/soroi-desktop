//! Where people write: a text field that shows the formatting while typing, files, and the lists that
//! open after "@" and ":".

use std::ops::Range;
use std::sync::Arc;

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Event, EventFilter, Galley, Id, Key, Modifiers, Order, Rect, ScrollArea, Sense,
    Stroke, StrokeKind, TextBuffer, TextEdit, Ui, UiBuilder, Vec2, pos2,
    text::{CCursor, CCursorRange, LayoutJob, TextFormat},
    vec2,
};

use crate::client::Client;
use crate::compose::{self, Composer, Prefix, Query, UploadState};
use crate::emoji;
use crate::files::size_label;
use crate::text::{self, Block, Kind, Style};
use crate::theme::{Theme, W, font, parts};
use crate::views::{Action, PickFor, body, mod_key, personal};

const LINE: f32 = 22.0;
const MAX_LINES: f32 = 9.0;
const BAR: f32 = 38.0;

pub fn field_id(key: &str) -> Id {
    Id::unique(("composer", key))
}

fn byte(text: &str, chars: usize) -> usize {
    text.char_indices().nth(chars).map_or(text.len(), |(i, _)| i)
}

/// The selection in bytes, from the state egui keeps for the field.
fn selection(ctx: &egui::Context, id: Id, text: &str) -> Range<usize> {
    let range = TextEdit::load_state(ctx, id).and_then(|s| s.cursor.char_range());
    let Some(r) = range else { return text.len()..text.len() };
    let (a, b) = (byte(text, r.primary.index.0), byte(text, r.secondary.index.0));
    a.min(b)..a.max(b)
}

pub fn has_selection(ctx: &egui::Context, key: &str) -> bool {
    let id = field_id(key);
    ctx.memory(|m| m.has_focus(id))
        && TextEdit::load_state(ctx, id)
            .and_then(|s| s.cursor.char_range())
            .is_some_and(|r| !r.is_empty())
}

fn select(ctx: &egui::Context, id: Id, text: &str, range: Range<usize>) {
    let at = |b: usize| CCursor::new(text[..b.min(text.len())].chars().count());
    let mut state = TextEdit::load_state(ctx, id).unwrap_or_default();
    state.cursor.set_char_range(Some(CCursorRange::two(at(range.start), at(range.end))));
    state.store(ctx, id);
}

/// Puts a word where the caret was, and goes on writing.
pub fn insert(ctx: &egui::Context, c: &mut Client, key: &str, word: &str) {
    let comp = c.composers.entry(key.to_string()).or_default();
    let sel = selection(ctx, field_id(key), &comp.text);
    comp.select = Some(compose::insert_word(&mut comp.text, sel, word));
    c.focus = Some(key.to_string());
}

/// The text with its marks still there, styled like the sent message.
fn highlight(ctx: &egui::Context, t: &Theme, c: &Client, s: &str, width: f32) -> LayoutJob {
    let plain = body::format(t, Style::default(), false, t.text);
    let faint = TextFormat {
        color: t.muted,
        ..plain.clone()
    };
    let mut runs: Vec<(Range<usize>, TextFormat)> = Vec::new();
    let mut line = |l: &text::Line| {
        runs.push((l.prefix.clone(), faint.clone()));
        for p in &l.pieces {
            let mut f = body::format(t, p.style, false, t.text);
            match p.kind {
                Kind::Markup => f = TextFormat { color: t.muted, ..f },
                Kind::Code(_) => f = body::format(t, p.style, true, t.readable(t.rose, t.surface)),
                Kind::Mention(_) => f.color = t.readable(t.iris, t.surface),
                _ if p.link.is_some() => f.color = t.readable(t.iris, t.surface),
                _ => {}
            }
            runs.push((p.range.clone(), f));
        }
    };
    let mut code = Vec::new();
    for b in text::parse(s) {
        match b {
            Block::Line(l) => line(&l),
            Block::Quote(lines) | Block::List { items: lines, .. } => lines.iter().for_each(&mut line),
            Block::Code { range, .. } => code.push(range),
        }
    }
    let mono = body::format(t, Style::default(), true, t.text);
    runs.extend(code.into_iter().map(|r| (r, mono.clone())));
    runs.sort_by_key(|r| r.0.start);

    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let mut at = 0;
    for (r, f) in runs {
        if r.start < at || r.is_empty() {
            continue;
        }
        if r.start > at {
            job.append(&s[at..r.start], 0.0, faint.clone());
        }
        for (run, is_emoji) in body::split(&s[r.clone()]) {
            if is_emoji {
                job.append(run, 0.0, body::emoji_format(ctx, run))
            } else {
                people(t, c, &mut job, run, f.clone())
            }
        }
        at = r.end;
    }
    if at < s.len() || s.is_empty() {
        job.append(&s[at..], 0.0, plain);
    }
    job
}

/// Adds text with "@Name" in color when a person has that name.
fn people(t: &Theme, c: &Client, job: &mut LayoutJob, s: &str, f: TextFormat) {
    let mut from = 0;
    for (i, _) in s.match_indices('@') {
        let name = c
            .members
            .iter()
            .map(|m| m.label())
            .filter(|n| !n.is_empty() && s[i + 1..].starts_with(n))
            .max_by_key(|n| n.len());
        if let Some(n) = name.filter(|_| i >= from) {
            job.append(&s[from..i], 0.0, f.clone());
            let end = i + 1 + n.len();
            job.append(
                &s[i..end],
                0.0,
                TextFormat {
                    color: t.readable(t.iris, t.surface),
                    ..f.clone()
                },
            );
            from = end;
        }
    }
    job.append(&s[from..], 0.0, f);
}

struct Suggestion {
    insert: String,
    label: String,
    note: String,
    /// The emoji, or None for a person.
    emoji: Option<String>,
    color: Color32,
}

fn suggestions(t: &Theme, c: &Client, q: &Query) -> Vec<Suggestion> {
    match q {
        Query::Person(part, _) => {
            let part = part.to_lowercase();
            let hit = |s: &str| s.to_lowercase().split_whitespace().any(|w| w.starts_with(&part)) || s.to_lowercase().starts_with(&part);
            c.members
                .iter()
                .filter(|m| m.id != c.me && (hit(m.label()) || hit(&m.email)))
                .take(6)
                .map(|m| Suggestion {
                    insert: format!("@{} ", m.label()),
                    label: m.shown().into(),
                    note: m.email.clone(),
                    emoji: None,
                    color: parts::person_color(t, &m.color),
                })
                .collect()
        }
        Query::Emoji(part, _) => emoji::search(part, &c.emojis, 6)
            .into_iter()
            .map(|e| Suggestion {
                insert: format!("{} ", e.emoji),
                label: e.label,
                note: String::new(),
                emoji: Some(e.emoji),
                color: t.text,
            })
            .collect(),
    }
}

/// Draws the composer at the bottom of `full` and returns where it starts.
pub fn show(ui: &mut Ui, t: &Theme, c: &mut Client, key: &str, hint: &str, full: Rect, actions: &mut Vec<Action>) -> f32 {
    let mut comp = c.composers.remove(key).unwrap_or_default();
    let top = draw(ui, t, c, &mut comp, key, hint, full, actions);
    c.composers.insert(key.to_string(), comp);
    top
}

#[allow(clippy::too_many_arguments)]
fn draw(ui: &mut Ui, t: &Theme, c: &mut Client, comp: &mut Composer, key: &str, hint: &str, full: Rect, actions: &mut Vec<Action>) -> f32 {
    let ctx = ui.ctx().clone();
    let id = field_id(key);
    if c.focus.as_deref() == Some(key) {
        ctx.memory_mut(|m| m.request_focus(id));
        c.focus = None;
    }
    let focused = ctx.memory(|m| m.has_focus(id));
    if let Some(r) = comp.select.take() {
        select(&ctx, id, &comp.text, r);
    }
    let mut sel = selection(&ctx, id, &comp.text);

    let query = compose::query(&comp.text, sel.start).filter(|_| focused && sel.is_empty());
    let word = query.as_ref().map(|q| format!("{q:?}")).unwrap_or_default();
    if word != comp.closed {
        comp.closed.clear();
    }
    let found = query
        .as_ref()
        .filter(|_| comp.closed.is_empty())
        .map_or(Vec::new(), |q| suggestions(t, c, q));
    if found.is_empty() {
        comp.index = 0;
    }
    comp.index = comp.index.min(found.len().saturating_sub(1));
    let mut chosen = None;
    if focused {
        chosen = keys(ui, c, comp, key, &found, &word, &mut sel, actions);
    }

    // Sizes first, so the box can grow up from the bottom.
    let outer = Rect::from_min_max(pos2(full.min.x + 20.0, full.min.y), pos2(full.max.x - 20.0, full.max.y - 16.0));
    let width = outer.width() - 32.0;
    let job = highlight(&ctx, t, c, &comp.text, width);
    let galley = ui.fonts_mut(|f| f.layout_job(job));
    let text_h = galley.size().y.clamp(LINE, LINE * MAX_LINES);
    let files_h = if comp.files.is_empty() { 0.0 } else { 42.0 };
    let head_h = match (&comp.editing, &comp.quote) {
        (Some(_), _) => 28.0,
        (None, Some(_)) => 46.0,
        (None, None) => 0.0,
    };
    let link_h = if comp.link.is_some() { 40.0 } else { 0.0 };
    let h = 12.0 + head_h + files_h + text_h + link_h + 4.0 + BAR;
    let frame = Rect::from_min_max(pos2(outer.min.x, outer.max.y - h), outer.max);
    let line = if focused { t.hl_high } else { t.hl_med };
    ui.painter()
        .rect(frame, CornerRadius::same(11), t.surface, Stroke::new(1.0, line), StrokeKind::Inside);
    let mut y = frame.min.y + 12.0;
    let left = frame.min.x + 16.0;

    if comp.editing.is_some() {
        let r = parts::text(
            ui.painter(),
            pos2(left, y + 7.0),
            Align2::LEFT_CENTER,
            "Editing a message",
            W::SemiBold,
            12.0,
            t.readable(t.iris, t.surface),
        );
        parts::text(
            ui.painter(),
            pos2(r.max.x + 10.0, y + 7.0),
            Align2::LEFT_CENTER,
            "Enter saves, Esc cancels",
            W::Regular,
            12.0,
            t.muted,
        );
        y += head_h;
    } else if let Some(q) = &comp.quote {
        let r = Rect::from_min_size(pos2(left, y - 2.0), vec2(width - 36.0, 36.0));
        personal::quote(ui, t, c, q, r, t.surface);
        let x = Rect::from_center_size(pos2(left + width - 12.0, r.center().y), Vec2::splat(26.0));
        let close = parts::quiet_icon(ui, t, id.with("quote"), x, parts::Icon::X);
        if close.on_hover_text("Write without the quote (Esc)").clicked() {
            comp.quote = None;
        }
        y += head_h;
    }
    if !comp.files.is_empty() {
        files(ui, t, comp, key, pos2(left, y), width);
        y += files_h;
    }

    let area = Rect::from_min_size(pos2(left, y), vec2(width, text_h));
    let mut u = ui.new_child(UiBuilder::new().max_rect(area));
    let mut layouter = |ui: &Ui, s: &dyn TextBuffer, w: f32| -> Arc<Galley> {
        let job = highlight(ui.ctx(), t, c, s.as_str(), w);
        ui.fonts_mut(|f| f.layout_job(job))
    };
    ScrollArea::vertical()
        .id_salt(("composer-scroll", key))
        .max_height(text_h)
        .show(&mut u, |ui| {
            let out = TextEdit::multiline(&mut comp.text)
                .id(id)
                .frame(egui::Frame::NONE)
                .margin(Vec2::ZERO)
                .desired_rows(1)
                .desired_width(width)
                .hint_text(egui::RichText::new(hint).font(font(W::Regular, 14.0)).color(t.muted))
                .event_filter(EventFilter {
                    horizontal_arrows: true,
                    vertical_arrows: true,
                    tab: !found.is_empty(),
                    escape: true,
                })
                .return_key(None)
                .layouter(&mut layouter)
                .show(ui);
            let mut at = 0;
            for (run, is_emoji) in body::split(out.galley.text()) {
                if is_emoji {
                    let r = out.galley.pos_from_cursor(CCursor::new(at)).translate(out.galley_pos.to_vec2());
                    body::picture(
                        ui,
                        t,
                        c,
                        run,
                        Rect::from_center_size(r.left_center() + vec2(10.0, 0.0), Vec2::splat(18.0)),
                    );
                }
                at += run.chars().count();
            }
            if out.response.gained_focus() {
                actions.push(Action::Writing);
            }
        });
    y += text_h;
    if comp.link.is_some() {
        link(ui, t, comp, key, pos2(left, y + 4.0), width);
    }
    toolbar(
        ui,
        t,
        c,
        comp,
        key,
        sel,
        Rect::from_min_max(pos2(frame.min.x, frame.max.y - BAR), frame.max),
        actions,
    );
    // A click anywhere in the box starts writing.
    if ui.interact(frame, id.with("box"), Sense::hover()).hovered()
        && ui.input(|i| i.pointer.primary_clicked())
        && ui
            .input(|i| i.pointer.interact_pos())
            .is_some_and(|p| p.y < frame.max.y - BAR && !area.contains(p))
        && comp.link.is_none()
        && comp.files.is_empty()
    {
        ctx.memory_mut(|m| m.request_focus(id));
    }

    if !found.is_empty() {
        let clicked = list(&ctx, t, c, comp, &found, frame);
        chosen = chosen.or(clicked);
    }
    if let (Some(i), Some(q)) = (chosen, query) {
        let at = match q {
            Query::Person(_, at) | Query::Emoji(_, at) => at,
        };
        let end = selection(&ctx, id, &comp.text).end;
        let word = &found[i].insert;
        comp.text.replace_range(at..end.max(at), word);
        comp.select = Some(at + word.len()..at + word.len());
        if let Some(e) = &found[i].emoji {
            c.used(e);
        }
        c.focus = Some(key.to_string());
        ctx.request_repaint();
    }
    frame.min.y - 8.0
}

/// The keys of the field, before the text edit sees them. Returns the picked suggestion.
#[allow(clippy::too_many_arguments)]
fn keys(
    ui: &Ui,
    c: &mut Client,
    comp: &mut Composer,
    key: &str,
    found: &[Suggestion],
    word: &str,
    sel: &mut Range<usize>,
    actions: &mut Vec<Action>,
) -> Option<usize> {
    let hit = |m: Modifiers, k: Key| ui.input_mut(|i| i.consume_key(m, k));
    if !found.is_empty() {
        let n = found.len();
        if hit(Modifiers::NONE, Key::ArrowDown) {
            comp.index = (comp.index + 1) % n;
        }
        if hit(Modifiers::NONE, Key::ArrowUp) {
            comp.index = (comp.index + n - 1) % n;
        }
        if hit(Modifiers::NONE, Key::Enter) || hit(Modifiers::NONE, Key::Tab) {
            return Some(comp.index);
        }
        if hit(Modifiers::NONE, Key::Escape) {
            comp.closed = word.to_string();
            return None;
        }
    }
    if comp.editing.is_some() && hit(Modifiers::NONE, Key::Escape) {
        comp.stop_editing();
        return None;
    }
    if comp.quote.is_some() && hit(Modifiers::NONE, Key::Escape) {
        comp.quote = None;
        return None;
    }
    if comp.text.is_empty() && hit(Modifiers::NONE, Key::ArrowUp) {
        actions.push(Action::Cursor(true));
        return None;
    }
    let extra = Modifiers::COMMAND | Modifiers::SHIFT;
    let alt = Modifiers::COMMAND | Modifiers::ALT;
    let s = &mut comp.text;
    let at = sel.clone();
    // The keys with Shift come first, because a shorter one matches them too.
    let new = if hit(extra, Key::X) {
        Some(compose::toggle_mark(s, at, "~~"))
    } else if hit(extra, Key::B) {
        Some(compose::toggle_prefix(s, at, Prefix::Quote))
    } else if hit(extra, Key::Num8) {
        Some(compose::toggle_prefix(s, at, Prefix::Bullets))
    } else if hit(extra, Key::Num7) {
        Some(compose::toggle_prefix(s, at, Prefix::Numbers))
    } else if hit(alt, Key::C) {
        Some(compose::toggle_block(s, at))
    } else if hit(Modifiers::COMMAND, Key::B) {
        Some(compose::toggle_mark(s, at, "**"))
    } else if hit(Modifiers::COMMAND, Key::I) {
        Some(compose::toggle_mark(s, at, "_"))
    } else if hit(Modifiers::COMMAND, Key::E) {
        Some(compose::toggle_mark(s, at, "`"))
    } else if hit(Modifiers::COMMAND, Key::K) {
        comp.link = Some((String::new(), at));
        return None;
    } else if hit(Modifiers::COMMAND, Key::Enter) {
        actions.push(Action::Send(key.to_string()));
        None
    } else if hit(Modifiers::SHIFT, Key::Enter) {
        Some(compose::new_line(s, at))
    } else if hit(Modifiers::NONE, Key::Enter) {
        if compose::in_block(s, at.start) {
            Some(compose::new_line(s, at))
        } else {
            actions.push(Action::Send(key.to_string()));
            None
        }
    } else {
        None
    };
    if let Some(r) = new {
        select(ui.ctx(), field_id(key), &comp.text, r.clone());
        *sel = r;
    }
    if hit(Modifiers::COMMAND, Key::U) {
        actions.push(Action::Attach(key.to_string()));
    }
    let pasted = ui.input(|i| {
        let v = i
            .events
            .iter()
            .any(|e| matches!(e, Event::Key { key: Key::V, pressed: true, modifiers, .. } if modifiers.command));
        v && !i.events.iter().any(|e| matches!(e, Event::Paste(_)))
    });
    if pasted {
        paste_image(c, key, comp);
    }
    None
}

/// Ctrl+V came without text, so the clipboard may hold a picture.
fn paste_image(c: &mut Client, key: &str, comp: &mut Composer) {
    let Ok(img) = arboard::Clipboard::new().and_then(|mut b| b.get_image()) else {
        return;
    };
    let mut bytes = Vec::new();
    let mut enc = png::Encoder::new(&mut bytes, img.width as u32, img.height as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    if enc.write_header().and_then(|mut w| w.write_image_data(&img.bytes)).is_ok() {
        // The client adds the file to the stored composer, and this one is out of the map while it draws.
        let Some(room) = c.room.clone() else { return };
        c.composers.insert(key.to_string(), std::mem::take(comp));
        c.attach(&room, key, "pasted.png".into(), bytes);
        *comp = c.composers.remove(key).unwrap_or_default();
    }
}

fn files(ui: &mut Ui, t: &Theme, comp: &mut Composer, key: &str, at: egui::Pos2, width: f32) {
    let mut x = at.x;
    let mut gone = None;
    for (i, f) in comp.files.iter().enumerate() {
        let name = parts::fit(ui.painter(), &f.name, W::Medium, 12.5, 170.0);
        let note = if matches!(f.state, UploadState::Uploading) {
            "Uploading…".to_string()
        } else {
            size_label(f.size)
        };
        let nw = parts::text_size(ui.painter(), &name, W::Medium, 12.5).x;
        let w = nw + parts::text_size(ui.painter(), &note, W::Regular, 11.5).x + 50.0;
        if x + w > at.x + width && i > 0 {
            let more = format!("+{}", comp.files.len() - i);
            parts::text(
                ui.painter(),
                pos2(x + 4.0, at.y + 15.0),
                Align2::LEFT_CENTER,
                &more,
                W::Medium,
                12.5,
                t.subtle,
            );
            break;
        }
        let r = Rect::from_min_size(pos2(x, at.y), vec2(w, 30.0));
        ui.painter().rect_filled(r, CornerRadius::same(8), t.overlay);
        parts::text(
            ui.painter(),
            pos2(x + 10.0, r.center().y),
            Align2::LEFT_CENTER,
            &name,
            W::Medium,
            12.5,
            t.text,
        );
        parts::text(
            ui.painter(),
            pos2(x + 18.0 + nw, r.center().y),
            Align2::LEFT_CENTER,
            &note,
            W::Regular,
            11.5,
            t.muted,
        );
        let close = Rect::from_center_size(pos2(r.max.x - 15.0, r.center().y), Vec2::splat(22.0));
        if parts::quiet_icon(ui, t, Id::unique(("drop-file", key, f.ticket)), close, parts::Icon::X)
            .on_hover_text("Remove")
            .clicked()
        {
            gone = Some(i);
        }
        x += w + 6.0;
    }
    if let Some(i) = gone {
        comp.files.remove(i);
    }
}

fn link(ui: &mut Ui, t: &Theme, comp: &mut Composer, key: &str, at: egui::Pos2, width: f32) {
    let Some((href, range)) = &mut comp.link else { return };
    let r = Rect::from_min_size(at, vec2(width.min(460.0), 32.0));
    ui.painter().rect_filled(r, CornerRadius::same(8), t.base);
    let mut u = ui.new_child(UiBuilder::new().max_rect(r.shrink2(vec2(12.0, 7.0))));
    let field = u.add(
        TextEdit::singleline(href)
            .id(Id::unique(("link", key)))
            .frame(egui::Frame::NONE)
            .margin(Vec2::ZERO)
            .font(font(W::Regular, 13.0))
            .hint_text("Paste the address and press Enter")
            .desired_width(f32::INFINITY),
    );
    let enter = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
    let away = field.lost_focus();
    let mut href = href.trim().to_string();
    let range = range.clone();
    if enter {
        if !href.is_empty() && !href.contains("://") {
            href = format!("https://{href}");
        }
        if text::is_link(&href) {
            comp.select = Some(compose::insert_link(&mut comp.text, range.clone(), &href));
        }
    }
    if away {
        comp.link = None;
        comp.select = comp.select.take().or(Some(range));
        ui.memory_mut(|m| m.request_focus(field_id(key)));
    } else {
        field.request_focus();
    }
}

#[allow(clippy::too_many_arguments)]
fn toolbar(
    ui: &mut Ui,
    t: &Theme,
    c: &mut Client,
    comp: &mut Composer,
    key: &str,
    sel: Range<usize>,
    bar: Rect,
    actions: &mut Vec<Action>,
) {
    use parts::Icon;
    let m = mod_key();
    let cy = bar.center().y - 1.0;
    let mut x = bar.min.x + 9.0;
    let mut button = |ui: &mut Ui, ic: Icon, tip: String| {
        let r = Rect::from_center_size(pos2(x + 14.0, cy), Vec2::splat(28.0));
        x += 29.0;
        (
            parts::quiet_icon(ui, t, Id::unique(("tool", key, ic as u8)), r, ic)
                .on_hover_text(tip)
                .clicked(),
            r,
        )
    };
    if button(ui, Icon::Clip, format!("Attach files ({m}+U)")).0 {
        actions.push(Action::Attach(key.to_string()));
    }
    let (emoji, at) = button(ui, Icon::Smile, "Emoji".into());
    if emoji {
        actions.push(Action::Pick(PickFor::Composer(key.to_string()), at));
    }
    let mut new = None;
    if button(ui, Icon::At, "Mention a person".into()).0 {
        new = Some(compose::insert_word(&mut comp.text, sel.clone(), "@"));
    }
    if bar.width() > 430.0 {
        let list = [
            (Icon::Link, format!("Link ({m}+K on selected text)")),
            (Icon::Code, format!("Code ({m}+E)")),
            (Icon::Block, format!("Code block ({m}+Alt+C)")),
            (Icon::Quote, format!("Quote ({m}+Shift+B)")),
            (Icon::Bullets, format!("List ({m}+Shift+8)")),
            (Icon::Numbers, format!("Numbered list ({m}+Shift+7)")),
        ];
        for (ic, tip) in list {
            if !button(ui, ic, tip).0 {
                continue;
            }
            let (s, sel) = (&mut comp.text, sel.clone());
            new = Some(match ic {
                Icon::Link => {
                    comp.link = Some((String::new(), sel));
                    return;
                }
                Icon::Code => compose::toggle_mark(s, sel, "`"),
                Icon::Block => compose::toggle_block(s, sel),
                Icon::Quote => compose::toggle_prefix(s, sel, Prefix::Quote),
                Icon::Bullets => compose::toggle_prefix(s, sel, Prefix::Bullets),
                _ => compose::toggle_prefix(s, sel, Prefix::Numbers),
            });
        }
    }
    if let Some(r) = new {
        comp.select = Some(r);
        c.focus = Some(key.to_string());
        ui.ctx().request_repaint();
    }

    let ready = !comp.is_empty() && !comp.uploading();
    let r = Rect::from_center_size(pos2(bar.max.x - 25.0, cy), vec2(34.0, 28.0));
    let resp = ui
        .interact(r, Id::unique(("send", key)), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let fill = if ready {
        t.iris.lerp_to_gamma(t.text, if resp.hovered() { 0.12 } else { 0.0 })
    } else {
        t.overlay
    };
    ui.painter().rect_filled(r, CornerRadius::same(8), fill);
    let ink = if ready { t.on_accent(fill) } else { t.muted };
    parts::icon(
        ui.painter(),
        r.center(),
        if comp.editing.is_some() { Icon::Check } else { Icon::Send },
        15.0,
        ink,
    );
    if resp.on_hover_text("Send (Enter). Shift+Enter makes a new line").clicked() {
        actions.push(Action::Send(key.to_string()));
        c.focus = Some(key.to_string());
    }
}

/// The people or emojis for the word at the caret, over the composer.
fn list(ctx: &egui::Context, t: &Theme, c: &Client, comp: &mut Composer, found: &[Suggestion], frame: Rect) -> Option<usize> {
    let mut clicked = None;
    let w = frame.width().min(340.0);
    let h = found.len() as f32 * 34.0 + 12.0;
    egui::Area::new(Id::unique("suggestions"))
        .order(Order::Foreground)
        .fixed_pos(pos2(frame.min.x, frame.min.y - h - 6.0))
        .show(ctx, |ui| {
            parts::float_frame(t).inner_margin(6).show(ui, |ui| {
                ui.set_width(w - 12.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (i, s) in found.iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(w - 12.0, 34.0), Sense::click());
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    if resp.hovered() && ui.input(|i| i.pointer.delta() != Vec2::ZERO) {
                        comp.index = i;
                    }
                    if comp.index == i {
                        ui.painter().rect_filled(r, CornerRadius::same(7), t.hl_med);
                    }
                    let img = Rect::from_center_size(pos2(r.min.x + 19.0, r.center().y), Vec2::splat(22.0));
                    match &s.emoji {
                        Some(e) => body::picture(ui, t, c, e, img.shrink(1.0)),
                        None => parts::avatar(ui.painter(), t, img, &s.label, s.color),
                    }
                    let label = parts::fit(ui.painter(), &s.label, W::Medium, 13.0, r.width() - 46.0);
                    let at = parts::text(
                        ui.painter(),
                        pos2(r.min.x + 38.0, r.center().y),
                        Align2::LEFT_CENTER,
                        &label,
                        W::Medium,
                        13.0,
                        t.text,
                    );
                    let note = parts::fit(ui.painter(), &s.note, W::Regular, 12.0, r.max.x - at.max.x - 18.0);
                    if note.len() > 6 {
                        parts::text(
                            ui.painter(),
                            pos2(at.max.x + 8.0, r.center().y),
                            Align2::LEFT_CENTER,
                            &note,
                            W::Regular,
                            12.0,
                            t.muted,
                        );
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
            });
        });
    clicked
}
