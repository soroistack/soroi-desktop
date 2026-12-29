use eframe::egui::{self, Align2, CornerRadius, Id, Margin, Order, Sense, pos2, vec2};

use crate::app::App;
use crate::theme::parts;
use crate::theme::{Theme, W};

const GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Player",
        &[
            ("Space", "Play or pause"),
            ("N  B", "Next, previous"),
            ("\u{2190} \u{2192}", "Back or forward 5 seconds, 30 with Shift"),
            ("-  +", "Volume"),
            ("M", "Mute"),
            ("S  R", "Shuffle, repeat"),
            ("D", "Pick the device"),
        ],
    ),
    (
        "Songs",
        &[
            ("\u{2191} \u{2193}  J K", "Select a song"),
            ("Enter", "Play it, or skip to it in the queue"),
            ("Shift Enter", "On Home and Mixes: play it without opening it"),
            ("Q", "Add it to the queue"),
            ("L", "Save it to the liked songs, or remove it"),
            ("F", "Radio: play it, then songs like it"),
            ("G  H", "Go to its artist, its album"),
            ("X", "In a mix: take it out, or bring it back"),
            ("X", "In New for you: take it away for good"),
            ("X", "In Dropped songs: put it back"),
            ("A", "In a search: songs, albums, artists\u{2026}"),
            ("A", "On Now playing: up next, or played"),
            ("Esc", "Back"),
        ],
    ),
    (
        "Go to",
        &[
            ("Ctrl 1  2", "Home, Now playing"),
            ("/  Ctrl F", "Search"),
            ("P", "A playlist"),
            ("Ctrl 4  5", "Liked songs, Mixes"),
            ("Ctrl 6", "Settings"),
            ("Tab", "The next button"),
            ("Ctrl R", "Load the page again"),
            ("?  F1", "These shortcuts"),
        ],
    ),
];

pub fn overlay(ctx: &egui::Context, t: &Theme, app: &mut App) {
    if !app.show_keys {
        return;
    }
    let screen = ctx.content_rect();
    egui::Area::new(Id::unique("keys-shade")).order(Order::Middle).fixed_pos(screen.min).show(ctx, |ui| {
        let (r, resp) = ui.allocate_exact_size(screen.size(), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::ZERO, t.shade(110));
        if resp.clicked() {
            app.show_keys = false;
        }
    });
    // Two columns when they fit: the player and the pages on the left, the songs on the right.
    let wide = screen.width() > 800.0;
    let columns: &[&[usize]] = if wide { &[&[0, 2], &[1]] } else { &[&[0, 1, 2]] };
    let (col, gap) = (340.0, 30.0);
    let w = columns.len() as f32 * (col + gap) - gap;
    let tall = |g: &[usize]| g.iter().map(|&i| 30.0 + GROUPS[i].1.len() as f32 * 21.0).sum::<f32>();
    let h = columns.iter().map(|g| tall(g)).fold(0.0, f32::max);
    let area = egui::Area::new(Id::unique("keys")).order(Order::Foreground);
    area.anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        parts::float_frame(t).inner_margin(Margin::same(22)).show(ui, |ui| {
            let p = ui.painter().clone();
            let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
            parts::text(&p, r.left_center(), Align2::LEFT_CENTER, "Keyboard shortcuts", W::Bold, 15.0, t.text);
            parts::text(&p, r.right_center(), Align2::RIGHT_CENTER, "Esc", W::MonoMedium, 11.0, t.muted);
            let (body, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
            for (n, groups) in columns.iter().enumerate() {
                let x = body.min.x + n as f32 * (col + gap);
                let mut y = body.min.y;
                for &g in *groups {
                    let (group, keys) = GROUPS[g];
                    parts::text(&p, pos2(x, y + 20.0), Align2::LEFT_CENTER, group, W::Bold, 12.0, t.subtle);
                    y += 30.0;
                    for (k, what) in keys {
                        let c = y + 10.5;
                        parts::text(&p, pos2(x, c), Align2::LEFT_CENTER, k, W::MonoMedium, 11.5, t.iris);
                        parts::text(&p, pos2(x + 90.0, c), Align2::LEFT_CENTER, what, W::Medium, 12.0, t.text);
                        y += 21.0;
                    }
                }
            }
        });
    });
}
