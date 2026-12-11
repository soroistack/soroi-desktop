//! The side panels: tracks, playlist and info. They slide in from the right on a darker tone.
//! Each panel is a list of rows, so the mouse and the keyboard use the same model.

use eframe::egui::{
    self, Align2, Color32, CornerRadius, CursorIcon, Id, Rect, ScrollArea, Sense, Ui, UiBuilder, pos2, vec2,
};

use crate::app::{App, Panel};
use crate::fmt;
use crate::keys::HELP;
use crate::player::Kind;
use crate::theme::parts::{self, Icon};
use crate::theme::{Theme, W, motion};

pub const WIDTH: f32 = 340.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Track(Kind, Option<i64>),
    AddSub,
    Play(usize),
    SubDelay(f64),
    SubScale(f64),
    AudioDelay(f64),
    Speed(f64),
    Autoplay,
    Theme,
    Crash,
    Bug,
}

pub enum Row {
    Header(String),
    Item { icon: Option<Icon>, label: String, detail: String, selected: bool, progress: Option<f32>, act: Act },
    Stepper { label: &'static str, value: String, minus: Act, plus: Act },
    Switch { label: &'static str, note: &'static str, on: bool, act: Act },
    Fact { label: String, value: String },
}

impl Row {
    pub fn selectable(&self) -> bool {
        matches!(self, Row::Item { .. } | Row::Stepper { .. } | Row::Switch { .. })
    }

    pub fn action(&self) -> Option<Act> {
        match self {
            Row::Item { act, .. } | Row::Switch { act, .. } => Some(*act),
            _ => None,
        }
    }

    pub fn steps(&self) -> Option<(Act, Act)> {
        match self {
            Row::Stepper { minus, plus, .. } => Some((*minus, *plus)),
            _ => None,
        }
    }

    fn height(&self) -> f32 {
        match self {
            Row::Header(_) => 36.0,
            Row::Item { .. } => 46.0,
            Row::Stepper { .. } => 40.0,
            Row::Switch { .. } => 46.0,
            Row::Fact { .. } => 24.0,
        }
    }
}

fn title(p: Panel) -> &'static str {
    match p {
        Panel::Tracks => "Tracks",
        Panel::Playlist => "Playlist",
        Panel::Info => "Info",
    }
}

