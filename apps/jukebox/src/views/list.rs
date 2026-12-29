use eframe::egui::{Align, Align2, CornerRadius, Id, Key, Layout, Pos2, Rect, Sense, Ui, pos2, vec2};

use super::{ROW_H, at, connect_hint, cover, field, hint, scroll_rows, track_row};
use crate::app::{App, RENAME_ID};
use crate::mixes::number;
use crate::model::{Cmd, LIKED, Track, kind, songs};
use crate::theme::parts::{self, Btn, Icon};
use crate::theme::{Theme, W};
use crate::{drops, fresh};

/// The liked songs, a playlist or an album.
pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, key: &str) {
    if !app.connected {
        return connect_hint(ui, t, app, "Connect Spotify to see your songs");
    }
    head(ui, t, app, key);
    if app.can_drop(key) {
        ui.add_space(8.0);
        let mut on = app.drops.is_on(key);
        let note = match on {
            true => "On. 3 early skips, and a song leaves it on Spotify too",
            false => "Off. When on, 3 early skips take a song out on Spotify too",
        };
        let w = ui.available_width() - 4.0;
        let note = parts::fit(ui.painter(), note, W::Medium, 11.0, w - 60.0);
        if soroi_desktop_report::switch_row(ui, t, &mut on, "Drop the songs I skip", &note, w) {
            app.toggle_drops(ui.ctx(), key);
        }
    }
    ui.add_space(14.0);
    let Some(l) = app.lists.get(key) else { return };
    let (have, loading, error) = (l.tracks.len(), l.loading, l.error.clone());
    if have == 0 {
        return match error {
            // Spotify's own playlists play, but the Web API does not list their songs.
            Some(_) if kind(key) == "playlist" => {
                hint(ui, t, "Spotify does not show these songs to other apps", "Press Play. They come in Up next")
            }
            Some(e) => hint(ui, t, "Cannot load the songs", &format!("{e}. Ctrl R tries again")),
            None if loading => hint(ui, t, "Loading\u{2026}", ""),
            None if key == fresh::KEY && app.looking.is_none() => {
                hint(ui, t, "No new songs yet", "Look for more finds songs next to your artists")
            }
            None if key == fresh::KEY => hint(ui, t, "Looking for songs\u{2026}", ""),
            None => hint(ui, t, "No songs here", ""),
        };
    }
    // The rows after the loaded ones are empty until their page arrives.
    let mix = number(key);
    let last = scroll_rows(ui, app, key, ROW_H, have, |ui, app, i| {
        let Some(x) = app.tracks().get(i).cloned() else { return };
        // A mix and its list have the same order.
        match mix.and_then(|m| app.mixes.list.get(m)?.songs.get(i)).map(|s| (s.score(), s.rests())) {
            Some((score, rests)) => scored_row(ui, t, app, i, &x, score, rests),
            None => track_row(ui, t, app, i, &x, false),
        }
    });
    app.load_more(key, last);
}

/// A song of a mix. A thin line under its score shows how safe its place is.
fn scored_row(ui: &mut Ui, t: &Theme, app: &mut App, i: usize, x: &Track, score: i32, rests: bool) {
    let row = Rect::from_min_size(ui.cursor().min, vec2(ui.available_width() - 4.0, ROW_H));
    ui.scope(|ui| {
        if rests {
            ui.set_opacity(0.5);
        }
        track_row(ui, t, app, i, x, false);
        let r = Rect::from_center_size(pos2(row.min.x + 20.0, row.center().y), vec2(26.0, 30.0));
        let color = match score {
            70.. => t.foam,
            35.. => t.subtle,
            _ => t.love,
        };
        let color = t.readable(color, t.surface);
        let p = ui.painter();
        let text = score.to_string();
        parts::text(p, r.center() - vec2(0.0, 5.0), Align2::CENTER_CENTER, &text, W::MonoMedium, 11.5, color);
        let line = Rect::from_min_size(pos2(r.min.x, r.max.y - 8.0), vec2(r.width(), 3.0));
        p.rect_filled(line, CornerRadius::same(2), t.hl_med);
        let full = Rect::from_min_size(line.min, vec2(line.width() * score as f32 / 100.0, 3.0));
        p.rect_filled(full, CornerRadius::same(2), color);
        let tip = match rests {
            true => format!("Score {score}. It rests, so the mix does not play it. X brings it back"),
            false => format!("Score {score}. It rests below 20. X takes it out now"),
        };
        if ui.interact(r, ui.scope_id().with(("score", i)), Sense::click()).on_hover_text(tip).clicked() {
            app.pick = Some(i);
        }
    });
}

