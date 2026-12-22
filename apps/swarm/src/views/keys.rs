use eframe::egui::{self, Align2, CornerRadius, Id, Margin, Order, ScrollArea, Sense, pos2, vec2};

use crate::app::App;
use crate::theme::parts;
use crate::theme::{Theme, W, layout};

pub const GROUPS: &[(&str, &[(&str, &str)])] = &[
    (
        "Everywhere",
        &[
            ("Ctrl 1  2  3", "Downloads, Search, Settings"),
            ("Ctrl Tab", "Next page"),
            ("Ctrl F  /", "Search"),
            ("Ctrl L", "Add a magnet link or torrent URL"),
            ("Ctrl V", "Add the magnet link on the clipboard"),
            ("?  F1", "These shortcuts"),
        ],
    ),
    (
        "Downloads",
        &[
            ("\u{2191} \u{2193}  J K", "Select a torrent"),
            ("Home  End", "First, last torrent"),
            ("Enter  P", "Play"),
            ("Space", "Pause or resume"),
            ("Shift Space", "Pause all, or resume all"),
            ("O", "Open the folder"),
            ("C", "Copy the magnet link"),
            ("Delete", "Remove: Enter keeps files, D deletes"),
            ("F", "Next filter: All, Downloading, Done"),
            ("Esc", "Clear the selection"),
        ],
    ),
    (
        "Search",
        &[
            ("\u{2193}", "From the search field to the results"),
            ("\u{2191} \u{2193}  J K", "Select a result"),
            ("Enter  D", "Download"),
            ("P  Shift Enter", "Play while it downloads"),
            ("Esc  /", "Back to the search field"),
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
    // Two columns: Everywhere and Search on the left, Downloads on the right. A narrow window has one.
    let gap = 30.0;
    let one = screen.width() < 820.0;
    let col = if one { layout::dialog_width(ctx, 360.0) } else { 360.0 };
    let w = if one { col } else { col * 2.0 + gap };
    let rows = |g: &[usize]| g.iter().map(|&i| 30.0 + GROUPS[i].1.len() as f32 * 21.0).sum::<f32>();
    let h = if one { rows(&[0, 1, 2]) } else { rows(&[0, 2]).max(rows(&[1])) };
    let columns: &[(f32, &[usize])] = if one { &[(0.0, &[0, 1, 2])] } else { &[(0.0, &[0, 2]), (col + gap, &[1])] };
    egui::Area::new(Id::unique("keys")).order(Order::Foreground).anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(
        ctx,
        |ui| {
            parts::float_frame(t).inner_margin(Margin::same(22)).show(ui, |ui| {
                let p = ui.painter().clone();
                let (r, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
                parts::text(&p, r.left_center(), Align2::LEFT_CENTER, "Keyboard shortcuts", W::Bold, 15.0, t.text);
                parts::text(&p, r.right_center(), Align2::RIGHT_CENTER, "Esc", W::MonoMedium, 11.0, t.muted);
                ScrollArea::vertical().max_height(screen.height() - 120.0).show(ui, |ui| {
                    let p = ui.painter().clone();
                    let (body, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
                    for &(dx, groups) in columns {
                        let x = body.min.x + dx;
                        let mut y = body.min.y;
                        for &g in groups {
                            let (group, keys) = GROUPS[g];
                            y += 10.0;
                            parts::text(&p, pos2(x, y + 10.0), Align2::LEFT_CENTER, group, W::Bold, 12.0, t.subtle);
                            y += 20.0;
                            for (k, what) in keys {
                                let c = y + 10.5;
                                parts::text(&p, pos2(x, c), Align2::LEFT_CENTER, k, W::MonoMedium, 11.5, t.iris);
                                let what = parts::fit(&p, what, W::Medium, 12.0, col - 110.0);
                                let at = pos2(x + 110.0, c);
                                parts::text(&p, at, Align2::LEFT_CENTER, &what, W::Medium, 12.0, t.text);
                                y += 21.0;
                            }
                        }
                    }
                });
            });
        },
    );
}
