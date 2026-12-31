#[macro_use]
extern crate soroi_desktop_report;

use std::process::exit;
use std::time::{Duration, Instant};

use latch::field::{Field, Key};
use latch::settings::Settings;
use latch::{auth, clock, layout, load_assets_for, lock, render};

const HELP: &str = "latch: lock the Wayland session until you type your password.

Usage:
  latch                       lock now (the compositor must support ext-session-lock-v1;
                              on macOS Latch covers every screen and turns off app switching)
  latch --preview FILE.png    draw one lock frame to a PNG, without locking
        [--size 2560x1440] [--scale 1] [--state idle|typing|checking|failed|caps]
  latch --version

Settings live in ~/.config/latch/settings, one `key = value` per line:
  wallpaper = ~/Pictures/wall.jpg     blurred behind everything
  quotes = ~/quotes.md                one line per day, from this file
  theme = rose-pine                   or rose-pine-moon, catppuccin-mocha, tokyo-night, nord, system, ...
  clock_font = sans-serif:semibold    fontconfig patterns; empty: the bundled Geist
  quote_font = sans-serif
  pam_service = latch                 default: latch, hyprlock, swaylock, screensaver or login,
                                      the first in /etc/pam.d";

fn main() {
    latch::init_reports();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => exit(lock::run(Settings::load())),
        Some("--preview") => preview(&args[1..]),
        Some("--version" | "-V") => println!("latch {}", env!("CARGO_PKG_VERSION")),
        Some("--help" | "-h") => println!("{HELP}"),
        Some(other) => {
            eprintln!("latch: unknown option {other}\n\n{HELP}");
            exit(2);
        }
    }
}

fn preview(args: &[String]) {
    let Some(out) = args.first().filter(|a| !a.starts_with("--")) else {
        eprintln!("latch: --preview needs a file name. See latch --help.");
        exit(2);
    };
    let opt = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).map(String::as_str);
    let (w, h) = opt("--size")
        .and_then(|s| s.split_once('x'))
        .and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?)))
        .unwrap_or((2560, 1440));
    let scale: i32 = opt("--scale").and_then(|s| s.parse().ok()).unwrap_or(1);
    let state = opt("--state").unwrap_or("typing");

    let settings = Settings::load();
    let mut assets = load_assets_for(&settings, clock::now().yday);
    let now = Instant::now();
    let mut f = Field::new(now);
    let mut at = now;
    match state {
        "idle" => {}
        "typing" | "caps" | "checking" => {
            f.key(Key::Text("password".into()), now);
            f.caps = state == "caps";
            if state == "checking" {
                f.key(Key::Submit, now);
                at += Duration::from_millis(300);
            } else {
                at += Duration::from_secs(1);
            }
        }
        "failed" => {
            f.key(Key::Text("x".into()), now);
            f.key(Key::Submit, now);
            f.finish(auth::Outcome { ok: false, message: None }, now);
            at += Duration::from_secs(1);
        }
        other => {
            eprintln!("latch: unknown state {other}");
            exit(2);
        }
    }

    let (pw, ph) = ((w * scale) as u32, (h * scale) as u32);
    let mut screen = assets.screen(pw, ph, scale as f32, &clock::now().text());
    let field = render::field(&assets, &f.view(at), scale as f32);
    let (bx, by) = layout::box_origin(w, h);
    screen.draw_pixmap(
        bx * scale,
        by * scale,
        field.as_ref(),
        &tiny_skia::PixmapPaint::default(),
        tiny_skia::Transform::identity(),
        None,
    );
    if let Err(e) = screen.save_png(out) {
        eprintln!("latch: cannot write {out}: {e}");
        exit(1);
    }
}