pub fn rows(app: &App) -> Vec<Row> {
    let Some(panel) = app.panel.or(app.last_panel()) else { return Vec::new() };
    let Some(p) = &app.player else { return Vec::new() };
    let s = &p.status;
    let mut v = Vec::new();
    match panel {
        Panel::Tracks => {
            v.push(Row::Header("Audio".into()));
            let audio: Vec<_> = p.tracks(Kind::Audio).collect();
            if audio.is_empty() {
                v.push(Row::Fact { label: "No sound".into(), value: String::new() });
            }
            for t in audio {
                v.push(Row::Item {
                    icon: None,
                    label: t.label(),
                    detail: t.detail(),
                    selected: t.selected,
                    progress: None,
                    act: Act::Track(Kind::Audio, Some(t.id)),
                });
            }
            v.push(Row::Header("Subtitles".into()));
            let subs: Vec<_> = p.tracks(Kind::Sub).collect();
            let none = !subs.iter().any(|t| t.selected);
            v.push(Row::Item {
                icon: None,
                label: "Off".into(),
                detail: String::new(),
                selected: none,
                progress: None,
                act: Act::Track(Kind::Sub, None),
            });
            for t in subs {
                v.push(Row::Item {
                    icon: None,
                    label: t.label(),
                    detail: t.detail(),
                    selected: t.selected,
                    progress: None,
                    act: Act::Track(Kind::Sub, Some(t.id)),
                });
            }
            v.push(Row::Item {
                icon: Some(Icon::Plus),
                label: "Add a subtitle file…".into(),
                detail: "Or drop .srt or .ass on the window".into(),
                selected: false,
                progress: None,
                act: Act::AddSub,
            });
            v.push(Row::Header("Timing and size".into()));
            v.push(Row::Stepper {
                label: "Subtitle delay",
                value: fmt::offset(s.sub_delay),
                minus: Act::SubDelay(-0.1),
                plus: Act::SubDelay(0.1),
            });
            v.push(Row::Stepper {
                label: "Subtitle size",
                value: format!("{:.0} %", s.sub_scale * 100.0),
                minus: Act::SubScale(-0.1),
                plus: Act::SubScale(0.1),
            });
            v.push(Row::Stepper {
                label: "Audio delay",
                value: fmt::offset(s.audio_delay),
                minus: Act::AudioDelay(-0.1),
                plus: Act::AudioDelay(0.1),
            });
            v.push(Row::Stepper {
                label: "Speed",
                value: fmt::speed(s.speed),
                minus: Act::Speed(1.0 / 1.1),
                plus: Act::Speed(1.1),
            });
        }
        Panel::Playlist => {
            for (i, src) in app.playlist.items.iter().enumerate() {
                let e = app.history.get(src);
                let detail = match e {
                    Some(e) if e.finished() => "Watched".to_string(),
                    Some(e) if e.resume().is_some() && e.dur > 0.0 => format!("{} left", fmt::time(e.dur - e.pos)),
                    Some(e) if e.dur > 0.0 => fmt::time(e.dur),
                    _ if fmt::is_url(src) => fmt::place(src),
                    _ => String::new(),
                };
                let progress = e.map(|e| e.progress()).filter(|f| *f > 0.0 && i != app.playlist.index);
                v.push(Row::Item {
                    icon: Some(if i == app.playlist.index { Icon::Play } else { kind_icon(src) }),
                    label: e.map(|e| e.name()).unwrap_or_else(|| fmt::name(src)),
                    detail,
                    selected: i == app.playlist.index,
                    progress,
                    act: Act::Play(i),
                });
            }
        }
        Panel::Info => {
            if let Some(src) = &app.loaded {
                v.push(Row::Header(fmt::name(src)));
                v.push(Row::Fact { label: "Place".into(), value: fmt::place(src) });
            }
            for (k, val) in p.info() {
                v.push(Row::Fact { label: k.into(), value: val });
            }
            v.push(Row::Header("Settings".into()));
            v.push(Row::Switch {
                label: "Play the next file",
                note: "When one ends, the next in the folder starts",
                on: app.settings.autoplay,
                act: Act::Autoplay,
            });
            v.push(Row::Item {
                icon: None,
                label: "Theme".into(),
                detail: app.theme_label().into(),
                selected: false,
                progress: None,
                act: Act::Theme,
            });
            v.push(Row::Switch {
                label: "Send crash reports",
                note: if app.settings.crash_reports {
                    "After a crash, the next start sends it"
                } else {
                    "Nothing is sent by itself"
                },
                on: app.settings.crash_reports,
                act: Act::Crash,
            });
            v.push(Row::Item {
                icon: None,
                label: "Report a bug".into(),
                detail: "Tell the Soroi team what went wrong".into(),
                selected: false,
                progress: None,
                act: Act::Bug,
            });
            v.push(Row::Header("Keys".into()));
            for (k, what) in HELP {
                v.push(Row::Fact { label: (*k).into(), value: (*what).into() });
            }
        }
    }
    v
}

pub fn kind_icon(src: &str) -> Icon {
    if fmt::is_url(src) {
        Icon::Link
    } else if crate::playlist::AUDIO.iter().any(|e| src.to_ascii_lowercase().ends_with(&format!(".{e}"))) {
        Icon::Music
    } else {
        Icon::Film
    }
}

pub fn act(app: &mut App, ctx: &egui::Context, a: Act) {
    match a {
        Act::Track(kind, id) => {
            if let Some(p) = &mut app.player {
                p.set_track(kind, id);
                if kind == Kind::Sub && id.is_some() {
                    p.set_sub_visible(true);
                }
                p.read_tracks();
            }
        }
        Act::AddSub => app.pick_subtitle(ctx),
        Act::Play(i) => app.play(i),
        Act::SubDelay(by) => app.nudge_sub_delay(by),
        Act::SubScale(by) => app.nudge_sub_scale(by),
        Act::AudioDelay(by) => app.nudge_audio_delay(by),
        Act::Speed(f) => {
            let v = app.player.as_ref().map(|p| p.status.speed).unwrap_or(1.0) * f;
            app.set_speed(v);
        }
        Act::Autoplay => app.toggle_autoplay(),
        Act::Theme => app.cycle_theme(),
        Act::Crash => {
            app.settings.crash_reports = !app.settings.crash_reports;
            soroi_desktop_report::set_enabled(app.settings.crash_reports);
            app.settings.save();
        }
        Act::Bug => app.bug.open(),
    }
}

