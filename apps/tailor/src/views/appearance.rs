use eframe::egui::{Align2, Color32, CornerRadius, CursorIcon, Painter, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::{chosen, grid, notice, page_head, row, section};
use crate::app::App;
use crate::sys::gtk::{self, Scheme, Swatch};
use crate::sys::qt::{self, Style};
use crate::theme::parts;
use crate::theme::window::{self, Bar, Buttons, Side};
use crate::theme::{Theme, W, motion};
use crate::worker::Change;

/// Icons each icon theme shows in its tile.
const SAMPLE: [&str; 6] = ["folder", "user-home", "text-x-generic", "image-x-generic", "audio-x-generic", "utilities-terminal"];

pub fn show(ui: &mut Ui, t: &Theme, app: &mut App) {
    page_head(ui, t, "Appearance", "How GTK and Qt apps look. Open GTK apps change at once, Qt apps when they start.");
    let Some(s) = app.snap.clone() else { return };

    section(ui, t, "Style", None);
    row(ui, t, "Color scheme", "Apps that follow the system pick light or dark from this.", |ui| {
        for sc in Scheme::ALL {
            if parts::chip(ui, t, sc.label(), s.gtk.scheme == sc).clicked() && s.gtk.scheme != sc {
                app.change(|x| x.gtk.scheme = sc, Change::Gtk(gtk::Set::Scheme(sc)));
            }
        }
    });

    title_bar(ui, t);

    section(ui, t, "GTK theme", Some(&format!("{} installed", s.gtk_themes.len())));
    grid(ui, s.gtk_themes.len(), 180.0, 126.0, |ui, i, r| {
        let th = &s.gtk_themes[i];
        let on = th.name == s.gtk.theme;
        if theme_tile(ui, t, r, "gtk", &th.name, th.swatch, on) && !on {
            let name = th.name.clone();
            app.change(|x| x.gtk.theme = name.clone(), Change::Gtk(gtk::Set::Theme(name.clone())));
        }
    });

    section(ui, t, "Icons", Some(&format!("{} installed", s.icon_themes.len())));
    grid(ui, s.icon_themes.len(), 230.0, 96.0, |ui, i, r| {
        let th = &s.icon_themes[i];
        let on = th.name == s.gtk.icons;
        let (resp, hover) = tile_resp(ui, r, "icons", &th.name);
        let p = ui.painter().clone();
        p.rect_filled(r, CornerRadius::same(10), t.overlay);
        let n = SAMPLE.len() as f32;
        let step = ((r.width() - 28.0) / n).min(40.0);
        let x0 = r.center().x - step * n / 2.0 + step / 2.0;
        for (k, name) in SAMPLE.iter().enumerate() {
            let c = pos2(x0 + k as f32 * step, r.min.y + 34.0);
            let tex = app.icons.as_mut().and_then(|ic| ic.get(ui.ctx(), &th.name, name, 28.0));
            match tex {
                Some(tex) => {
                    p.image(tex.id(), Rect::from_center_size(c, vec2(28.0, 28.0)), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    p.rect_filled(Rect::from_center_size(c, vec2(22.0, 22.0)), CornerRadius::same(5), t.hl_low);
                }
            }
        }
        parts::text(&p, pos2(r.min.x + 14.0, r.max.y - 20.0), Align2::LEFT_CENTER, &th.label, W::SemiBold, 12.5, t.text);
        chosen(ui, t, r, on, hover);
        if resp.clicked() && !on {
            let name = th.name.clone();
            app.change(|x| x.gtk.icons = name.clone(), Change::Icons(name.clone()));
        }
    });

    section(ui, t, "Qt apps", None);
    row(ui, t, "Style", "Kvantum draws Qt apps with a theme below. Fusion is Qt's own plain style.", |ui| {
        for st in Style::ALL {
            if parts::chip(ui, t, st.label(), s.qt.style == st).clicked() && s.qt.style != st {
                app.change(|x| x.qt.style = st, Change::Qt(qt::Set::Style(st)));
            }
        }
    });
    let reads_qt6ct = s.qt.platform_theme.as_deref().is_some_and(|p| p == "qt6ct" || p == "qt5ct");
    if !reads_qt6ct && !app.demo {
        notice(ui, t, t.gold, "Qt apps in this session do not read qt6ct yet. They will after you log in again, because tailor.lua sets QT_QPA_PLATFORMTHEME=qt6ct.", None);
    }
    if s.qt.style == Style::Kvantum {
        if !s.qt.kvantum_installed {
            notice(ui, t, t.gold, "Kvantum is not installed. Install the kvantum package, or pick Fusion.", None);
        }
        section(ui, t, "Kvantum theme", Some(&format!("{} installed", s.kv_themes.len())));
        grid(ui, s.kv_themes.len(), 180.0, 126.0, |ui, i, r| {
            let th = &s.kv_themes[i];
            let on = th.name == s.qt.kvantum;
            if theme_tile(ui, t, r, "kv", &th.name, th.swatch, on) && !on {
                let name = th.name.clone();
                app.change(|x| x.qt.kvantum = name.clone(), Change::Qt(qt::Set::Kvantum(name.clone())));
            }
        });
    }
}

/// The title bar of every Soroi Desktop app. Saved in ~/.config/soroi-desktop/window, not in a draft.
fn title_bar(ui: &mut Ui, t: &Theme) {
    let ctx = ui.ctx().clone();
    let mut p = window::prefs(&ctx);
    let before = p;
    section(ui, t, "Title bar", Some("All Soroi apps"));
    row(ui, t, "Who draws it", "Automatic draws the Soroi bar on GNOME, KDE and X11 desktops, and none on tiling compositors.", |ui| {
        for (bar, label) in [(Bar::Auto, "Automatic"), (Bar::Own, "Soroi"), (Bar::System, "Desktop")] {
            if parts::chip(ui, t, label, p.bar == bar).clicked() {
                p.bar = bar;
            }
        }
    });
    if !window::own_bar(&p) {
        let s = if p.bar == Bar::System {
            "The desktop draws the title bar, so the button style below does not show."
        } else {
            "This desktop gives windows no title bar, so the button style below does not show. Pick Soroi to draw one anyway."
        };
        notice(ui, t, t.foam, s, None);
    }
    let left = p.side == Side::Left;
    grid(ui, Buttons::ALL.len(), 170.0, 84.0, |ui, i, r| {
        let b = Buttons::ALL[i];
        let on = p.buttons == b;
        let (resp, hover) = tile_resp(ui, r, "buttons", b.key());
        let pa = ui.painter().clone();
        pa.rect_filled(r, CornerRadius::same(10), t.overlay);
        let bar = Rect::from_min_size(r.min + vec2(10.0, 10.0), vec2(r.width() - 20.0, 34.0));
        pa.rect_filled(bar, CornerRadius::same(6), t.base);
        window::sample(&pa, t, b, bar, left);
        parts::text(&pa, pos2(r.min.x + 14.0, r.max.y - 20.0), Align2::LEFT_CENTER, b.label(), W::SemiBold, 12.5, t.text);
        chosen(ui, t, r, on, hover);
        if resp.clicked() {
            p.buttons = b;
        }
    });
    row(ui, t, "Buttons on the", "Same as GNOME follows the GNOME button layout setting, else right.", |ui| {
        for (side, label) in [(Side::Auto, "Same as GNOME"), (Side::Left, "Left"), (Side::Right, "Right")] {
            if parts::chip(ui, t, label, p.side == side).clicked() {
                p.side = side;
            }
        }
    });
    if p != before {
        window::set(&ctx, p);
    }
}

fn tile_resp(ui: &mut Ui, r: Rect, kind: &str, salt: &str) -> (eframe::egui::Response, f32) {
    let resp = ui.interact(r, ui.scope_id().with((kind, salt)), Sense::click()).on_hover_cursor(CursorIcon::PointingHand);
    let hover = motion::toggle(ui.ctx(), resp.id.with("hover"), resp.hovered());
    (resp, hover)
}

/// A theme tile: a small window in the theme's colors over its name. True when clicked.
pub fn theme_tile(ui: &mut Ui, t: &Theme, r: Rect, kind: &str, name: &str, sw: Option<Swatch>, on: bool) -> bool {
    let (resp, hover) = tile_resp(ui, r, kind, name);
    let p = ui.painter().clone();
    p.rect_filled(r, CornerRadius::same(10), t.overlay);
    let mock_r = Rect::from_min_max(r.min + vec2(10.0, 10.0), pos2(r.max.x - 10.0, r.max.y - 36.0));
    match sw {
        Some(sw) => mock(&p, mock_r, sw),
        None => {
            p.rect(mock_r, CornerRadius::same(6), t.hl_low, Stroke::new(1.0, t.hl_med), StrokeKind::Inside);
            parts::text(&p, mock_r.center(), Align2::CENTER_CENTER, "No preview", W::Medium, 11.0, t.muted);
        }
    }
    let mut job = eframe::egui::text::LayoutJob::single_section(name.to_string(), eframe::egui::TextFormat {
        font_id: crate::theme::font(W::SemiBold, 12.5),
        color: t.text,
        ..Default::default()
    });
    job.wrap = eframe::egui::text::TextWrapping::truncate_at_width(r.width() - 44.0);
    let g = p.layout_job(job);
    p.galley(pos2(r.min.x + 12.0, r.max.y - 18.0 - g.size().y / 2.0), g, t.text);
    if let Some(sw) = sw.filter(|_| !on) {
        let tag = if sw.dark() { "Dark" } else { "Light" };
        parts::text(&p, pos2(r.max.x - 12.0, r.max.y - 18.0), Align2::RIGHT_CENTER, tag, W::Medium, 10.5, t.muted);
    }
    chosen(ui, t, r, on, hover);
    resp.clicked()
}

fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

/// A tiny app window: header bar, sidebar, two text lines, a button and a switch.
fn mock(p: &Painter, r: Rect, sw: Swatch) {
    let (bg, fg, accent, view) = (rgb(sw.bg), rgb(sw.fg), rgb(sw.accent), rgb(sw.view));
    p.rect(r, CornerRadius::same(6), bg, Stroke::new(1.0, fg.gamma_multiply(0.12)), StrokeKind::Inside);
    let head = Rect::from_min_size(r.min, vec2(r.width(), 16.0));
    p.rect_filled(head, CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, view.lerp_to_gamma(fg, 0.04));
    for k in 0..3 {
        p.circle_filled(pos2(head.max.x - 10.0 - k as f32 * 9.0, head.center().y), 2.5, fg.gamma_multiply(0.35));
    }
    let side = Rect::from_min_max(pos2(r.min.x, head.max.y), pos2(r.min.x + r.width() * 0.3, r.max.y));
    p.rect_filled(side, CornerRadius { nw: 0, ne: 0, sw: 6, se: 0 }, view);
    for k in 0..3 {
        let y = side.min.y + 10.0 + k as f32 * 11.0;
        let c = if k == 0 { accent } else { fg.gamma_multiply(0.35) };
        p.rect_filled(Rect::from_min_size(pos2(side.min.x + 7.0, y), vec2(side.width() - 18.0, 4.0)), CornerRadius::same(2), c);
    }
    let x = side.max.x + 10.0;
    let w = r.max.x - x - 10.0;
    p.rect_filled(Rect::from_min_size(pos2(x, head.max.y + 10.0), vec2(w * 0.8, 5.0)), CornerRadius::same(2), fg.gamma_multiply(0.85));
    p.rect_filled(Rect::from_min_size(pos2(x, head.max.y + 21.0), vec2(w * 0.55, 4.0)), CornerRadius::same(2), fg.gamma_multiply(0.4));
    let by = r.max.y - 18.0;
    let btn = Rect::from_min_size(pos2(x, by), vec2((w * 0.42).min(54.0), 12.0));
    p.rect_filled(btn, CornerRadius::same(4), accent);
    let sw_r = Rect::from_min_size(pos2(btn.max.x + 8.0, by + 1.0), vec2(20.0, 10.0));
    p.rect_filled(sw_r, CornerRadius::same(5), accent.gamma_multiply(0.55));
    p.circle_filled(pos2(sw_r.max.x - 5.0, sw_r.center().y), 3.5, bg);
}
