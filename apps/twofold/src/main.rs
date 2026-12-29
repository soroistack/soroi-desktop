mod app;
mod check;
mod demo;
mod desk;
mod diff;
mod gl;
mod input;
mod keymap;
mod notes;
mod pages;
mod pictures;
mod programs;
mod review;
mod settings;
mod theme;
mod views;

use std::path::Path;

use app::{App, Start};
use eframe::egui;
use notes::Notes;
use review::Review;
use theme::Choice;

const USAGE: &str = "usage: twofold [<review.json>]
       twofold <before> <after>
       twofold --run <before command> <after command>
       twofold --demo

Shows what a change did, before and after next to each other, with the changed part marked.
Each side is a web page, a picture, or a program or game that runs in the pane.

  --at <n>        Opens change n
  --theme <name>  system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
                  catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

For AI agents, without a window:
  --guide                        How to write a review. Start here
  --check <review.json> [<folder>]  Loads every change and says what is wrong. Ends with code 1
                                 when something is. With a folder, it saves a picture of each one
  --notes <review.json>          What the person said about each change

Files: ~/.local/share/twofold, ~/.config/twofold/settings";

#[derive(Default)]
struct Args {
    names: Vec<String>,
    run: bool,
    check: bool,
    notes: bool,
    demo: bool,
    theme: Option<Choice>,
    at: usize,
}

fn parse(args: &[String]) -> Result<Args, String> {
    let mut out = Args::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--run" => out.run = true,
            "--check" => out.check = true,
            "--notes" => out.notes = true,
            "--demo" => out.demo = true,
            "--theme" => {
                let name = rest.next().ok_or("--theme needs a name")?;
                out.theme = Some(Choice::from_key(name).ok_or(format!("there is no theme {name}"))?);
            }
            "--at" => {
                let at: usize = rest.next().and_then(|n| n.parse().ok()).ok_or("--at needs a number")?;
                out.at = at.saturating_sub(1);
            }
            name if name.starts_with('-') => return Err(format!("unknown argument {name}")),
            name => out.names.push(name.into()),
        }
    }
    Ok(out)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => return println!("{USAGE}"),
        Some("--demo-game") => {
            if let Err(e) = demo::game(args.last().is_some_and(|a| a == "after")) {
                eprintln!("{e}");
            }
            return;
        }
        Some("--guide") => return print!("{}", include_str!("guide.md")),
        Some("-V" | "--version") => return println!("twofold {}", env!("CARGO_PKG_VERSION")),
        _ => {}
    }
    let args = parse(&args).unwrap_or_else(|e| {
        eprintln!("twofold: {e}\n\n{USAGE}");
        std::process::exit(2);
    });
    match start(args) {
        Ok(true) => {}
        Ok(false) => std::process::exit(1),
        Err(e) => {
            eprintln!("twofold: {e}");
            std::process::exit(1);
        }
    }
}

fn start(args: Args) -> Result<bool, String> {
    let mut names: Vec<&str> = args.names.iter().map(String::as_str).collect();
    let things = if args.demo { 0 } else { 1 + usize::from(args.run) };
    let folder = (args.check && names.len() == things + 1).then(|| names.pop()).flatten();
    let review = match names[..] {
        [] if args.demo => Some(demo::review()?),
        [] if !args.check && !args.notes => None,
        [file] if !args.run => Some(Review::load(Path::new(file))?),
        [before, after] => Some(Review::of_two(before, after, args.run)?),
        _ => return Err("give a review file, or two things to compare".into()),
    };
    if let Some(review) = review.as_ref().filter(|_| args.notes) {
        println!("{}", Notes::load(review).as_text(review));
        return Ok(true);
    }
    match review {
        Some(review) if args.check => return check::run(review, args.theme, folder.map(Path::new)),
        review => window(Start { review, is_check: false, change: args.at, theme: args.theme })?,
    }
    Ok(true)
}

fn window(start: Start) -> Result<(), String> {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Twofold")
        .with_app_id("twofold")
        .with_inner_size([1600.0, 1000.0])
        .with_min_inner_size([640.0, 420.0])
        .with_drag_and_drop(true)
        .with_icon(
            eframe::icon_data::from_png_bytes(include_bytes!("../assets/icons/twofold-256.png"))
                .map_err(|e| e.to_string())?,
        );
    let viewport = theme::window::viewport(viewport);
    let native = eframe::NativeOptions { viewport, renderer: eframe::Renderer::Glow, ..Default::default() };
    eframe::run_native("Twofold", native, Box::new(move |cc| Ok(Box::new(App::new(&cc.egui_ctx, start)?))))
        .map_err(|e| e.to_string())
}
