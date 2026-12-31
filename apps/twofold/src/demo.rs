//! A made-up review with one change of each kind: pages, a picture and a small game that really plays.

use std::path::PathBuf;

use eframe::egui::{self, Color32, CornerRadius, Key, Pos2, Rect, Stroke, Vec2, pos2, vec2};
use serde_json::json;

use crate::review::Review;

const FILES: [(&str, &[u8]); 3] = [
    ("cafe.html", include_bytes!("../assets/demo/cafe.html")),
    ("poster-before.png", include_bytes!("../assets/demo/poster-before.png")),
    ("poster-after.png", include_bytes!("../assets/demo/poster-after.png")),
];

pub fn review() -> Result<Review, String> {
    let dir = dirs::cache_dir().ok_or("there is no home folder")?.join("twofold").join("demo");
    let fail = |e| format!("cannot write {}: {e}", dir.display());
    std::fs::create_dir_all(&dir).map_err(fail)?;
    for (name, bytes) in FILES {
        std::fs::write(dir.join(name), bytes).map_err(fail)?;
    }
    let page = format!("file://{}/cafe.html", dir.display());
    let program = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("twofold"));
    let game = |side: &str| json!({ "run": format!("exec '{}' --demo-game {side}", program.display()) });
    let pages = |path: &str| (json!({ "url": format!("{page}{path}") }), json!({ "url": format!("{page}?new{path}") }));
    let (before, after) = pages("");
    let review = json!({
        "title": "Café Tamm, autumn update",
        "items": [
            {
                "title": "Ordering ahead is a real button",
                "description": "It was a link that people missed. Click it on both sides.",
                "before": before, "after": after, "selector": "#order",
            },
            {
                "title": "Opening hours on the front page",
                "description": "They were only on Google Maps.",
                "before": false, "after": after, "selector": "#hours",
            },
            {
                "title": "The menu fits on a phone",
                "description": "The prices were outside of the screen.",
                "before": before, "after": after, "selector": "#menu", "width": 390,
            },
            {
                "title": "The poster has a date and a warmer sun",
                "description": "No place is marked here. Twofold found the differences itself.",
                "before": "poster-before.png", "after": "poster-after.png",
            },
            {
                "title": "The jump reaches the star",
                "description": "Click a game, then use the arrow keys and Space. Both games get your keys.",
                "before": game("before"), "after": game("after"),
                "size": [1000, 760],
                "region": { "x": 716, "y": 236, "width": 88, "height": 88, "label": "Get this star" },
            },
        ],
    });
    let file = dir.join("review.json");
    std::fs::write(&file, review.to_string()).map_err(fail)?;
    Review::load(&file)
}

const GROUND: f32 = 640.0;
const SIZE: f32 = 52.0;
const STAR: Pos2 = pos2(760.0, 280.0);
/// Left edge, top and width.
const LEDGES: [(f32, f32, f32); 3] = [(0.0, GROUND, 1000.0), (420.0, 520.0, 160.0), (640.0, 340.0, 240.0)];

struct Game {
    jump: f32,
    at: Pos2,
    speed: Vec2,
    stands: bool,
    won: bool,
}

/// The jump of the old version is too low for the ledge of the star.
pub fn game(new: bool) -> Result<(), String> {
    let game = Game {
        jump: if new { 900.0 } else { 700.0 },
        at: pos2(180.0, GROUND),
        speed: Vec2::ZERO,
        stands: true,
        won: false,
    };
    let viewport = egui::ViewportBuilder::default().with_title("Star jump").with_inner_size([1000.0, 760.0]);
    let native = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native("Star jump", native, Box::new(move |_| Ok(Box::new(game)))).map_err(|e| e.to_string())
}

impl Game {
    fn step(&mut self, ctx: &egui::Context) {
        let dt = ctx.input(|i| i.stable_dt).min(0.03);
        let (left, right, jump) =
            ctx.input(|i| (i.key_down(Key::ArrowLeft), i.key_down(Key::ArrowRight), i.key_down(Key::Space)));
        self.speed.x = (f32::from(right) - f32::from(left)) * 330.0;
        if jump && self.stands {
            self.speed.y = -self.jump;
        }
        self.speed.y += 1900.0 * dt;
        let next = self.at + self.speed * dt;
        // A ledge holds only what comes from above.
        let ledge = LEDGES.iter().find(|(x, y, w)| {
            next.x > *x && next.x < x + w && self.at.y <= y + 0.5 && next.y >= *y && self.speed.y >= 0.0
        });
        self.at = pos2(next.x.clamp(SIZE / 2.0, 1000.0 - SIZE / 2.0), ledge.map_or(next.y, |l| l.1));
        self.stands = ledge.is_some();
        if self.stands {
            self.speed.y = 0.0;
        }
        self.won |= (self.at - vec2(0.0, SIZE / 2.0)).distance(STAR) < 60.0;
    }
}

impl eframe::App for Game {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.step(&ctx);
        let p = ui.painter();
        let (night, hill, wood, gold) = (
            Color32::from_rgb(36, 55, 70),
            Color32::from_rgb(47, 84, 84),
            Color32::from_rgb(196, 142, 94),
            Color32::from_rgb(250, 204, 96),
        );
        p.rect_filled(ui.max_rect(), CornerRadius::ZERO, night);
        for (x, y, r) in [(140.0, 800.0, 330.0), (520.0, 860.0, 360.0), (930.0, 790.0, 340.0)] {
            p.circle_filled(pos2(x, y), r, hill);
        }
        for (x, y, w) in LEDGES {
            p.rect_filled(
                Rect::from_min_size(pos2(x, y), vec2(w, if y == GROUND { 200.0 } else { 24.0 })),
                CornerRadius::same(8),
                wood,
            );
        }
        if !self.won {
            let points = (0..10).map(|i| {
                STAR + Vec2::angled(i as f32 * std::f32::consts::TAU / 10.0 - 1.571)
                    * if i % 2 == 0 { 30.0 } else { 14.0 }
            });
            let points: Vec<Pos2> = points.collect();
            for i in 0..10 {
                p.add(egui::Shape::convex_polygon(
                    vec![STAR, points[i], points[(i + 1) % 10]],
                    gold,
                    Stroke::new(1.0, gold),
                ));
            }
        }
        let body = Rect::from_min_size(self.at - vec2(SIZE / 2.0, SIZE), Vec2::splat(SIZE));
        p.rect_filled(body, CornerRadius::same(16), if self.won { gold } else { Color32::from_rgb(235, 111, 146) });
        for x in [-9.0, 9.0] {
            p.circle_filled(body.center() + vec2(x + self.speed.x / 60.0, -4.0), 4.5, night);
        }
        // A still game costs nothing.
        if self.speed != Vec2::ZERO || !self.stands {
            ctx.request_repaint();
        }
    }
}
