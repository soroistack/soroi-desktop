mod app;
mod clip;
mod demo;
mod folder;
mod info;
mod keys;
mod overlay;
mod picture;
mod settings;
mod theme;
mod thumbs;
mod view;
mod views;

use std::path::Path;

use eframe::egui;

const USAGE: &str = "usage: pinhole [<image or folder>] [--theme <name>]
       pinhole --info <image>
       pinhole --demo

  (none)    Opens your Pictures folder.
  <path>    Opens the image with the other images of its folder, or the first image of a folder.
  --info    Prints the size, type and photo details of an image, then exits.
  --demo    Writes sample images to a temp folder and opens them.
  --theme   system (default), rose-pine, rose-pine-moon, rose-pine-dawn, catppuccin-mocha,
            catppuccin-latte, tokyo-night, gruvbox-dark, nord or dracula

Keys: arrows, Space and Backspace move. + - 0 1 2 zoom. R turns. F fullscreen. I details.
T filmstrip. S slideshow. Delete moves to the trash. Ctrl+C copies the image.

Settings: ~/.config/pinhole/settings";

/// Where crash and bug reports go. A DSN is public: it can only send reports.
const ERRORS_DSN: &str = "https://69399779eb96a1ae2c775307f5484afc@errors.soroi.dev/desktop-pinhole";

fn main() -> Result<(), String> {
    let crash_reports = settings::Settings::load().crash_reports;
    soroi_desktop_report::init("pinhole", ERRORS_DSN, env!("CARGO_PKG_VERSION"), crash_reports);
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("-h" | "--help") => {
            println!("{USAGE}");
            return Ok(());
        }
        Some("-V" | "--version") => {
            println!("pinhole {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        Some("--info") => {
            let Some(p) = args.get(1) else {
                fail("--info needs an image")
            };
            print_info(Path::new(p));
            return Ok(());
        }
        Some("--demo") => {
            let dir = demo::write().map_err(|e| format!("cannot write the demo images: {e}"))?;
            args[0] = dir.join("01-dawn.png").display().to_string();
        }
        _ => {}
    }
    let opts = app::Options::parse(&args).unwrap_or_else(|e| fail(&e));
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Pinhole")
        .with_app_id("pinhole")
        .with_inner_size([1180.0, 760.0])
        .with_min_inner_size([480.0, 360.0])
        .with_drag_and_drop(true);
    // X11 shows it in the task bar. Wayland reads the icon from the desktop file.
    if let Some(icon) = icon() {
        viewport = viewport.with_icon(icon);
    }
    let viewport = crate::theme::window::viewport(viewport);
    let mut native = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    if opts.screenshot.is_some() {
        // Without vsync the app renders on a hidden workspace too.
        native.glow_options.vsync = false;
    }
    eframe::run_native(
        "Pinhole",
        native,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, opts)))),
    )
    .map_err(|e| e.to_string())
}

fn fail(e: &str) -> ! {
    eprintln!("pinhole: {e}\n\n{USAGE}");
    std::process::exit(2);
}

fn print_info(path: &Path) {
    let reader = image::ImageReader::open(path).and_then(|r| r.with_guessed_format());
    let reader = reader.unwrap_or_else(|e| {
        eprintln!("pinhole: {}: {e}", path.display());
        std::process::exit(1);
    });
    let mut i = info::Info::read(path, reader.format());
    if let Ok((w, h)) = reader.into_dimensions() {
        (i.width, i.height) = (w, h);
    }
    println!("file      {}", path.display());
    println!("size      {}", info::bytes(i.bytes));
    println!("type      {}", i.format);
    println!(
        "pixels    {} x {} (before EXIF rotation)",
        i.width, i.height
    );
    if let Some(m) = i.modified {
        println!("modified  {}", info::date(m));
    }
    let fields = [
        ("taken", &i.taken),
        ("camera", &i.camera),
        ("lens", &i.lens),
        ("exposure", &i.exposure),
    ];
    for (k, v) in fields {
        if let Some(v) = v {
            println!("{k:<9} {v}");
        }
    }
    if let Some((lat, lon)) = i.gps {
        println!("location  {lat:.5}, {lon:.5}");
    }
}

fn icon() -> Option<egui::IconData> {
    let decoder = png::Decoder::new(std::io::Cursor::new(include_bytes!(
        "../assets/icons/pinhole-256.png"
    )));
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.color_type != png::ColorType::Rgba || info.bit_depth != png::BitDepth::Eight {
        return None;
    }
    buf.truncate(info.buffer_size());
    Some(egui::IconData {
        rgba: buf,
        width: info.width,
        height: info.height,
    })
}