/// The row the keyboard is on: the remembered one, or the first that can be picked.
fn cursor(app: &App, rows: &[Row]) -> Option<usize> {
    if rows.get(app.panel_sel).is_some_and(Row::selectable) {
        return Some(app.panel_sel);
    }
    rows.iter().position(Row::selectable)
}

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App, area: Rect, k: f32) {
    let Some(panel) = app.panel.or(app.last_panel()) else { return };
    let ctx = ui.ctx().clone();
    let x = area.right() - WIDTH * ease(k);
    let rect = Rect::from_min_size(pos2(x, area.top()), vec2(WIDTH, area.height()));
    let bg = if t.dark { t.base.lerp_to_gamma(Color32::BLACK, 0.35) } else { t.overlay };
    let p = ui.painter().clone();
    p.rect_filled(rect, CornerRadius::ZERO, bg.gamma_multiply(0.97));
    // Clicks on empty parts of the panel must not pause the video under it.
    ui.interact(rect, Id::unique("panel-bg"), Sense::click());

    parts::text(
        &p,
        pos2(rect.left() + 22.0, rect.top() + 30.0),
        Align2::LEFT_CENTER,
        title(panel),
        W::SemiBold,
        16.0,
        t.text,
    );
    if panel == Panel::Playlist {
        let n = format!("{}", app.playlist.items.len());
        let w = parts::text_size(&p, title(panel), W::SemiBold, 16.0).x;
        parts::text(
            &p,
            pos2(rect.left() + 30.0 + w, rect.top() + 30.0),
            Align2::LEFT_CENTER,
            &n,
            W::Medium,
            13.0,
            t.muted,
        );
    }
    let close = Rect::from_center_size(pos2(rect.right() - 30.0, rect.top() + 30.0), vec2(26.0, 26.0));
    if parts::small_button(ui, t, Id::unique("panel-close"), close, Icon::Close).clicked() {
        app.panel = None;
    }

    let rows = rows(app);
    let sel = cursor(app, &rows);
    let scroll = app.panel_moved();
    let body = Rect::from_min_max(
        pos2(rect.left() + 10.0, rect.top() + 56.0),
        pos2(rect.right() - 10.0, rect.bottom() - 10.0),
    );
    let mut clicked: Option<Act> = None;
    let mut picked: Option<usize> = None;
    ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
        ScrollArea::vertical().id_salt(("panel", title(panel))).auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 2.0);
            for (i, row) in rows.iter().enumerate() {
                let (r, resp) = ui.allocate_exact_size(vec2(body.width(), row.height()), Sense::click());
                let on_cursor = sel == Some(i) && app.panel.is_some();
                if on_cursor && scroll {
                    ui.scroll_to_rect(r, None);
                }
                if let Some(a) = draw_row(ui, t, row, r, &resp, on_cursor, i) {
                    clicked = Some(a);
                    picked = Some(i);
                }
            }
        });
    });
    if let Some(i) = picked {
        app.panel_sel = i;
    }
    if let Some(a) = clicked {
        act(app, &ctx, a);
    }
}

fn ease(k: f32) -> f32 {
    1.0 - (1.0 - k).powi(3)
}