fn head(ui: &mut Ui, t: &Theme, app: &mut App, key: &str) {
    let total = app.lists.get(key).map_or(0, |l| l.total);
    let c = app.collection(key).cloned().unwrap_or_default();
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 104.0), Sense::hover());
    let art = Rect::from_min_size(r.min, vec2(104.0, 104.0));
    let mix = number(key);
    let new = key == fresh::KEY;
    let left = drops::list(key).map(|l| app.collection(l).map_or("the playlist".into(), |c| c.name.clone()));
    if mix.is_some() || new || left.is_some() {
        super::mixes::covers(ui, t, app, key, art);
    } else if key == LIKED {
        ui.painter().rect_filled(art, CornerRadius::same(4), Theme::tint(t.foam, 0.16));
        parts::icon(ui.painter(), art.center(), Icon::Saved, 40.0, t.foam);
    } else {
        cover(ui, t, app, &c.art.large, art);
    }
    let x = art.max.x + 20.0;
    let p = ui.painter().clone();
    let w = r.max.x - x;
    let (resting, mine) = mix.and_then(|i| app.mixes.list.get(i)).map_or((0, ""), |m| (m.resting(), m.name.as_str()));
    let mine = mine.to_string();
    let name = match key {
        LIKED => "Liked songs",
        fresh::KEY => fresh::NAME,
        _ if left.is_some() => "Dropped songs",
        _ => mix.map_or(&c.name, |_| &mine),
    };
    if let Some(i) = mix.filter(|_| app.renaming.is_some()) {
        rename(ui, t, app, i, Rect::from_min_size(pos2(x, r.min.y), vec2(w.min(360.0), 34.0)));
    } else {
        heading(ui, t, name, pos2(x, r.min.y + 4.0), w);
    }
    let n = if total > 0 { total } else { c.count };
    let count = match (n, kind(key)) {
        (0, "playlist") => String::new(),
        (1, "show") => "1 episode".into(),
        (n, "show") => format!("{n} episodes"),
        _ => songs(n),
    };
    let sub = match mix {
        None if let Some(from) = &left => format!("They left {from}. X puts a song back in its old place"),
        None if new => match (&app.looking, &app.look_error) {
            (Some(text), _) => format!("{text}\u{2026}"),
            (_, Some(e)) => format!("The look stopped: {e}"),
            _ => {
                "L keeps a song, X takes it away. From public playlists with your artists and radios you played".into()
            }
        },
        Some(_) if resting > 0 => format!("{count} \u{b7} {resting} resting"),
        Some(_) => count,
        None if c.by.is_empty() => count,
        None if count.is_empty() => c.by.clone(),
        None => format!("{} \u{b7} {count}", c.by),
    };
    let sub = parts::fit(&p, &sub, W::Medium, 12.5, w);
    parts::text(&p, pos2(x, r.min.y + 36.0), Align2::LEFT_TOP, &sub, W::Medium, 12.5, t.muted);
    let wide = w > 380.0;
    let b = Rect::from_min_max(pos2(x, r.max.y - 34.0), pos2(r.max.x, r.max.y - 2.0));
    at(ui, b, "head", Layout::left_to_right(Align::Center), |ui| {
        if parts::button(ui, t, "Play", Btn::Primary, Some(Icon::Play), None).clicked() {
            app.play_all(key);
        }
        if let Some(i) = mix {
            let more = parts::button(ui, t, "Radio", Btn::Secondary, Some(Icon::Alike), wide.then_some("F"));
            let tip = "Plays a song of this mix, then songs like it. A song you like there goes to this mix";
            if more.on_hover_text(tip).clicked() {
                app.play_mix_radio(i);
            }
            if wide && parts::button(ui, t, "Rename", Btn::Secondary, None, None).clicked() {
                app.renaming = Some(mine.clone());
                ui.memory_mut(|m| m.request_focus(Id::unique(RENAME_ID)));
            }
        } else if parts::button(ui, t, "Shuffle", Btn::Secondary, Some(Icon::Shuffle), None).clicked() {
            app.send(Cmd::Shuffle(true));
            app.play_all(key);
        }
        if new && app.looking.is_none() {
            let more = parts::button(ui, t, "Look for more", Btn::Secondary, None, wide.then_some("Ctrl R"));
            if more.on_hover_text("Reads playlists that other people made with 10 more of your artists").clicked() {
                app.look_more();
            }
        }
        if app.can_keep(key) && w > 420.0 {
            let (label, ic) = if app.is_kept(key) { ("In the sidebar", Icon::Check) } else { ("Keep", Icon::List) };
            let tip = if app.is_kept(key) { "Takes it out of the sidebar" } else { "Shows it in the sidebar" };
            if parts::button(ui, t, label, Btn::Secondary, Some(ic), None).on_hover_text(tip).clicked() {
                app.toggle_kept(key);
            }
        }
        let gone = app.drops.from(key).count();
        if gone > 0 && parts::button(ui, t, &format!("{gone} dropped"), Btn::Secondary, None, None).clicked() {
            app.open_dropped(key);
        }
        back_button(ui, t, app, wide);
    });
}

pub(super) fn back_button(ui: &mut Ui, t: &Theme, app: &mut App, wide: bool) {
    if !app.back.is_empty()
        && parts::button(ui, t, "Back", Btn::Secondary, Some(Icon::Back), wide.then_some("Esc")).clicked()
    {
        app.go_back();
    }
}

pub(super) fn heading(ui: &mut Ui, t: &Theme, name: &str, at: Pos2, w: f32) {
    let short = parts::fit(ui.painter(), name, W::Bold, 22.0, w);
    let title = parts::text(ui.painter(), at, Align2::LEFT_TOP, &short, W::Bold, 22.0, t.text);
    if short != name {
        ui.interact(title, ui.scope_id().with("title"), Sense::hover()).on_hover_text(name);
    }
}

/// The field for a new name. Enter saves it, and Esc or a click somewhere else does not.
fn rename(ui: &mut Ui, t: &Theme, app: &mut App, i: usize, r: Rect) {
    let mut name = app.renaming.clone().unwrap_or_default();
    let resp = at(ui, r, "rename", Layout::left_to_right(Align::Center), |ui| {
        field(ui, t, r, Id::unique(RENAME_ID), &mut name, "Name", None, t.surface, false)
    });
    app.renaming = Some(name);
    if resp.lost_focus() {
        if ui.input(|i| i.key_pressed(Key::Enter)) {
            app.rename(i);
        }
        app.renaming = None;
    }
}