fn draw_row(
    ui: &mut Ui,
    t: &Theme,
    row: &Row,
    r: Rect,
    resp: &egui::Response,
    on_cursor: bool,
    i: usize,
) -> Option<Act> {
    let p = ui.painter().clone();
    let pickable = row.selectable() && row.steps().is_none();
    let resp = if pickable { resp.clone().on_hover_cursor(CursorIcon::PointingHand) } else { resp.clone() };
    let hover = motion::toggle(ui.ctx(), Id::unique(("row-hover", i)), (resp.hovered() && pickable) || on_cursor);
    match row {
        Row::Header(s) => {
            let s = parts::fit(&p, s, W::SemiBold, 11.0, r.width() - 24.0);
            parts::text(
                &p,
                pos2(r.left() + 12.0, r.bottom() - 11.0),
                Align2::LEFT_CENTER,
                &s.to_uppercase(),
                W::SemiBold,
                11.0,
                t.muted,
            );
            None
        }
        Row::Fact { label, value } => {
            let lw = 112.0;
            let label = parts::fit(&p, label, W::Medium, 12.0, lw - 8.0);
            parts::text(
                &p,
                pos2(r.left() + 12.0, r.center().y),
                Align2::LEFT_CENTER,
                &label,
                W::Medium,
                12.0,
                t.subtle,
            );
            let value = parts::fit(&p, value, W::Medium, 12.0, r.width() - lw - 20.0);
            parts::text(
                &p,
                pos2(r.left() + 12.0 + lw, r.center().y),
                Align2::LEFT_CENTER,
                &value,
                W::Medium,
                12.0,
                t.text,
            );
            None
        }
        Row::Item { icon, label, detail, selected, progress, act } => {
            p.rect_filled(r, CornerRadius::same(8), parts::row_fill(t, hover, *selected));
            let mut x = r.left() + 12.0;
            if let Some(ic) = icon {
                let c = if *selected { t.iris } else { t.subtle };
                parts::icon(&p, pos2(x + 7.0, r.center().y), *ic, 14.0, c);
                x += 26.0;
            }
            let right = if *selected && icon.is_none() { 34.0 } else { 14.0 };
            let max = r.right() - x - right;
            let two = !detail.is_empty();
            let ly = if two { r.center().y - 8.0 } else { r.center().y };
            let label = parts::fit(&p, label, W::SemiBold, 13.0, max);
            parts::text(&p, pos2(x, ly), Align2::LEFT_CENTER, &label, W::SemiBold, 13.0, t.text);
            if two {
                let d = parts::fit(&p, detail, W::Medium, 11.0, max);
                parts::text(&p, pos2(x, r.center().y + 9.0), Align2::LEFT_CENTER, &d, W::Medium, 11.0, t.muted);
            }
            if *selected && icon.is_none() {
                p.circle_filled(pos2(r.right() - 18.0, r.center().y), 4.0, t.iris);
            }
            if let Some(f) = progress {
                let bar = Rect::from_min_size(pos2(x, r.bottom() - 4.0), vec2((r.right() - 14.0 - x) * f, 2.0));
                p.rect_filled(bar, CornerRadius::same(1), t.iris.gamma_multiply(0.8));
            }
            resp.clicked().then_some(*act)
        }
        Row::Switch { label, note, on, act } => {
            p.rect_filled(r, CornerRadius::same(8), parts::row_fill(t, hover, false));
            parts::text(
                &p,
                pos2(r.left() + 12.0, r.center().y - 8.0),
                Align2::LEFT_CENTER,
                label,
                W::SemiBold,
                13.0,
                t.text,
            );
            parts::text(
                &p,
                pos2(r.left() + 12.0, r.center().y + 9.0),
                Align2::LEFT_CENTER,
                note,
                W::Medium,
                11.0,
                t.muted,
            );
            let k = motion::toggle(ui.ctx(), Id::unique(("switch", i)), *on);
            parts::switch(&p, t, pos2(r.right() - 28.0, r.center().y), k);
            resp.clicked().then_some(*act)
        }
        Row::Stepper { label, value, minus, plus } => {
            p.rect_filled(r, CornerRadius::same(8), parts::row_fill(t, hover, false));
            parts::text(&p, pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, label, W::SemiBold, 13.0, t.text);
            let plus_r = Rect::from_center_size(pos2(r.right() - 22.0, r.center().y), vec2(24.0, 24.0));
            let minus_r = Rect::from_center_size(pos2(r.right() - 112.0, r.center().y), vec2(24.0, 24.0));
            parts::text(
                &p,
                pos2(r.right() - 67.0, r.center().y),
                Align2::CENTER_CENTER,
                value,
                W::MonoMedium,
                12.0,
                t.text,
            );
            let m = parts::small_button(ui, t, Id::unique(("minus", i)), minus_r, Icon::Minus).clicked();
            let pl = parts::small_button(ui, t, Id::unique(("plus", i)), plus_r, Icon::Plus).clicked();
            if m {
                Some(*minus)
            } else if pl {
                Some(*plus)
            } else {
                None
            }
        }
    }
}
